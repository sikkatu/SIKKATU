// SPDX-License-Identifier: AGPL-3.0-or-later
//! The preliminary loads: what each column brings to the foundation before any analysis.
//! The weights come from the sizes the frame starts with, from the walls of the plan and
//! from `data/loads.json`, the imposed loads from the package and the snow from the site.
//! They only choose the sections of the columns and the piles; `loads.build`
//! (`crate::cases`) makes the loads the house is analysed under, from the same numbers.
//!
//! The load goes down the way the frame carries it. A cell of a slab gives its load to the
//! beams it reaches along x and y, shared as two crossing strips of one deflection share
//! it (the fourth powers of their spans), to the two ends of a strip by the lever; a
//! partition loads the cells beside it. A beam gives its load to its two ends by the
//! lever, the beams that lie on others first; one that hangs from a column gives it all
//! to that column and turns the beam that goes on beyond. A column takes what comes to it
//! on every deck.

use std::collections::BTreeMap;

use sikkatu_geom::ortho::Mask;
use sikkatu_geom::{Location, Pt};
use sikkatu_model::things::over_roofs;
use sikkatu_model::RoomKind;
use sikkatu_norms::weights::weights;
use sikkatu_norms::{CaseSpec, NormPackage};

use crate::cases::{on_roof, slope_of, stair_kpa};
use crate::map::{Map, Seg, G};
use crate::place::snow_of;
use crate::rules::struct_rules;
use crate::scheme::{Pieces, Scheme};
use crate::snow::snow_ways;
use crate::things::{over, standing, Stands};

/// Forces by the vertical load cases, `lc-1` to `lc-5` (the frame, the floors and walls,
/// the roof, the imposed loads on floors and on the roof), kN.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Load(pub [f64; 5]);

impl Load {
    pub(crate) fn add(&mut self, o: &Load, share: f64) {
        for (a, b) in self.0.iter_mut().zip(o.0) {
            *a += b * share;
        }
    }

    pub(crate) fn of(case: usize, kn: f64) -> Load {
        let mut l = Load::default();
        l.0[case] = kn;
        l
    }

    /// The service load.
    pub fn service(&self) -> f64 {
        self.0.iter().sum()
    }

    /// The design load by the factors of the cases.
    pub fn design(&self, cases: &[CaseSpec]) -> f64 {
        let factors = cases.iter().map(|c| c.gamma_f);
        self.0.iter().zip(factors).map(|(v, f)| v * f).sum()
    }
}

/// The weight of concrete, kN per mm³.
fn concrete() -> f64 {
    struct_rules().concrete.density_kg_m3 * G * 1e-12
}

/// A beam, or a line of a raft that stands for one, and what comes to it: where along the
/// line and how much.
struct Bar {
    seg: Seg,
    top_z: i64,
    hangs: bool,
    at: Vec<(f64, Load)>,
}

/// The load of a deck on its way to the columns.
struct Way<'a, 'b> {
    m: &'a Map<'b>,
    bars: Vec<Bar>,
}

