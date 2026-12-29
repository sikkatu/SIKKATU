// SPDX-License-Identifier: AGPL-3.0-or-later
//! The sections: the house cut open by an upright plane ([`super::planes`]). What the plane goes
//! through has a thick outline and is hatched by what it is made of, layer by layer; what is behind
//! it is drawn thin. The outside walls have the heights they are laid by, the rooms how high they
//! are, the floors and the roof the marks of the list of what they are made of.

use std::collections::BTreeMap;

use sikkatu_geom::{joined, Poly, Shape};
use sikkatu_model::facade::type_of;
use sikkatu_model::lang::list_sep;
use sikkatu_model::solid::Solid;
use sikkatu_model::terrace::parapet_of;
use sikkatu_model::{GridDir, OpeningKind, Project, RoofKind, Space};

use super::blocks::{
    built, faces, ground, landings, pt, rect, seen, strips, Block, Body, Kind, Part,
};
use super::face::{drawn_as, under};
use super::lay::{pages, Spread};
use super::levels::Levels;
use super::makes::Makes;
use super::marks::number;
use super::planes::{planes, Plane};
use super::soft::Soft;
use super::solids::{fillings, roofs, Drawn};
use super::storey::Along;
use super::{storeys, words, Name, Page};
use crate::paper::{style, wide, Fill, Ink, Paper, Stand, Taken, P2};
use crate::rafters::metres;
use crate::row::Room;
use crate::view::{look, Eye, Seen};

/// The first row of sizes beside a section, and from it to the next, millimetres of paper.
const FIRST_MM: f64 = 9.0;
const NEXT_MM: f64 = 7.0;
/// From the last row to where the lines of the heights begin: its numbers stand between.
const LEVELS_MM: f64 = 3.0;
/// What stands over a section: its name.
const NAME_MM: f64 = 14.0;
/// How far the ground goes on beside the house, millimetres of paper.
const GROUND_MM: f64 = 6.0;
/// Under the ground there is so much room at the least, millimetres of paper: a house whose
/// foundation is not chosen yet has nothing there, and the heights have their numbers.
const DOWN_MM: f64 = 9.0;
/// Of the piles under the foundation so much is drawn, millimetres.
const PILE_MM: f64 = 900.0;
/// The circle of the mark of a floor.
const MARK_MM: f64 = 3.4;

/// What the plane goes through, of one stuff and in one piece.
struct Piece {
    part: Part,
    fill: Option<Fill>,
    ids: Vec<String>,
    of: Shape,
}

/// A room the plane goes through: from where to where, its floor and how high that lies.
struct Hall<'p> {
    own: &'p Space,
    u: P2,
    /// The stretches of it that have a floor: not where a stair comes up.
    floors: Vec<P2>,
    floor: f64,
}

impl Hall<'_> {
    /// Its widest stretch with a floor.
    fn widest(&self) -> Option<P2> {
        let wide = |u: &P2| u[1] - u[0];
        self.floors
            .iter()
            .copied()
            .max_by(|a, b| wide(a).total_cmp(&wide(b)))
    }
}

struct Section<'p> {
    p: &'p Project,
    plane: Plane,
    pieces: Vec<Piece>,
    roof: Vec<(String, Shape)>,
    bodies: Vec<Body>,
    seen: Seen,
    halls: Vec<Hall<'p>>,
    /// The box of all of it: to the right and up.
    reach: [f64; 4],
    /// The axes with their places to the right.
    axes: Vec<(f64, String)>,
    /// The heights the outside walls at its two ends are laid by, and the heights of the storeys.
    walls: [Vec<f64>; 2],
    storeys: Vec<f64>,
    levels: Vec<f64>,
}

/// A section with the number of the sheet it is on.
type On = (Plane, String);

