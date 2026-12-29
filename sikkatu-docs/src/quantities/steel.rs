// SPDX-License-Identifier: AGPL-3.0-or-later
//! The bars of a house in schedules: by the marks of its parts, by steel and diameter (GOST
//! 21.501-2018, form 6), the bent ones with their sides (form 5), how the bars of the shops are
//! cut, how many of them to order, and which bars have to be tied before each pour.

use std::collections::BTreeMap;

use sikkatu_geom::{Poly, Pt};
use sikkatu_model::design::Design;
use sikkatu_model::extent::{slab_parts, Ring};
use sikkatu_model::rebar::{BarShape, Cut, Position, Rebar};
use sikkatu_model::units::poly;
use sikkatu_model::Project;

use super::cast::{Cast, Pour};
use super::frame::{pour_name, stages, volume, Kind};
use super::rules::rules;
use super::table::{Cell, Column, Table, Unit};

/// The bars of a design.
#[derive(Clone, Copy)]
pub struct Bars<'d> {
    pub design: &'d Design,
    pub rebar: &'d Rebar,
}

/// What a metre of a bar weighs, kg.
pub fn kg_m(d_mm: i64) -> f64 {
    let d = d_mm as f64;
    rules().steel.kg_m3 * 1e-6 * std::f64::consts::PI * d * d / 4.0
}

fn metres(p: &Position, n: u32) -> f64 {
    p.length_mm as f64 * f64::from(n) / 1000.0
}