impl Way<'_, '_> {
    /// Loads of cells through the slab to the bars round them.
    fn slab(&mut self, on: &Mask, load: &[Load]) {
        let segs: Vec<Seg> = self.bars.iter().map(|b| b.seg).collect();
        let pieces = Pieces::new(self.m, &segs);
        for c in 0..on.len() {
            if !on[c] || load[c].service() == 0.0 {
                continue;
            }
            let r = self.m.ras.cell(c);
            let mid = [(r.x0 + r.x1) as f64 / 2.0, (r.y0 + r.y1) as f64 / 2.0];
            let ends = [true, false].map(|along_x| pieces.reach(on, c, along_x));
            let held = ends.map(|e| e[0].1 && e[1].1);
            let span = ends.map(|e| (e[1].0 - e[0].0) as f64);
            let four = span.map(|l| l * l * l * l);
            // The share of the strip along x and of the one along y.
            let share = match held {
                [true, true] => [four[1] / (four[0] + four[1]), four[0] / (four[0] + four[1])],
                [true, false] => [1.0, 0.0],
                [false, true] => [0.0, 1.0],
                [false, false] => {
                    // A strip that hangs from one side: the nearer of the held ends.
                    let near = |e: [(i64, bool); 2], t: f64| {
                        e.iter()
                            .filter(|q| q.1)
                            .map(|q| (q.0 as f64 - t).abs())
                            .fold(f64::INFINITY, f64::min)
                    };
                    if near(ends[0], mid[0]) <= near(ends[1], mid[1]) {
                        [1.0, 0.0]
                    } else {
                        [0.0, 1.0]
                    }
                }
            };
            for k in 0..2 {
                if share[k] == 0.0 {
                    continue;
                }
                let [(lo, a), (hi, b)] = ends[k];
                let t = (mid[k] - lo as f64) / span[k];
                let parts = match (a, b) {
                    (true, true) => [1.0 - t, t],
                    (true, false) => [1.0, 0.0],
                    (false, true) => [0.0, 1.0],
                    (false, false) => [0.0, 0.0],
                };
                for (pos, part) in [(lo, parts[0]), (hi, parts[1])] {
                    // The bar across the strip there, the highest of two over each other.
                    let along = mid[1 - k];
                    let bar = self
                        .bars
                        .iter_mut()
                        .filter(|b| {
                            b.seg.along_x == (k == 1)
                                && b.seg.pos == pos
                                && b.seg.lo as f64 <= along
                                && along <= b.seg.hi as f64
                        })
                        .max_by_key(|b| b.top_z);
                    if let (Some(bar), true) = (bar, part > 0.0) {
                        let mut l = Load::default();
                        l.add(&load[c], share[k] * part);
                        bar.at.push((along, l));
                    }
                }
            }
        }
    }

    /// The bar `i` hangs from a column by one end (`low`: its lower end is the free one):
    /// its loads turn the bar that goes on beyond the column, which presses on it the more
    /// and lifts at its far end.
    fn turn(&mut self, i: usize, low: bool, at: &[(f64, Load)]) {
        let s = self.bars[i].seg;
        let q = if low { s.hi } else { s.lo };
        let goes_on = |b: &Bar| {
            let t = if low { b.seg.lo } else { b.seg.hi };
            b.seg.along_x == s.along_x && b.seg.pos == s.pos && t == q && !b.hangs
        };
        let top_z = self.bars[i].top_z;
        let Some(back) = self
            .bars
            .iter_mut()
            .find(|b| b.top_z == top_z && goes_on(b))
        else {
            return;
        };
        let far = if low { back.seg.hi } else { back.seg.lo };
        for (t, l) in at {
            let share = (t - q as f64).abs() / back.seg.span() as f64;
            for (end, sign) in [(q, 1.0), (far, -1.0)] {
                let mut pair = Load::default();
                pair.add(l, sign * share);
                back.at.push((end as f64, pair));
            }
        }
    }