/// The two sections on as few sheets as they need, with the list of what the floors are made of;
/// and which of them is on which sheet.
pub(super) fn sheets(
    p: &Project,
    first: usize,
    name: Name,
) -> Result<(Vec<Page>, Vec<On>), String> {
    let blocks = built(p);
    let all = planes(p).into_iter();
    let all: Vec<Section> = all.filter_map(|q| Section::new(p, q, &blocks)).collect();
    let sizes = |k: f64| -> Vec<P2> {
        let size = |s: &Section| {
            let [left, below, right, above] = s.margins(k);
            let [x0, _, x1, y1] = s.reach;
            [
                (x1 - x0) / k + left + right,
                (y1 - s.low(k)) / k + below + above,
            ]
        };
        all.iter().map(size).collect()
    };
    let makes = Makes::new(p);
    let list = makes.list();
    let more: Vec<P2> = list.iter().map(|l| l.size()).collect();
    let (laid, spots) = pages(&sizes, &more, true).ok_or("a section is larger than any paper")?;
    let (mut out, mut on) = (Vec::new(), Vec::new());
    for (n, mut sheet) in laid.into_iter().enumerate() {
        let number = format!("A-{}", first + n);
        // The list is read beside every section.
        let here = spots.iter().any(|s| s.0 == n);
        let told = (!here && list.is_some()).then(|| {
            let there = format!("A-{}", first + spots.first().map_or(0, |s| s.0));
            words().note("makes", &[("sheet", there)])
        });
        let told = told.and_then(|t| {
            let long = wide(&t) * style().letters_mm.usual;
            Some((t, sheet.put([long, style().letters_mm.usual + 1.0])?))
        });
        sheet.centre();
        let own: Vec<&Section> = sheet.on.iter().map(|i| &all[*i]).collect();
        let mut paper = Paper::new(sheet.scale)?;
        for (at, s) in own.iter().enumerate() {
            s.draw(&mut paper, zero(&sheet, at, s), &makes, name);
        }
        for (l, spot) in list.iter().zip(&spots).filter(|(_, s)| s.0 == n) {
            l.draw(&mut paper, sheet.corner(spot.1)[1]);
        }
        if let Some((text, at)) = told {
            let foot = sheet.corner(at)[0];
            paper.text(&text, foot, style().letters_mm.usual, Stand::Left, "TEXT");
        }
        on.extend(own.iter().map(|s| (s.plane.clone(), number.clone())));
        let names: Vec<String> = own.iter().map(|s| s.plane.name.clone()).collect();
        let title = match &names[..] {
            [one] => words().title("cut", &[("name", one.clone())]),
            all => words().title("cuts", &[("names", all.join(list_sep()))]),
        };
        out.push(Page {
            number,
            name: format!("sections-{}", n + 1),
            title,
            paper,
            format: sheet.format,
            corner: [0.0; 2],
        });
    }
    Ok((out, on))
}

/// Where on a sheet the place of a section is that is to the right of nothing and at the height 0.
fn zero(sheet: &Spread, at: usize, s: &Section) -> P2 {
    let k = sheet.scale;
    let ([low, _], [left, below, ..]) = (sheet.corner(at), s.margins(k));
    [
        low[0] + left * k - s.reach[0],
        low[1] + below * k - s.low(k),
    ]
}

fn rings(of: &Shape) -> Vec<Vec<P2>> {
    let one = |r: &Poly| {
        r.points()
            .iter()
            .map(|q| [q.x as f64, q.y as f64])
            .collect()
    };
    of.rings().map(one).collect()
}

/// The box around shapes.
fn around<'s>(all: impl Iterator<Item = &'s Shape>) -> [f64; 4] {
    let points = all.flat_map(|s| s.outer.points());
    points.fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |r, q| {
        let (x, y) = (q.x as f64, q.y as f64);
        [r[0].min(x), r[1].min(y), r[2].max(x), r[3].max(y)]
    })
}

/// What the plane goes through: bodies of the frame that touch are one, and where two overlap the
/// frame has the place.
fn pieces(blocks: &[Block], plane: &Plane, low: f64) -> Vec<Piece> {
    const FAR: f64 = 1e6;
    let deep: Shape = rect([-FAR, FAR], [low - FAR, low]);
    let own: Vec<(&Block, Vec<Shape>)> = blocks
        .iter()
        .map(|b| (b, b.form.at(&plane.look, plane.near)))
        .filter(|(_, of)| !of.is_empty())
        .collect();
    let of_part = |part: Part| -> Vec<Shape> {
        let all = own.iter().filter(|(b, _)| b.part == part);
        all.flat_map(|(_, of)| of.clone()).collect()
    };
    let (frame, base) = (of_part(Part::Frame), of_part(Part::Foundation));
    let mut out = Vec::new();
    for part in [Part::Frame, Part::Foundation, Part::Ground, Part::Pile] {
        let mut cut: Vec<Shape> = vec![deep.clone()];
        match part {
            Part::Frame => {}
            Part::Foundation => cut.extend(frame.clone()),
            _ => cut.extend(frame.iter().chain(&base).cloned()),
        }
        for of in joined(&of_part(part), &cut).unwrap_or_default().shapes {
            // Those of the bodies that are in this piece.
            let holds = |s: &Shape| {
                let [x0, y0, x1, y1] = around(std::iter::once(s));
                of.outer.contains(pt([(x0 + x1) / 2.0, (y0 + y1) / 2.0]))
            };
            let all = own
                .iter()
                .filter(|(b, all)| b.part == part && all.iter().any(holds));
            let mut ids: Vec<String> = all.map(|(b, _)| b.id.clone()).collect();
            ids.dedup();
            out.push(Piece {
                part,
                fill: Some(Fill::Concrete),
                ids,
                of,
            });
        }
    }
    let poured: Vec<Shape> = frame.into_iter().chain(base).chain([deep]).collect();
    for (b, of) in &own {
        if !matches!(b.part, Part::Core | Part::Layer(_) | Part::Floor(_)) {
            continue;
        }
        for of in joined(of, &poured).unwrap_or_default().shapes {
            out.push(Piece {
                part: b.part,
                fill: b.fill,
                ids: vec![b.id.clone()],
                of,
            });
        }
    }
    out
}