impl Bars<'_> {
    /// The class of the steel: that of the stirrups, or of the bars that carry.
    pub fn class(&self, ties: bool) -> &str {
        let s = &self.design.steel;
        if ties {
            &s.ties.class
        } else {
            &s.class
        }
    }

    /// The grade the shops know it by.
    pub fn grade(&self, ties: bool) -> &str {
        let s = &self.design.steel;
        if ties {
            &s.ties.grade
        } else {
            &s.grade
        }
    }

    /// How many bars of each position the parts of every kind have.
    fn of_kinds(&self, kinds: &[Kind]) -> Vec<BTreeMap<u32, u32>> {
        let mut out = vec![BTreeMap::new(); kinds.len()];
        let mut at: BTreeMap<&str, usize> = BTreeMap::new();
        for (i, k) in kinds.iter().enumerate() {
            k.ids().for_each(|id| {
                at.insert(id, i);
            });
        }
        for s in &self.rebar.sets {
            if let Some(i) = at.get(s.part()) {
                *out[*i].entry(s.pos).or_insert(0) += s.places_mm.len() as u32;
            }
        }
        out
    }

    /// `rebar`: the positions of every mark.
    pub fn by_marks(&self, kinds: &[Kind]) -> Table {
        let mut t = Table::new(
            "rebar",
            &[
                "mark",
                "kind",
                "pos",
                "dia_mm",
                "steel",
                "shape",
                "length_mm",
                "count",
                "total_m",
                "mass_kg",
            ],
        );
        for (k, own) in kinds.iter().zip(self.of_kinds(kinds)) {
            for (pos, n) in own {
                let Some(p) = self.rebar.position(pos) else {
                    continue;
                };
                let m = metres(p, n);
                t.put(vec![
                    k.name(),
                    Cell::word("sorts", k.sort.key()),
                    Cell::whole(pos),
                    Cell::Whole(p.d_mm),
                    Cell::text(self.class(p.ties)),
                    Cell::word("shapes", shape(p.shape)),
                    Cell::Whole(p.length_mm),
                    Cell::whole(n),
                    Cell::Real(m, Unit::M),
                    Cell::Real(m * kg_m(p.d_mm), Unit::Kg),
                ]);
            }
        }
        for ((class, d), m) in self.metres() {
            let cells = [
                ("dia_mm", Cell::Whole(d)),
                ("steel", Cell::text(class)),
                ("total_m", Cell::Real(m, Unit::M)),
                ("mass_kg", Cell::Real(m * kg_m(d), Unit::Kg)),
            ];
            t.sum(Cell::word("sums", "diameter"), &cells);
        }
        let all = Cell::Real(self.kg(), Unit::Kg);
        t.sum(Cell::word("sums", "all"), &[("mass_kg", all)]);
        t
    }

    /// The metres of every class of steel and diameter, the weaker steel first. Stirrups may be of
    /// the same as the bars they hold: that is one steel.
    pub fn metres(&self) -> BTreeMap<(&str, i64), f64> {
        let mut out = BTreeMap::new();
        for p in &self.rebar.positions {
            *out.entry((self.class(p.ties), p.d_mm)).or_insert(0.0) += metres(p, p.n);
        }
        out
    }

    pub fn kg(&self) -> f64 {
        let of = self.metres();
        of.iter().map(|((_, d), m)| m * kg_m(*d)).sum()
    }

    /// `rebar_steel`: what the parts of every mark take of each steel, kg, and how much that is by
    /// the cubic metre of their concrete.
    pub fn by_steel(&self, cast: &Cast, kinds: &[Kind]) -> Table {
        let of: Vec<(&str, i64)> = self.metres().into_keys().collect();
        let mut t = Table::new("rebar_steel", &["mark", "kind", "count"]);
        t.columns.extend(of.iter().map(|(class, d)| Column {
            key: format!("{class}_d{d}"),
            name: Some(format!("{class} \u{2300}{d}")),
        }));
        for key in ["total_kg", "volume_m3", "kg_m3"] {
            t.columns.push(Column::from(key));
        }
        for (k, own) in kinds.iter().zip(self.of_kinds(kinds)) {
            let kg = |(class, d): &(&str, i64)| -> f64 {
                let here = own.iter().filter_map(|(pos, n)| {
                    let p = self.rebar.position(*pos)?;
                    let same = p.d_mm == *d && self.class(p.ties) == *class;
                    same.then(|| metres(p, *n) * kg_m(*d))
                });
                here.sum()
            };
            let each: Vec<f64> = of.iter().map(kg).collect();
            let all: f64 = each.iter().sum();
            if all == 0.0 {
                continue;
            }
            let m3 = volume(cast, k);
            let mut row = vec![
                k.name(),
                Cell::word("sorts", k.sort.key()),
                Cell::whole(k.all.len()),
            ];
            row.extend(each.iter().map(|v| match *v > 0.0 {
                true => Cell::Real(*v, Unit::Kg),
                false => Cell::None,
            }));
            row.extend([
                Cell::Real(all, Unit::Kg),
                Cell::Real(m3, Unit::M3),
                Cell::Real(if m3 > 0.0 { all / m3 } else { 0.0 }, Unit::Kg),
            ]);
            t.put(row);
        }
        let mut row = vec![Cell::word("sums", "all"), Cell::None, Cell::None];
        let keys: Vec<String> = t.columns[3..].iter().map(|c| c.key.clone()).collect();
        let (kg, m3) = (t.total("total_kg"), t.total("volume_m3"));
        for key in keys {
            row.push(match key.as_str() {
                "volume_m3" => Cell::Real(m3, Unit::M3),
                "kg_m3" => Cell::Real(if m3 > 0.0 { kg / m3 } else { 0.0 }, Unit::Kg),
                _ => Cell::Real(t.total(&key), Unit::Kg),
            });
        }
        t.sums.push(row);
        t
    }

    /// `rebar_shapes`: the bent bars. The sides of a stirrup are those between its inner faces,
    /// those of any other bar over its outer ones (GOST 21.501-2018, 6.4.7).
    pub fn shapes(&self) -> Table {
        let bent = |p: &&Position| p.shape != BarShape::Straight;
        let all: Vec<&Position> = self.rebar.positions.iter().filter(bent).collect();
        let most = all.iter().map(|p| p.sides_mm.len()).max().unwrap_or(0);
        let mut t = Table::new("rebar_shapes", &["pos", "dia_mm", "steel", "shape"]);
        for k in 0..most {
            let letter = char::from(b'a' + k as u8);
            t.columns.push(Column {
                key: format!("{letter}_mm"),
                name: Some(letter.to_string()),
            });
        }
        for key in ["bends_deg", "mandrel_mm", "length_mm", "count"] {
            t.columns.push(Column::from(key));
        }
        for p in all {
            let mut row = vec![
                Cell::whole(p.pos),
                Cell::Whole(p.d_mm),
                Cell::text(self.class(p.ties)),
                Cell::word("shapes", shape(p.shape)),
            ];
            let side = |k: usize| p.sides_mm.get(k).map_or(Cell::None, |v| Cell::Whole(*v));
            row.extend((0..most).map(side));
            let bends: Vec<String> = bends(p).iter().map(|v| v.round().to_string()).collect();
            row.extend([
                Cell::text(bends.join(" ")),
                p.mandrel_mm
                    .map_or(Cell::None, |m| Cell::Real(m.0, Unit::Mm)),
                Cell::Whole(p.length_mm),
                Cell::whole(p.n),
            ]);
            t.put(row);
        }
        t
    }

    /// `cutlist`: the bars of the shops by how they are cut; `bar_no` is the number of the first
    /// of them among those of its steel and diameter.
    pub fn cutlist(&self) -> Table {
        let mut t = Table::new(
            "cutlist",
            &[
                "dia_mm",
                "steel",
                "stock_mm",
                "bar_no",
                "count",
                "pos_list",
                "offcut_mm",
            ],
        );
        let mut next: BTreeMap<(&str, i64), u32> = BTreeMap::new();
        for c in &self.rebar.cuts {
            let no = next.entry((self.grade(c.ties), c.d_mm)).or_insert(1);
            let pieces = c.pieces.iter().map(|q| {
                let long = self.rebar.position(q.pos).map_or(0, |p| p.length_mm);
                let of = format!("{} ({long})", q.pos);
                if q.n > 1 {
                    format!("{}\u{d7} {of}", q.n)
                } else {
                    of
                }
            });
            let pieces: Vec<String> = pieces.collect();
            t.put(vec![
                Cell::Whole(c.d_mm),
                Cell::text(self.grade(c.ties)),
                Cell::Whole(c.stock_mm),
                Cell::whole(*no),
                Cell::whole(c.n),
                Cell::text(pieces.join(" + ")),
                Cell::Whole(c.left_mm),
            ]);
            *no += c.n;
        }
        t
    }

    /// The bars to buy: those that are cut, those the chairs need that no offcut gives, and a few
    /// more. In a shop stirrups and bars of one steel, thickness and length are the same bars.
    pub fn buys(&self, p: &Project) -> Vec<Buy> {
        let mut out: Vec<Buy> = Vec::new();
        for c in &self.rebar.cuts {
            let at = out.iter().position(|b| {
                self.grade(b.ties) == self.grade(c.ties)
                    && (b.d_mm, b.stock_mm) == (c.d_mm, c.stock_mm)
            });
            let k = at.unwrap_or_else(|| {
                out.push(Buy {
                    ties: c.ties,
                    d_mm: c.d_mm,
                    stock_mm: c.stock_mm,
                    cut: 0,
                    pieces: 0,
                    m: 0.0,
                    chairs: 0,
                });
                out.len() - 1
            });
            let b = &mut out[k];
            b.ties &= c.ties;
            b.cut += c.n;
            for q in &c.pieces {
                b.pieces += q.n * c.n;
                let of = self.rebar.position(q.pos);
                b.m += of.map_or(0.0, |p| metres(p, q.n * c.n));
            }
        }
        out.sort_by_key(|b| (b.ties, b.d_mm, b.stock_mm));
        // The chairs are bent of the thinnest bars that will do, the longest there are of those.
        let least = rules().steel.chair.d_mm[0];
        let fits = |b: &&mut Buy| !b.ties && b.d_mm >= least;
        let of = out
            .iter_mut()
            .filter(fits)
            .min_by_key(|b| (b.d_mm, -b.stock_mm));
        if let Some(b) = of {
            for c in self.chairs(p) {
                let each = (b.stock_mm / c.length_mm.max(1)).max(1) as u32;
                b.chairs += (c.n - c.of_offcuts).div_ceil(each);
            }
        }
        out
    }

    /// `order`: how many bars to order. What is left over of them is reckoned; the spare ones are
    /// for what is cut or bent wrong.
    pub fn order(&self, p: &Project) -> Table {
        let mut t = Table::new(
            "order",
            &[
                "dia_mm",
                "steel",
                "stock_mm",
                "pieces",
                "total_m",
                "bars_packed",
                "waste_pct",
                "bars_to_order",
                "mass_kg",
            ],
        );
        for b in self.buys(p) {
            t.put(vec![
                Cell::Whole(b.d_mm),
                Cell::text(self.grade(b.ties)),
                Cell::Whole(b.stock_mm),
                Cell::whole(b.pieces),
                Cell::Real(b.m, Unit::M),
                Cell::whole(b.cut),
                Cell::Real(b.waste_pct(), Unit::Pct),
                Cell::whole(b.order()),
                Cell::Real(b.kg(), Unit::Kg),
            ]);
        }
        let all = Cell::Real(t.total("mass_kg"), Unit::Kg);
        t.sum(Cell::word("sums", "all"), &[("mass_kg", all)]);
        t
    }

    /// The chairs under the top nets, the longer first: how many, and how many of them the offcuts
    /// of the cutting list give.
    pub fn chairs(&self, p: &Project) -> Vec<Chairs> {
        let r = &rules().steel.chair;
        let mut out: Vec<Chairs> = Vec::new();
        for q in &self.design.plates {
            for s in &q.slabs {
                let Some((mm2, thick)) = plate(p, &s.id) else {
                    continue;
                };
                // From the top of the lower net to the underside of the upper one.
                let high = thick - q.under_mm.0 - q.over_mm.0 - 4.0 * q.d_mm as f64;
                let long = 2.0 * high.max(0.0) + (r.top_mm + 2 * r.foot_mm) as f64;
                let long = (long / 10.0).ceil() as i64 * 10;
                let apart = (q.chairs_mm * q.chairs_mm) as f64;
                let n = (mm2 / apart).ceil() as u32;
                match out.iter_mut().find(|c| c.length_mm == long) {
                    Some(c) => c.n += n,
                    None => out.push(Chairs {
                        length_mm: long,
                        n,
                        of_offcuts: 0,
                    }),
                }
            }
        }
        out.sort_by_key(|c| -c.length_mm);
        let fits = |c: &&Cut| (r.d_mm[0]..=r.d_mm[1]).contains(&c.d_mm);
        let left = self.rebar.cuts.iter().filter(fits);
        let mut left: Vec<(i64, u32)> = left.map(|c| (c.left_mm, c.n)).collect();
        for c in &mut out {
            for (long, bars) in &mut left {
                let each = (*long / c.length_mm) as u32;
                let open = c.n - c.of_offcuts;
                if each == 0 || open == 0 {
                    continue;
                }
                // Whole offcuts are taken: what is left of one is not looked at again.
                let take = open.div_ceil(each).min(*bars);
                c.of_offcuts += (take * each).min(open);
                *bars -= take;
            }
        }
        out
    }

    /// The bars that have to be tied before each pour: how many of every part by their positions. A
    /// bar goes with the concrete its lowest place is in, and stands there from then on.
    pub fn laid<'b>(&'b self, cast: &Cast) -> BTreeMap<(Pour, &'b str, u32), u32> {
        let mut out = BTreeMap::new();
        for s in &self.rebar.sets {
            let Some(p) = self.rebar.position(s.pos) else {
                continue;
            };
            for i in 0..s.places_mm.len() {
                let axis = s.axis(p, i);
                let low = axis.iter().min_by(|a, b| a[2].total_cmp(&b[2]));
                let pour = low.and_then(|at| cast.pour_at(s.part(), *at));
                if let Some(pour) = pour {
                    *out.entry((pour, s.part(), s.pos)).or_insert(0) += 1;
                }
            }
        }
        out
    }

    /// How many bars of each position have to be tied before each pour.
    pub fn before(&self, cast: &Cast) -> BTreeMap<Pour, BTreeMap<u32, u32>> {
        let mut out: BTreeMap<Pour, BTreeMap<u32, u32>> = BTreeMap::new();
        for ((pour, _, pos), n) in self.laid(cast) {
            *out.entry(pour).or_default().entry(pos).or_insert(0) += n;
        }
        out
    }

    /// `rebar_pours`: what to tie before each pour, by marks and positions.
    pub fn by_pours(&self, p: &Project, cast: &Cast, kinds: &[Kind]) -> Table {
        let mut t = Table::new(
            "rebar_pours",
            &[
                "stage",
                "pour",
                "level",
                "mark",
                "kind",
                "pos",
                "dia_mm",
                "steel",
                "shape",
                "length_mm",
                "count",
                "mass_kg",
            ],
        );
        let at = |part: &str| kinds.iter().position(|k| k.ids().any(|id| id == part));
        let mut of: BTreeMap<(Pour, usize, u32), u32> = BTreeMap::new();
        for ((pour, part, pos), n) in self.laid(cast) {
            if let Some(k) = at(part) {
                *of.entry((pour, k, pos)).or_insert(0) += n;
            }
        }
        for (i, s) in stages(p, cast).iter().enumerate() {
            let [name, level] = pour_name(p, cast, s.pour);
            for ((_, k, pos), n) in of.iter().filter(|(key, _)| key.0 == s.pour) {
                let Some(q) = self.rebar.position(*pos) else {
                    continue;
                };
                t.put(vec![
                    Cell::whole(i + 1),
                    name.clone(),
                    level.clone(),
                    kinds[*k].name(),
                    Cell::word("sorts", kinds[*k].sort.key()),
                    Cell::whole(*pos),
                    Cell::Whole(q.d_mm),
                    Cell::text(self.class(q.ties)),
                    Cell::word("shapes", shape(q.shape)),
                    Cell::Whole(q.length_mm),
                    Cell::whole(*n),
                    Cell::Real(metres(q, *n) * kg_m(q.d_mm), Unit::Kg),
                ]);
            }
        }
        let all = Cell::Real(t.total("mass_kg"), Unit::Kg);
        t.sum(Cell::word("sums", "all"), &[("mass_kg", all)]);
        t
    }

    /// What so many bars weigh, kg.
    pub fn weigh(&self, bars: &BTreeMap<u32, u32>) -> f64 {
        let one = |(pos, n): (&u32, &u32)| {
            let p = self.rebar.position(*pos)?;
            Some(metres(p, *n) * kg_m(p.d_mm))
        };
        bars.iter().filter_map(one).sum()
    }
}