    /// The reactions of the bars at the columns.
    fn into_columns(mut self) -> BTreeMap<(i64, i64), Load> {
        let n = self.bars.len();
        // What holds each end: a column, another bar, or nothing.
        #[derive(Clone, Copy, PartialEq)]
        enum End {
            Column((i64, i64)),
            Bar(usize),
            Free,
        }
        let ends: Vec<[End; 2]> = (0..n)
            .map(|i| {
                let b = &self.bars[i];
                b.seg.ends().map(|q| {
                    if self.m.nodes.contains(&q) {
                        return End::Column(q);
                    }
                    if b.hangs {
                        return End::Free;
                    }
                    let on = (0..n).find(|&j| {
                        let o = &self.bars[j];
                        let across = o.seg.along_x != b.seg.along_x && o.top_z == b.top_z;
                        across && (o.seg.passes(q) || o.hangs && o.seg.hit(q).is_some())
                    });
                    on.map_or(End::Free, End::Bar)
                })
            })
            .collect();
        let mut out: BTreeMap<(i64, i64), Load> = BTreeMap::new();
        // Beams that lie on others first; what goes round in a ring of them comes back
        // smaller each time.
        for _ in 0..100 * n {
            let left: Vec<usize> = (0..n).filter(|&i| !self.bars[i].at.is_empty()).collect();
            let free = |i: usize| {
                let on = End::Bar(i);
                !left.iter().any(|&j| j != i && ends[j].contains(&on))
            };
            let Some(&i) = left.iter().find(|&&i| free(i)).or(left.first()) else {
                break;
            };
            let (seg, at) = (self.bars[i].seg, std::mem::take(&mut self.bars[i].at));
            let mut ends_get = [Load::default(), Load::default()];
            for (t, l) in &at {
                let s = ((t - seg.lo as f64) / seg.span() as f64).clamp(0.0, 1.0);
                let s = match (ends[i][0], ends[i][1]) {
                    (End::Free, _) => 1.0,
                    (_, End::Free) => 0.0,
                    _ => s,
                };
                ends_get[0].add(l, 1.0 - s);
                ends_get[1].add(l, s);
            }
            if self.bars[i].hangs {
                self.turn(i, ends[i][0] == End::Free, &at);
            }
            for (k, q) in seg.ends().into_iter().enumerate() {
                match ends[i][k] {
                    End::Column(q) => out.entry(q).or_default().add(&ends_get[k], 1.0),
                    End::Bar(j) if ends_get[k].service().abs() > 1e-9 => {
                        let t = if self.bars[j].seg.along_x { q.0 } else { q.1 };
                        self.bars[j].at.push((t as f64, ends_get[k]));
                    }
                    _ => {}
                }
            }
        }
        out
    }
}

/// The weight of the walls of storey `l` that stand on the bars, on the bars; the rest on
/// the cells beside them. With them the facings that come down there.
fn walls(m: &Map, l: usize, bars: &mut [Bar], cells: &mut [Load]) {
    let walls = m.walls.get(l).into_iter().flatten();
    let walls = walls.map(|w| (w.seg, w.kn_per_mm));
    for (seg, kn_per_mm) in walls.chain(m.facings[l].iter().copied()) {
        for step in m.steps(&seg) {
            let part = Seg {
                lo: step.lo,
                hi: step.hi,
                ..seg
            };
            let kn = kn_per_mm * part.span() as f64;
            let mid = (step.lo + step.hi) as f64 / 2.0;
            let under = bars
                .iter_mut()
                .filter(|b| b.seg.shared(&part).is_some())
                .max_by_key(|b| b.top_z);
            match under {
                Some(b) => b.at.push((mid, Load::of(1, kn))),
                None => {
                    for c in [step.low, step.high] {
                        cells[c].add(&Load::of(1, kn), 0.5);
                    }
                }
            }
        }
    }
}

/// What lies on the concrete of a floor over cell `c` of storey `l`, kPa.
fn floor(m: &Map, l: usize, c: usize) -> f64 {
    let kind = m.rooms[l][c].map_or(RoomKind::Other, |i| m.p.arch.spaces[i].kind);
    weights().floor(kind).kpa()
}

/// What a raft carries besides the columns: its own weight, the floor on it and the walls
/// of the lowest storey, gone to the columns as if a beam ran along every span.
fn raft(m: &Map, norms: &dyn NormPackage, thickness_mm: i64) -> BTreeMap<(i64, i64), Load> {
    let r = struct_rules();
    let mut bars: Vec<Bar> = m
        .frame
        .spans
        .iter()
        .map(|s| Bar {
            seg: Seg::between(s.a, s.b),
            top_z: 0,
            hangs: false,
            at: Vec::new(),
        })
        .collect();
    let on: Mask = (0..m.rooms[0].len()).map(|c| m.covers(0, c)).collect();
    let mut cells = vec![Load::default(); on.len()];
    walls(m, 0, &mut bars, &mut cells);
    let own = concrete() * thickness_mm as f64;
    for (c, cell) in cells.iter_mut().enumerate().filter(|(c, _)| on[*c]) {
        let area = m.ras.cell(c).area() as f64;
        cell.add(&Load::of(0, own * area), 1.0);
        cell.add(&Load::of(1, floor(m, 0, c) * area * 1e-6), 1.0);
        cell.add(&Load::of(3, live(m, norms, 0, c) * area * 1e-6), 1.0);
    }
    let things = standing(m.p, &m.levels);
    let here = things.iter().filter(|t| t.level == 0 && !t.thing.on_roof);
    put(m, here, &on, &mut cells);
    // The strip beyond the outside walls.
    let out = r.raft.overhang_mm + r.column.side_min_mm / 2;
    edge(m, &on, &mut bars, out, |_| Load::of(0, own));
    let mut way = Way { m, bars };
    way.slab(&on, &cells);
    way.into_columns()
}