impl<'p> Section<'p> {
    fn new(p: &'p Project, plane: Plane, blocks: &[Block]) -> Option<Section<'p>> {
        let feet = blocks.iter().filter(|b| b.part == Part::Foundation);
        let feet = feet.filter_map(|b| match &b.form {
            super::blocks::Form::Level { z, .. } => Some(z[0]),
            _ => None,
        });
        let low = feet.fold(f64::MAX, f64::min).min(ground(p)) - PILE_MM;
        let pieces = pieces(blocks, &plane, low);
        let mut bodies = Vec::new();
        let (from, near) = (&plane.look, plane.near);
        let mut all = seen(p, true);
        all.extend(super::blocks::under_ground(p, low));
        faces(&all, from, f64::MIN, near, &mut bodies);
        fillings(p, from, near, &mut bodies);
        roofs(p, &mut bodies);
        // What is cut hides what is behind it.
        for q in &pieces {
            let on = |v: P2| from.at(v[0], v[1], near);
            let faces = strips(&q.of)
                .into_iter()
                .map(|r| r.map(on).to_vec())
                .collect();
            let id = q.ids.first().cloned().unwrap_or_default();
            let solid = Solid {
                faces,
                edges: Vec::new(),
            };
            bodies.push(Body {
                kind: Kind::Frame,
                id,
                solid,
            });
        }
        let solids: Vec<Solid> = bodies.iter().map(|b| b.solid.clone()).collect();
        let eye = Eye::new(
            [0.0; 3],
            [from.right[0], from.right[1], 0.0],
            [0.0, 0.0, 1.0],
        );
        let seen = look(&solids, &eye, Some(near), f64::MAX);
        let mut by_roof: BTreeMap<&str, Vec<Shape>> = BTreeMap::new();
        for (n, ring) in &seen.cuts {
            let of = Poly::new(ring.iter().map(|q| pt(*q)).collect());
            by_roof.entry(&bodies[*n].id).or_default().push(of.into());
        }
        let mut roof = Vec::new();
        for (id, of) in &by_roof {
            let all = joined(of, &[]).unwrap_or_default().shapes;
            roof.extend(all.into_iter().map(|s| (id.to_string(), s)));
        }
        let cut = around(
            pieces
                .iter()
                .map(|q| &q.of)
                .chain(roof.iter().map(|r| &r.1)),
        );
        let ends = seen
            .strokes
            .iter()
            .filter(|s| !s.cut)
            .flat_map(|s| [s.a, s.b]);
        let reach = ends.fold(cut, |r, q| {
            [
                r[0].min(q[0]),
                r[1].min(q[1]),
                r[2].max(q[0]),
                r[3].max(q[1]),
            ]
        });
        if reach[0] > reach[2] {
            return None;
        }
        let mut s = Section {
            p,
            plane,
            pieces,
            roof,
            bodies,
            seen,
            halls: Vec::new(),
            reach,
            axes: Vec::new(),
            walls: [Vec::new(), Vec::new()],
            storeys: Vec::new(),
            levels: Vec::new(),
        };
        s.halls = s.halls();
        s.axes = s.axes();
        s.walls = [s.heights(false), s.heights(true)];
        s.storeys = s.storeys();
        s.levels = s.levels();
        Some(s)
    }

    /// How low it goes at a scale: down to its foundation, with room under the ground.
    fn low(&self, k: f64) -> f64 {
        self.reach[1].min(ground(self.p) - DOWN_MM * k)
    }

    /// The rooms the plane goes through.
    fn halls(&self) -> Vec<Hall<'p>> {
        let from = &self.plane.look;
        let mut out = Vec::new();
        for s in &self.p.arch.spaces {
            let Some(l) = self.p.levels.iter().find(|l| l.id == s.level) else {
                continue;
            };
            let floor = l.elevation_mm.0 as f64;
            let own = |q: &&Piece| matches!(q.part, Part::Floor(_)) && q.ids[0] == s.id.as_str();
            let laid = self
                .pieces
                .iter()
                .filter(own)
                .map(|q| around(std::iter::once(&q.of)));
            let laid: Vec<P2> = laid.map(|b| [b[0], b[2]]).collect();
            for (ring, _) in sikkatu_model::extent::free_floor(self.p, s) {
                let ring = ring.iter().map(|(x, y)| sikkatu_geom::Pt::new(*x, *y));
                let of = Poly::new(ring.collect()).into();
                let form = super::blocks::Form::Level { of, z: [0.0, 1.0] };
                for one in form.at(from, self.plane.near) {
                    let [x0, _, x1, _] = around(std::iter::once(&one));
                    if x1 - x0 < 300.0 {
                        continue;
                    }
                    let mut floors: Vec<P2> = laid.clone();
                    floors.retain(|u| u[0] > x0 - 1.0 && u[1] < x1 + 1.0);
                    floors.sort_by(|a, b| a[0].total_cmp(&b[0]));
                    floors.dedup();
                    out.push(Hall {
                        own: s,
                        u: [x0, x1],
                        floors,
                        floor,
                    });
                }
            }
        }
        out
    }