/// Chairs of one length.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chairs {
    /// Of the bar one is bent of.
    pub length_mm: i64,
    pub n: u32,
    pub of_offcuts: u32,
}

impl Chairs {
    /// How thick a bar they are bent of.
    pub fn sizes(&self) -> String {
        let [a, b] = rules().steel.chair.d_mm;
        format!("\u{2300}{a}\u{2013}{b}")
    }
}

/// The plan of a slab or a raft without its openings, mm2, and how thick it is.
fn plate(p: &Project, id: &str) -> Option<(f64, f64)> {
    let st = &p.structure;
    if let Some(s) = st.slabs.iter().find(|s| s.id.as_str() == id) {
        let wells = p.arch.stairs.iter().filter(|t| s.holes.contains(&t.id));
        let wells: Vec<_> = wells.map(|t| t.rect.clone()).collect();
        let ring = |r: &Ring| {
            let points = r.iter().map(|(x, y)| Pt::new(*x, *y));
            Poly::new(points.collect()).area() as f64
        };
        let parts = slab_parts(&s.contour, &wells);
        let open = parts.iter().flat_map(|(_, holes)| holes).map(ring);
        let area = parts.iter().map(|(outer, _)| ring(outer)).sum::<f64>() - open.sum::<f64>();
        return Some((area, s.thickness_mm.0 as f64));
    }
    let f = st.footings.iter().find(|f| f.id.as_str() == id)?;
    let area = poly(f.contour.as_ref()?).area() as f64;
    Some((area, f.thickness_mm?.0 as f64))
}