/// The heavy things that stand on the cells `on` of a deck, on those cells, each evenly over
/// what it covers of them.
fn put<'a>(m: &Map, things: impl Iterator<Item = &'a Stands<'a>>, on: &Mask, cells: &mut [Load]) {
    for t in things {
        let covers = |c: usize| {
            let r = m.ras.cell(c);
            let x = r.x1.min(t.rect.x1) - r.x0.max(t.rect.x0);
            let y = r.y1.min(t.rect.y1) - r.y0.max(t.rect.y0);
            if on[c] {
                (x.max(0) * y.max(0)) as f64
            } else {
                0.0
            }
        };
        let all: f64 = (0..on.len()).map(covers).sum();
        for (c, cell) in cells.iter_mut().enumerate().filter(|_| all > 0.0) {
            cell.add(&Load::of(1, t.kn), covers(c) / all);
        }
    }
}

/// The imposed load of the room over cell `c` of storey `l`, kPa.
fn live(m: &Map, norms: &dyn NormPackage, l: usize, c: usize) -> f64 {
    m.rooms[l][c]
        .and_then(|i| norms.floor_load(m.p.arch.spaces[i].kind))
        .map_or(0.0, |q| q.q_kpa)
}

/// The load of a strip `out` wide beyond the edge of `on`, `per_mm2` at a place, on the bars
/// along it, the highest where two lie over each other.
fn edge(m: &Map, on: &Mask, bars: &mut [Bar], out: i64, per_mm2: impl Fn(Pt) -> Load) {
    let lines: Vec<(Seg, i64)> = bars.iter().map(|b| (b.seg, b.top_z)).collect();
    for b in bars {
        for step in m.steps(&b.seg) {
            let part = Seg {
                lo: step.lo,
                hi: step.hi,
                ..b.seg
            };
            let over = lines
                .iter()
                .any(|(s, z)| *z > b.top_z && s.shared(&part).is_some());
            if on[step.low] != on[step.high] && !over {
                let area = (part.span() * out) as f64;
                let (x, y) = part.at((part.lo + part.hi) / 2);
                let mut l = Load::default();
                l.add(&per_mm2(Pt::new(x, y)), area);
                b.at.push(((step.lo + step.hi) as f64 / 2.0, l));
            }
        }
    }
}

/// What comes to each column from the decks, without the column itself; and what a raft
/// adds.
pub(crate) struct Down {
    pub decks: BTreeMap<(i64, i64), Load>,
    pub raft: BTreeMap<(i64, i64), Load>,
}