    /// The level underside of what is over a place of a room; none where a slanted one is.
    fn ceiling(&self, u: f64, floor: f64) -> Option<f64> {
        let at = |x: f64| {
            let all = self
                .pieces
                .iter()
                .filter(|q| matches!(q.part, Part::Frame | Part::Core));
            let low = all.flat_map(|q| super::blocks::through(&q.of, 0, x));
            low.map(|z| z[0])
                .filter(|z| *z > floor + 1500.0)
                .fold(f64::MAX, f64::min)
        };
        let z = at(u + 0.25);
        (z < f64::MAX && (at(u + 100.25) - z).abs() < 1.0).then_some(z)
    }

    /// The axes of the plan across the plane.
    fn axes(&self) -> Vec<(f64, String)> {
        let right = self.plane.look.right;
        let dir = if right[0].abs() > 0.5 {
            GridDir::X
        } else {
            GridDir::Y
        };
        let c = right[0] + right[1];
        let own = self.p.grid.iter().filter(|g| g.dir == dir);
        let mut all: Vec<(f64, String)> = own
            .map(|g| (g.pos_mm.0 as f64 * c, g.label.clone()))
            .collect();
        // Not those of a wing one does not see from here.
        all.retain(|g| self.reach[0] - 1.0 <= g.0 && g.0 <= self.reach[2] + 1.0);
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        all
    }

    /// The heights the outside wall at one end is laid by: from the ground over its doors and
    /// windows to its top.
    fn heights(&self, right: bool) -> Vec<f64> {
        let from = &self.plane.look;
        let mut out = Vec::new();
        for l in storeys(self.p) {
            let mut best: Option<(f64, Vec<f64>)> = None;
            for w in self
                .p
                .arch
                .walls
                .iter()
                .filter(|w| w.external && w.level == l.id)
            {
                let Some(line) = Along::of(w) else { continue };
                let along = line.way[0] * from.out[0] + line.way[1] * from.out[1];
                let t = (self.plane.near - from.see(line.from)[1]) * along;
                if along.abs() < 0.5 || t < 0.0 || t > line.long || parapet_of(self.p, w).is_some()
                {
                    continue;
                }
                let u = from.see(line.at(t, 0.0))[0] * if right { 1.0 } else { -1.0 };
                let z0 = l.elevation_mm.0 as f64;
                // Under a pitched roof it goes on over the storey.
                let (top, high) = (w.top_at(t), l.height_mm.0 as f64);
                let mut own = vec![z0, z0 + top.min(high), z0 + top];
                let holes = self.p.arch.openings.iter().filter(|o| o.host == w.id);
                for o in holes {
                    let (a, b) = (o.offset_mm.0 as f64, (o.offset_mm.0 + o.width_mm.0) as f64);
                    if a < t && t < b {
                        own.extend([o.sill_mm.0, o.head_mm.0].map(|v| z0 + v as f64));
                    }
                }
                if best.as_ref().is_none_or(|(v, _)| u > *v) {
                    best = Some((u, own));
                }
            }
            out.extend(best.into_iter().flat_map(|b| b.1));
        }
        let there = self.there();
        out.retain(|z| there.iter().any(|v| (v - z).abs() < 1.0));
        if !out.is_empty() {
            out.push(ground(self.p));
        }
        out.sort_by(f64::total_cmp);
        out.dedup_by(|a, b| (*a - *b).abs() < 1.0);
        out
    }

    fn storeys(&self) -> Vec<f64> {
        let mut out: Vec<f64> = vec![ground(self.p)];
        for l in storeys(self.p) {
            let z = l.elevation_mm.0 as f64;
            out.extend([z, z + l.height_mm.0 as f64]);
        }
        // Where the plane goes through a lower wing alone there is no upper storey, or its top is
        // hidden behind the eaves.
        let mut there = self.there();
        there.push(ground(self.p));
        out.retain(|z| there.iter().any(|v| (v - z).abs() < 1.0));
        out.sort_by(f64::total_cmp);
        out.dedup_by(|a, b| (*a - *b).abs() < 1.0);
        out
    }

    /// The heights something drawn is at.
    fn there(&self) -> Vec<f64> {
        let roof = self.roof.iter().map(|r| &r.1);
        let cut = self.pieces.iter().map(|q| &q.of).chain(roof);
        let cut = cut.flat_map(|s| s.outer.points()).map(|q| q.y as f64);
        let lines = self.seen.strokes.iter().flat_map(|s| [s.a[1], s.b[1]]);
        cut.chain(lines).collect()
    }

    /// The heights one builds by: the foundation, the ground, the floors, the roof.
    fn levels(&self) -> Vec<f64> {
        let mut out: Vec<f64> = vec![ground(self.p)];
        out.extend(self.p.levels.iter().map(|l| l.elevation_mm.0 as f64));
        let feet = self.pieces.iter().filter(|q| q.part == Part::Foundation);
        let foot = feet
            .map(|q| around(std::iter::once(&q.of))[1])
            .fold(f64::MAX, f64::min);
        out.extend((foot < f64::MAX).then_some(foot));
        // The eaves, the ridge and the parapets where one sees them.
        out.extend(super::face::roof_levels(self.p, &self.there()));
        out.sort_by(f64::total_cmp);
        out.dedup_by(|a, b| (*a - *b).abs() < 5.0);
        out
    }