/// Bars of one diameter and one length to buy.
#[derive(Clone, Debug)]
pub struct Buy {
    /// For stirrups alone.
    pub ties: bool,
    pub d_mm: i64,
    pub stock_mm: i64,
    /// How many are cut, into how many pieces, and how long these are together.
    pub cut: u32,
    pub pieces: u32,
    pub m: f64,
    /// How many more go into chairs.
    pub chairs: u32,
}

impl Buy {
    pub fn order(&self) -> u32 {
        let spare = f64::from(self.cut) * rules().steel.spare_pct / 100.0;
        self.cut + self.chairs + (spare - 1e-9).ceil() as u32
    }

    pub fn waste_pct(&self) -> f64 {
        let all = f64::from(self.cut) * self.stock_mm as f64 / 1000.0;
        if all > 0.0 {
            (1.0 - self.m / all) * 100.0
        } else {
            0.0
        }
    }

    pub fn kg(&self) -> f64 {
        f64::from(self.order()) * self.stock_mm as f64 / 1000.0 * kg_m(self.d_mm)
    }
}

fn shape(s: BarShape) -> &'static str {
    match s {
        BarShape::Straight => "straight",
        BarShape::Leg => "leg",
        BarShape::TwoLegs => "two_legs",
        BarShape::Ring => "ring",
        BarShape::Bent => "bent",
    }
}

/// How far a bar turns at each of its bends, degrees.
pub fn bends(p: &Position) -> Vec<f64> {
    let at: Vec<[f64; 3]> = p.axis_mm.iter().map(|q| q.map(|v| v.0)).collect();
    let way = |a: [f64; 3], b: [f64; 3]| {
        let d = [0, 1, 2].map(|k| b[k] - a[k]);
        let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(1e-9);
        d.map(|v| v / l)
    };
    let one = |w: &[[f64; 3]]| {
        let (a, b) = (way(w[0], w[1]), way(w[1], w[2]));
        let cos: f64 = (0..3).map(|k| a[k] * b[k]).sum();
        libm::acos(cos.clamp(-1.0, 1.0)).to_degrees()
    };
    at.windows(3).map(one).collect()
}