pub(crate) fn down(m: &Map, s: &Scheme, norms: &dyn NormPackage, raft_mm: i64) -> Down {
    let n = m.levels.len();
    let things = standing(m.p, &m.levels);
    // The most that may lie at a place of the roofs, whichever way the snow lies.
    let snow = snow_ways(m.p, norms, snow_of(m.p).ground_kpa().unwrap_or(0.0));
    let on_roof_at = |q: Pt| -> f64 {
        let all = snow
            .ways
            .iter()
            .flat_map(|w| w.on.iter().flatten().flatten());
        let here = all.filter(|x| x.contour.locate(q) != Location::Outside);
        here.map(|x| x.kpa).fold(norms.roof_load().q_kpa, f64::max)
    };
    let mut decks: BTreeMap<(i64, i64), Load> = BTreeMap::new();
    for deck in &s.decks {
        let mut bars: Vec<Bar> = s
            .beams
            .iter()
            .filter(|b| b.deck == deck.k)
            .map(|b| {
                let own = concrete() * (b.b_mm * b.h_mm * b.seg.span()) as f64;
                Bar {
                    seg: b.seg,
                    top_z: b.top_z,
                    hangs: b.hangs,
                    at: vec![((b.seg.lo + b.seg.hi) as f64 / 2.0, Load::of(0, own))],
                }
            })
            .collect();
        let on: Mask = (0..deck.floor.len()).map(|c| deck.bears(c)).collect();
        let mut cells = vec![Load::default(); on.len()];
        if deck.k <= n {
            walls(m, deck.k, &mut bars, &mut cells);
        }
        let slab = |roof: bool| {
            let f = s.fields.iter().find(|f| f.deck == deck.k && f.roof == roof);
            f.map_or(0.0, |f| concrete() * f.thickness_mm as f64)
        };
        let (floor_slab, roof_slab) = (slab(false), slab(true));
        let ceiling = weights().ceiling.kpa();
        // A flat roof lies on its slab with a ceiling under it, a pitched one brings its own.
        let kind = m.p.arch.roofs.first();
        let laid = kind.map_or(0.0, |r| {
            on_roof(r) + if roof_slab > 0.0 { ceiling } else { 0.0 }
        });
        let mut roof = Load::of(0, roof_slab);
        roof.add(&Load::of(2, laid * 1e-6), 1.0);
        let more = kind.map_or(0.0, |r| {
            let kpa: f64 = over_roofs(m.p).filter_map(|t| over(&t, r)).sum();
            kpa * r.planes.first().map_or(1.0, |q| slope_of(&q.points))
        });
        roof.add(&Load::of(1, more * 1e-6), 1.0);
        let roof_at = |q: Pt| {
            let mut l = roof;
            l.add(&Load::of(4, on_roof_at(q) * 1e-6), 1.0);
            l
        };
        let stairs = &m.p.arch.stairs;
        let climbers = norms.floor_load(RoomKind::Stair).map_or(0.0, |q| q.q_kpa);
        for (c, cell) in cells.iter_mut().enumerate() {
            let area = m.ras.cell(c).area() as f64;
            if let Some(i) = (0..stairs.len()).find(|&i| m.up_through(deck.k, i, c)) {
                // The flights instead of the slab: all of them on this deck, so the columns
                // of the storey are not the lighter for the half that stands below.
                cell.add(&Load::of(1, stair_kpa(m.p, &stairs[i]) * area * 1e-6), 1.0);
                cell.add(&Load::of(3, climbers * area * 1e-6), 1.0);
            } else if deck.floor[c] {
                cell.add(&Load::of(0, floor_slab * area), 1.0);
                let laid = floor(m, deck.k, c) + ceiling;
                cell.add(&Load::of(1, laid * area * 1e-6), 1.0);
                cell.add(&Load::of(3, live(m, norms, deck.k, c) * area * 1e-6), 1.0);
            } else if deck.roof[c] {
                let r = m.ras.cell(c);
                let mid = Pt::new((r.x0 + r.x1) / 2, (r.y0 + r.y1) / 2);
                cell.add(&roof_at(mid), area);
            }
        }
        for (on, on_roof) in [(&deck.floor, false), (&deck.roof, true)] {
            let level = deck.k - usize::from(on_roof);
            let here = |t: &&Stands| t.level == level && t.thing.on_roof == on_roof;
            put(m, things.iter().filter(here), on, &mut cells);
        }
        let overhang = m.p.arch.roofs.iter().map(|r| r.overhang_mm.0).max();
        if let Some(out) = overhang.filter(|_| deck.roof.contains(&true)) {
            edge(m, &deck.roof, &mut bars, out, roof_at);
        }
        let mut way = Way { m, bars };
        way.slab(&on, &cells);
        for (q, l) in way.into_columns() {
            decks.entry(q).or_default().add(&l, 1.0);
        }
    }
    Down {
        decks,
        raft: raft(m, norms, raft_mm),
    }
}