    /// What stands about it: on the left, below, on the right and above, millimetres of paper.
    fn margins(&self, k: f64) -> [f64; 4] {
        let rows = if self.own(0) {
            FIRST_MM + NEXT_MM
        } else {
            FIRST_MM
        };
        let left = rows + LEVELS_MM + Levels::new(self.levels.clone(), k).deep();
        let right = if self.own(1) {
            FIRST_MM + 1.5
        } else {
            GROUND_MM
        };
        let below = super::face::deep_under(&self.axes, k);
        [left + 1.0, below, right + 1.0, NAME_MM]
    }

    /// Whether the outside wall at an end has heights of its own: doors or windows.
    fn own(&self, end: usize) -> bool {
        let told = |z: &f64| self.storeys.iter().any(|v| (v - z).abs() < 1.0);
        self.walls[end].iter().any(|z| !told(z))
    }

    /// Draws it so that the place to the right of nothing and at the height 0 is at `zero`.
    fn draw(&self, paper: &mut Paper, zero: P2, makes: &Makes, name: Name) {
        let k = paper.scale;
        let on = |q: P2| [zero[0] + q[0], zero[1] + q[1]];
        let mut drawn = Drawn::default();
        let mut taken = Taken::default();
        let mut soft = Soft::default();
        for q in &self.pieces {
            let all: Vec<Vec<P2>> = rings(&q.of)
                .into_iter()
                .map(|r| r.into_iter().map(on).collect())
                .collect();
            // The air in a wall is what is left between its layers.
            let air = q.fill.is_none() && matches!(q.part, Part::Layer(_));
            if air {
                continue;
            }
            if let Some(fill) = q.fill {
                paper.fill_all(&all, fill);
            }
            let (layer, ink) = match q.part {
                Part::Frame | Part::Ground => ("COL", Ink::Cut),
                Part::Foundation | Part::Pile => ("COL", Ink::Cut),
                Part::Core => ("WALL", Ink::Cut),
                Part::Layer(_) => ("WALL-LAYER", Ink::Seen),
                Part::Floor(_) => ("FLOOR", Ink::Thin),
            };
            paper.shows(q.ids.iter().map(|id| name(id)).collect());
            for ring in &all {
                paper.path(ring, true, layer, ink);
            }
            for ring in rings(&q.of) {
                for (i, a) in ring.iter().enumerate() {
                    let b = ring[(i + 1) % ring.len()];
                    drawn.left(*a, b);
                    taken.line(*a, b);
                }
            }
            for [a, b, c, d] in strips(&q.of) {
                taken.take([a[0], a[1].min(b[1])], [b[0], c[1].max(d[1])]);
            }
        }
        self.roof(paper, zero, &mut drawn, name);
        for s in self.seen.strokes.iter().filter(|s| !s.cut) {
            let b = &self.bodies[s.of];
            let (layer, _) = drawn_as(b.kind);
            for ends in drawn.left(s.a, s.b) {
                soft.line(ends, (layer, Ink::Thin), &[name(&b.id)], &mut taken);
            }
        }
        self.openings(paper, zero, name);
        paper.shows(Vec::new());
        self.earth(paper, zero);
        self.names(paper, zero, &mut taken, &mut soft);
        self.rooms(paper, zero, makes, (&mut taken, &mut soft));
        soft.draw(paper, zero);
        self.sizes(paper, zero);
        under(paper, zero, self.low(k), &self.axes);
        let title = words().title("cut", &[("name", self.plane.name.clone())]);
        let l = &style().letters_mm;
        let foot = on([
            (self.reach[0] + self.reach[2]) / 2.0,
            self.reach[3] + 7.0 * k,
        ]);
        paper.text(&title, foot, l.title - 0.5, Stand::Middle, "TEXT");
    }

    /// The roof where the plane goes through it.
    fn roof(&self, paper: &mut Paper, zero: P2, drawn: &mut Drawn, name: Name) {
        let on = |q: P2| [zero[0] + q[0], zero[1] + q[1]];
        for (id, of) in &self.roof {
            let flat = self
                .p
                .arch
                .roofs
                .iter()
                .any(|r| r.id.as_str() == id && r.kind == RoofKind::Flat);
            let all: Vec<Vec<P2>> = rings(of)
                .into_iter()
                .map(|r| r.into_iter().map(on).collect())
                .collect();
            paper.fill_all(&all, if flat { Fill::Mortar } else { Fill::Foam });
            paper.shows(vec![name(id)]);
            for ring in &all {
                paper.path(ring, true, "COVER", Ink::Cut);
            }
            for ring in rings(of) {
                for (i, a) in ring.iter().enumerate() {
                    drawn.left(*a, ring[(i + 1) % ring.len()]);
                }
            }
        }
        paper.shows(Vec::new());
    }

    /// The doors and windows the plane goes through: the frame at the sill and at the head, and the
    /// pane or the leaf between them.
    fn openings(&self, paper: &mut Paper, zero: P2, name: Name) {
        const BAR: f64 = 60.0;
        let from = &self.plane.look;
        for o in &self.p.arch.openings {
            let host = self.p.arch.walls.iter().find(|w| w.id == o.host);
            let Some((w, line)) = host.and_then(|w| Some((w, Along::of(w)?))) else {
                continue;
            };
            let level = self.p.levels.iter().find(|l| l.id == w.level);
            let (Some(l), Some(wall)) = (level, type_of(self.p, w)) else {
                continue;
            };
            let along = line.way[0] * from.out[0] + line.way[1] * from.out[1];
            let t = (self.plane.near - from.see(line.from)[1]) * along;
            let (a, b) = (o.offset_mm.0 as f64, (o.offset_mm.0 + o.width_mm.0) as f64);
            if along.abs() < 0.5 || t <= a || b <= t {
                continue;
            }
            let ty = self
                .p
                .lib
                .opening_types
                .iter()
                .find(|q| q.id == o.opening_type);
            let [inside, core] = wall.faces();
            let deep = ty.map_or(75.0, |q| q.depth_or_default().0 as f64);
            let middle = (core - inside) / 2.0;
            let place = |q: f64| from.see(line.at(t, q))[0];
            let z0 = l.elevation_mm.0 as f64;
            let z = [o.sill_mm.0, o.head_mm.0].map(|v| z0 + v as f64);
            let (layer, door) = match o.kind {
                OpeningKind::Door => ("DOOR", true),
                OpeningKind::Window => ("WINDOW", false),
            };
            paper.shows(vec![name(o.id.as_str())]);
            let mut ring = |half: f64, z: P2, ink: Ink| {
                let u = [place(middle - half), place(middle + half)];
                let all = [[u[0], z[0]], [u[1], z[0]], [u[1], z[1]], [u[0], z[1]]];
                let all = all.map(|q| [zero[0] + q[0], zero[1] + q[1]]);
                paper.path(&all, true, layer, ink);
            };
            ring(deep / 2.0, [z[1] - BAR, z[1]], Ink::Seen);
            if door {
                ring(20.0, [z[0], z[1] - BAR], Ink::Thin);
            } else {
                ring(deep / 2.0, [z[0], z[0] + BAR], Ink::Seen);
                ring(12.0, [z[0] + BAR, z[1] - BAR], Ink::Thin);
            }
        }
        paper.shows(Vec::new());
    }

    /// The ground beside the house.
    fn earth(&self, paper: &mut Paper, zero: P2) {
        let k = paper.scale;
        let z = ground(self.p);
        let floor = storeys(self.p)
            .first()
            .map_or(0.0, |l| l.elevation_mm.0 as f64);
        // What stands in the ground or on it takes the place from the grass.
        let mut own: Vec<P2> = Vec::new();
        for q in self.pieces.iter().filter(|q| q.part != Part::Pile) {
            let [x0, y0, x1, y1] = around(std::iter::once(&q.of));
            if y0 < floor + 1.0 && y1 > z {
                own.push([x0, x1]);
            }
        }
        own.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let mut at = self.reach[0] - GROUND_MM * k;
        let end = self.reach[2] + GROUND_MM * k;
        let mut free: Vec<P2> = Vec::new();
        for [a, b] in own {
            if a - at > 1.0 {
                free.push([at, a]);
            }
            at = at.max(b);
        }
        if end - at > 1.0 {
            free.push([at, end]);
        }
        for [a, b] in free {
            let on = |u: f64, down: f64| [zero[0] + u, zero[1] + z - down * k];
            paper.line(on(a, 0.0), on(b, 0.0), "GROUND", Ink::Frame);
            // Three strokes aslant, again and again.
            let mut u = a + 1.0 * k;
            while u + 3.4 * k < b {
                for i in 0..3 {
                    let x = u + f64::from(i) * 0.9 * k;
                    paper.line(on(x + 1.5 * k, 0.0), on(x, 1.5), "GROUND", Ink::Thin);
                }
                u += 7.0 * k;
            }
        }
    }