/// The weight of a grade beam and the walls of the lowest storey on it go to the columns
/// at its ends.
pub(crate) fn grade(m: &Map, beams: &[(Seg, i64, i64)]) -> BTreeMap<(i64, i64), Load> {
    let bars = beams
        .iter()
        .map(|(seg, b, h)| {
            let own = concrete() * (b * h * seg.span()) as f64;
            Bar {
                seg: *seg,
                top_z: 0,
                hangs: false,
                at: vec![((seg.lo + seg.hi) as f64 / 2.0, Load::of(0, own))],
            }
        })
        .collect();
    let mut way = Way { m, bars };
    // The walls between the grade beams stand on the floor on the ground.
    let mut ground = vec![Load::default(); m.rooms[0].len()];
    walls(m, 0, &mut way.bars, &mut ground);
    way.into_columns()
}

/// The weight of a block of concrete, kN.
pub(crate) fn block(area_mm2: i128, height_mm: i64) -> Load {
    Load::of(0, concrete() * area_mm2 as f64 * height_mm as f64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sizes::Wanted;
    use crate::things::{blank, sized};
    use sikkatu_model::{from_json_str, Project, RoofKind, Source, SpcId, ThingKind};

    fn sample(rel: &str) -> Project {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures");
        from_json_str(&std::fs::read_to_string(path.join(rel)).unwrap()).unwrap()
    }

    /// The weights of everything over the foundation, added up on their own.
    fn all(m: &Map, s: &Scheme, norms: &dyn NormPackage) -> Load {
        let mut sum = Load::default();
        for b in &s.beams {
            let mm3 = b.b_mm * b.h_mm * b.seg.span();
            sum.add(&Load::of(0, concrete() * mm3 as f64), 1.0);
        }
        for w in m.walls[1..].iter().flatten() {
            sum.add(&Load::of(1, w.kn_per_mm * w.seg.span() as f64), 1.0);
        }
        let flat = m.p.arch.roofs.iter().all(|r| r.kind == RoofKind::Flat);
        let out = m.p.arch.roofs.iter().map(|r| r.overhang_mm.0).max();
        let ceiling = weights().ceiling.kpa();
        for d in &s.decks {
            let thick = |roof: bool| {
                let f = s.fields.iter().find(|f| f.deck == d.k && f.roof == roof);
                f.map_or(0, |f| f.thickness_mm) as f64
            };
            for (c, _) in d.floor.iter().enumerate().filter(|x| *x.1) {
                let a = m.ras.cell(c).area() as f64;
                let up = (0..m.p.arch.stairs.len()).find(|&i| m.up_through(d.k, i, c));
                let (laid, people) = match up {
                    Some(i) => (stair_kpa(m.p, &m.p.arch.stairs[i]), 3.0),
                    None => {
                        sum.add(&Load::of(0, concrete() * thick(false) * a), 1.0);
                        (floor(m, d.k, c) + ceiling, live(m, norms, d.k, c))
                    }
                };
                sum.add(&Load::of(1, laid * a * 1e-6), 1.0);
                sum.add(&Load::of(3, people * a * 1e-6), 1.0);
            }
            // The roof and the strip beyond its outside walls, without the corners.
            let mut edge = 0i64;
            let (nx, _) = m.ras.dims();
            let mut a = 0.0;
            for (c, _) in d.roof.iter().enumerate().filter(|x| *x.1) {
                let q = m.ras.cell(c);
                a += q.area() as f64;
                for (n, side) in [
                    (c - 1, q.y1 - q.y0),
                    (c + 1, q.y1 - q.y0),
                    (c - nx, q.x1 - q.x0),
                    (c + nx, q.x1 - q.x0),
                ] {
                    edge += if d.roof[n] { 0 } else { side };
                }
            }
            let a = a + (edge * out.unwrap_or(0)) as f64;
            let r = &m.p.arch.roofs[0];
            let cover = on_roof(r) + if flat { ceiling } else { 0.0 };
            sum.add(&Load::of(0, concrete() * thick(true) * a), 1.0);
            sum.add(&Load::of(2, cover * a * 1e-6), 1.0);
            sum.add(&Load::of(4, norms.roof_load().q_kpa * a * 1e-6), 1.0);
            let on_slope: f64 = over_roofs(m.p).filter_map(|t| over(&t, r)).sum();
            let long = slope_of(&r.planes[0].points);
            sum.add(&Load::of(1, on_slope * long * a * 1e-6), 1.0);
        }
        // Those on the ground floor stand on the ground.
        for t in standing(m.p, &m.levels).iter().filter(|t| t.level > 0) {
            sum.add(&Load::of(1, t.kn), 1.0);
        }
        sum
    }

    /// Whatever stands on the frame comes down its columns: nothing is lost on the way and
    /// nothing counted twice.
    #[test]
    fn every_weight_comes_to_a_column() {
        for name in ["house-a", "house-b"] {
            let mut p = sample(&format!("{name}/project.json"));
            // A tank over a bathroom, a piano downstairs and panels on the roof (PR 4.8).
            let bathroom = if name == "house-a" { 9 } else { 12 };
            for (kind, kg, room) in [
                (ThingKind::WaterTank, 1000.0, Some(bathroom)),
                (ThingKind::Piano, 250.0, Some(1)),
                (ThingKind::SolarPanels, 0.0, None),
            ] {
                let reason = "test".into();
                let mut t = blank(&mut p, kind, Source::Assumption { reason });
                t.room = room.map(SpcId::new);
                if room.is_some() {
                    (t.mass_kg, t.size_mm) = sized(kg, [1100, 1100, 1400]);
                }
                p.design_settings.things.get_or_insert_default().push(t);
            }
            let m = Map::new(&p).unwrap();
            let s = Scheme::new(&m, &Wanted::default()).unwrap();
            let norms = sikkatu_norms::package("sp-ru").unwrap();
            let want = all(&m, &s, norms);
            let mut got = Load::default();
            for l in down(&m, &s, norms, 400).decks.values() {
                got.add(l, 1.0);
            }
            for (case, (g, w)) in got.0.iter().zip(want.0).enumerate() {
                assert!((g - w).abs() < 1e-6, "{name} lc-{}: {g} for {w}", case + 1);
            }
            assert!(got.service() > 500.0, "{name}: {got:?}");
        }
    }

    /// A beam of 1 m hangs from a column that a beam of 4 m goes on beyond; across its tip
    /// lies the end of a third one. By hand: 5 kN of its 10 come to the tip, so the column
    /// gets 5 * (1 + 1 / 4) = 6.25 and the far one is lifted by 5 / 4 = 1.25.
    #[test]
    fn a_beam_that_hangs_turns_the_one_behind() {
        let p = sample("house-a/project.json");
        let mut m = Map::new(&p).unwrap();
        m.nodes = [(0, 0), (4000, 0), (5000, 3000)].into_iter().collect();
        let bar = |a, b, hangs, at| Bar {
            seg: Seg::between(a, b),
            top_z: 3000,
            hangs,
            at,
        };
        let load = vec![(1500.0, Load::of(1, 10.0))];
        let bars = vec![
            bar((0, 0), (4000, 0), false, Vec::new()),
            bar((4000, 0), (5000, 0), true, Vec::new()),
            bar((5000, 0), (5000, 3000), false, load),
        ];
        let got = Way { m: &m, bars }.into_columns();
        let kn: Vec<((i64, i64), f64)> = got.iter().map(|(q, l)| (*q, l.service())).collect();
        let want = [((0, 0), -1.25), ((4000, 0), 6.25), ((5000, 3000), 5.0)];
        assert_eq!(kn, want);
    }
}