    /// The rooms from the widest.
    fn by_width(&self) -> Vec<&Hall<'_>> {
        let mut out: Vec<&Hall> = self.halls.iter().collect();
        out.sort_by(|a, b| (b.u[1] - b.u[0]).total_cmp(&(a.u[1] - a.u[0])));
        out
    }

    /// The names of the rooms, or their numbers where a name has no room.
    fn names(&self, paper: &mut Paper, zero: P2, taken: &mut Taken, soft: &mut Soft) {
        let k = paper.scale;
        let l = &style().letters_mm;
        let on = |q: P2| [zero[0] + q[0], zero[1] + q[1]];
        for h in self.by_width() {
            let names = [h.own.name.clone(), number(self.p, h.own)];
            for text in names {
                let long = wide(&text) * l.usual * k;
                if long > h.u[1] - h.u[0] - 2.0 * k {
                    continue;
                }
                // In the middle of the room first, then farther and farther from it.
                let mut places = Vec::new();
                let middle = (h.u[0] + h.u[1] - long) / 2.0;
                let spare = (h.u[1] - h.u[0] - long) / 2.0 - k;
                // That of a terrace is between its parapets.
                let mut heights = [1500.0, 1800.0, 1200.0, 2100.0, 2400.0, 900.0, 700.0, 500.0];
                if h.own.open_sky.is_some() {
                    heights.reverse();
                }
                for up in heights {
                    for i in 0..=24 {
                        let off = f64::from((i + 1) / 2) / 12.0 * spare;
                        let u = middle + if i % 2 == 0 { off } else { -off };
                        places.push(([u, h.floor + up], [1.0, 0.0]));
                    }
                }
                if let Some((at, way)) = taken.airy(&places, [long, l.usual * k], 0.8 * k) {
                    paper.text(&text, on(at), l.usual, Stand::Left, "ROOM");
                    soft.word_along((at, way), long, l.usual * k);
                    break;
                }
            }
        }
    }

    /// How high the rooms are, and the marks of the floors and of the roof.
    fn rooms(
        &self,
        paper: &mut Paper,
        zero: P2,
        makes: &Makes,
        (taken, soft): (&mut Taken, &mut Soft),
    ) {
        let k = paper.scale;
        let l = &style().letters_mm;
        let on = |q: P2| [zero[0] + q[0], zero[1] + q[1]];
        // The mark of every floor once on a storey, in its widest room.
        let mut told: Vec<(i64, String)> = Vec::new();
        let order = self.by_width();
        for h in &order {
            let Some(m) = makes.of(h.own.id.as_str()) else {
                continue;
            };
            let key = (h.floor as i64, m.mark.clone());
            if told.contains(&key) {
                continue;
            }
            let Some(on) = h.widest().filter(|u| u[1] - u[0] > 1.5 * MARK_MM * k) else {
                continue;
            };
            let r = MARK_MM * k;
            let places: Vec<P2> = [7.0, 10.0, 14.0]
                .iter()
                .flat_map(|up| {
                    let at = |t: f64| on[0] + (on[1] - on[0]) * t;
                    [0.8, 0.2, 0.65, 0.35, 0.5].map(|t| [at(t), h.floor + up * k])
                })
                .collect();
            let free = |c: &&P2| {
                let inside = c[0] - r > h.u[0] && c[0] + r < h.u[1];
                inside && taken.under(&[c[0] - r, c[1] - r, c[0] + r, c[1] + r]) == (false, 0)
            };
            let Some(c) = places.iter().find(free) else {
                continue;
            };
            told.push(key);
            self.mark(paper, zero, *c, [c[0], h.floor + 20.0], &m.mark);
            taken.take([c[0] - r, h.floor], [c[0] + r, c[1] + r]);
            soft.word([c[0] - r, c[1] - r, c[0] + r, c[1] + r]);
        }
        self.landings(paper, zero, taken, soft);
        for (id, of) in &self.roof {
            let Some(m) = makes.of(id) else { continue };
            if told.iter().any(|t| t.1 == m.mark) {
                continue;
            }
            // Over the roof, beside the name of the section.
            let [x0, _, x1, _] = around(std::iter::once(of));
            let top = |u: f64| {
                let all = super::blocks::through(of, 0, u + 0.25);
                all.last().map(|z| (z[0] + z[1]) / 2.0)
            };
            let long = wide(&words().title("cut", &[("name", self.plane.name.clone())]));
            let half = (long * (l.title - 0.5) / 2.0 + 2.0) * k;
            let middle = (self.reach[0] + self.reach[2]) / 2.0;
            let r = MARK_MM * k;
            let free = |c: &P2| {
                let aside = (c[0] - middle).abs() > half + r;
                aside || c[1] + r < self.reach[3] + 5.0 * k
            };
            let places = [0.25, 0.75, 0.15, 0.85, 0.05, 0.95].map(|t| x0 + (x1 - x0) * t);
            let up = [10.0, 14.0, 18.0, 24.0];
            let own = up.iter().flat_map(|up| {
                let at = |u: &f64| Some(([*u, top(*u)? + up * k], [*u, top(*u)?]));
                places.iter().filter_map(at).collect::<Vec<_>>()
            });
            let own: Vec<(P2, P2)> = own.collect();
            let clear = |c: &P2| {
                let b = [c[0] - r, c[1] - r, c[0] + r, c[1] + r];
                free(c) && taken.under(&b) == (false, 0)
            };
            let best = own
                .iter()
                .find(|(c, _)| clear(c))
                .or(own.iter().find(|(c, _)| free(c)));
            if let Some((c, to)) = best.or(own.first()) {
                told.push((0, m.mark.clone()));
                self.mark(paper, zero, *c, *to, &m.mark);
                soft.word([c[0] - r, c[1] - r, c[0] + r, c[1] + r]);
            }
        }
        // How high the rooms are, once on a storey where that is the same.
        let mut high: Vec<(i64, i64)> = Vec::new();
        for h in order.iter().filter(|h| h.own.open_sky.is_none()) {
            let Some([a, b]) = h.widest() else { continue };
            let floor = h.floor + super::makes::over_floor(self.p, h.own);
            for t in [0.12, 0.88, 0.3, 0.7, 0.5] {
                let u = a + (b - a) * t;
                let Some(over) = self.ceiling(u, h.floor) else {
                    continue;
                };
                let key = (h.floor as i64, (over - floor) as i64);
                let ends = [[u, floor], [u, over]];
                let at = paper.number_at(ends, [0.0, 1.0], [u, 0.0], 0.5);
                let line = [u - k, floor + 3.0 * k, u + k, over - 3.0 * k];
                if high.contains(&key) || taken.under(&at) != (false, 0) || taken.under(&line).0 {
                    continue;
                }
                high.push(key);
                let [a, b] = ends.map(on);
                paper.dim(a, b, [0.0, 1.0], on([u, 0.0]));
                taken.take([at[0], at[1]], [at[2], at[3]]);
                taken.line([u, floor], [u, over]);
                soft.word(at);
                break;
            }
        }
    }

    /// How high the landings are the plane goes through, each in its box on the landing.
    fn landings(&self, paper: &mut Paper, zero: P2, taken: &mut Taken, soft: &mut Soft) {
        let k = paper.scale;
        let from = &self.plane.look;
        let high = style().letters_mm.usual;
        for l in self.p.arch.stairs.iter().flat_map(|s| landings(self.p, s)) {
            let ends = [[l.at[0], l.at[1]], [l.at[2], l.at[3]]].map(|q| from.see(q));
            let [[a, u], [b, v]] = ends;
            if !(u.min(v)..=u.max(v)).contains(&self.plane.near) {
                continue;
            }
            let text = metres(l.top);
            let size = [(wide(&text) * high + 2.0) * k, (high + 1.8) * k];
            // One longer than the landing begins or ends with it: there is a wall at one end.
            let (low, room) = (a.min(b) + 0.6 * k, (b - a).abs() - size[0] - 1.2 * k);
            let along: &[f64] = match room > 0.0 {
                true => &[0.5, 0.25, 0.75, 0.0, 1.0],
                false => &[0.0, 1.0],
            };
            let up = [1.0, 2.0, 4.0, 6.0];
            let places = up.iter().flat_map(|up| {
                let at = move |t: &f64| ([low + room * t, l.top + up * k], [1.0, 0.0]);
                along.iter().map(at)
            });
            let clear = |(at, _): &(P2, P2)| {
                let b = [at[0], at[1], at[0] + size[0], at[1] + size[1]];
                !taken.under(&b).0
            };
            let places: Vec<(P2, P2)> = places.filter(clear).collect();
            if let Some((at, way)) = taken.airy(&places, size, 0.3 * k) {
                let on = [zero[0] + at[0], zero[1] + at[1]];
                let to = [on[0] + size[0], on[1] + size[1]];
                let ring = [on, [to[0], on[1]], to, [on[0], to[1]]];
                paper.path(&ring, true, "TEXT", Ink::Thin);
                paper.text(
                    &text,
                    [on[0] + k, on[1] + 0.9 * k],
                    high,
                    Stand::Left,
                    "TEXT",
                );
                soft.word_along((at, way), size[0], size[1]);
            }
        }
    }

    /// The mark of a floor or of a roof in its circle, and a line from it to what it tells.
    fn mark(&self, paper: &mut Paper, zero: P2, c: P2, to: P2, mark: &str) {
        let k = paper.scale;
        let on = |q: P2| [zero[0] + q[0], zero[1] + q[1]];
        let high = style().letters_mm.usual;
        paper.circle(on(c), MARK_MM * k, "TEXT", Ink::Thin);
        paper.text(
            mark,
            on([c[0], c[1] - high * k / 2.0]),
            high,
            Stand::Middle,
            "TEXT",
        );
        paper.line(on([c[0], c[1] - MARK_MM * k]), on(to), "TEXT", Ink::Thin);
        paper.dot(on(to));
    }

    /// The rows of sizes and the heights on both sides.
    fn sizes(&self, paper: &mut Paper, zero: P2) {
        let k = paper.scale;
        let [x0, _, x1, _] = self.reach;
        let up = [0.0, 1.0];
        let row = |paper: &mut Paper, z: &[f64], x: f64, from: f64, under: bool| {
            let points: Vec<P2> = z.iter().map(|z| [zero[0] + from, zero[1] + z]).collect();
            paper.row(
                &points,
                up,
                [zero[0] + x, 0.0],
                Room {
                    open: [true; 2],
                    under,
                    ..Room::default()
                },
            );
        };
        let mut x = x0 - FIRST_MM * k;
        if self.own(0) {
            row(paper, &self.walls[0], x, x0 - 1.5 * k, false);
            x -= NEXT_MM * k;
        }
        row(paper, &self.storeys, x, x0 - 1.5 * k, false);
        Levels::new(self.levels.clone(), k).draw(
            paper,
            zero[0] + x - LEVELS_MM * k,
            zero[1],
            false,
        );
        if self.own(1) {
            row(paper, &self.walls[1], x1 + FIRST_MM * k, x1 + 1.5 * k, true);
        }
    }
}
