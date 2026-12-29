// SPDX-License-Identifier: AGPL-3.0-or-later
//! The four sides of the house, each called by its outer axes from left to right. Lines that are
//! hidden are not drawn. On the left stand the heights of the ground, the floors and the roof, on the
//! right those of the lower and the upper edges of the doors and windows, whose marks are on them.

use std::collections::{BTreeMap, BTreeSet};

use sikkatu_model::lang::{list_sep, num2};
use sikkatu_model::roof::{slopes_of, upright_mm};
use sikkatu_model::terrace::parapet_of;
use sikkatu_model::{GridDir, MatId, OpeningKind, OpeningMaterial, Project, RoofKind, WallType};

use super::blocks::{ground, Body, Kind, Look};
use super::lay::{pages, Spread};
use super::levels::Levels;
use super::marks::marks;
use super::solids::{all_round, bodies, frame_lines, panes};
use super::storey::Along;
use super::{storeys, words, Name, Page};
use crate::paper::{style, wide, Fill, Ink, Paper, Stand, Taken, P2};
use crate::quantities::house::covered_walls;
use crate::rafters::table::Table;
use crate::row::Room;
use crate::view::{look, Eye, Seen};

/// Over the drawing its name, under it the row of sizes and the circles of the axes, millimetres of
/// paper.
const NAME_MM: f64 = 13.0;
const ROW_MM: f64 = 9.0;
const CIRCLE_MM: f64 = 2.0;
/// Round the circles of the axes.
const AROUND_MM: f64 = 4.5;
/// The line of the ground goes on beyond the house.
const GROUND_MM: f64 = 6.0;

/// A side of the house.
struct Side {
    look: Look,
    bodies: Vec<Body>,
    seen: Seen,
    /// The box of what is seen over the ground: to the right and up, millimetres of the house.
    reach: [f64; 4],
    /// The axes under it from left to right.
    axes: Vec<(f64, String)>,
    /// The heights of the house, and those of its openings on this side.
    house: Vec<f64>,
    openings: Vec<f64>,
}

/// The sides of the house on as few sheets as they need, the numbers of the sheets from `first`;
/// where there is room, what the sides are made of, and the whole house from over a corner.
pub(super) fn sheets(p: &Project, first: usize, name: Name) -> Result<Vec<Page>, String> {
    // From below, from the right, from above, from the left of the plan.
    let out = [[0.0, -1.0], [1.0, 0.0], [0.0, 1.0], [-1.0, 0.0]];
    let sides: Vec<Side> = out
        .iter()
        .filter_map(|o| Side::new(p, Look::new(*o)))
        .collect();
    let sizes = |k: f64| -> Vec<P2> {
        let size = |s: &Side| {
            let [left, below, right, above] = s.margins(k);
            let [x0, y0, x1, y1] = s.reach;
            [(x1 - x0) / k + left + right, (y1 - y0) / k + below + above]
        };
        sides.iter().map(size).collect()
    };
    let laid = pages(&sizes, &[], false)
        .ok_or("a side of the house is larger than any paper")?
        .0;
    let table = finishes(p);
    let mut out = Vec::new();
    for (n, mut sheet) in laid.into_iter().enumerate() {
        let k = sheet.scale;
        let table = table.as_ref().filter(|_| n == 0);
        let table = table.and_then(|t| Some((t, sheet.put([t.wide(), t.high()])?)));
        // From over the corner between two sides of the sheet, from where the first is on the left.
        let two = [sheet.on[0], (sheet.on[0] + 1) % sides.len()];
        let whole = Whole::new(p, two.map(|i| &sides[i].look)).placed(&mut sheet);
        sheet.centre();
        let mut paper = Paper::new(k)?;
        let mut names = Vec::new();
        for (at, i) in sheet.on.iter().enumerate() {
            let s = &sides[*i];
            let ([low, _], [left, below, ..]) = (sheet.corner(at), s.margins(k));
            let zero = [
                low[0] + left * k - s.reach[0],
                low[1] + below * k - s.reach[1],
            ];
            s.draw(p, &mut paper, zero, name);
            names.push(s.name());
        }
        if let Some((t, at)) = table {
            t.draw(&mut paper, sheet.corner(at)[1]);
        }
        if let Some((whole, part, at)) = whole {
            whole.draw(&mut paper, sheet.corner(at)[0], part, name);
        }
        let title = match &names[..] {
            [one] => words().title("side", &[("axes", one.clone())]),
            all => words().title("sides", &[("names", all.join(list_sep()))]),
        };
        out.push(Page {
            number: format!("A-{}", first + n),
            name: format!("sides-{}", n + 1),
            title,
            paper,
            format: sheet.format,
            corner: [0.0; 2],
        });
    }
    Ok(out)
}

/// What the sides are made of and how much of it there is: the walls without their openings, the
/// roof along its slopes, the windows and the doors in the outside walls. The colours are for who
/// chooses them.
fn finishes(p: &Project) -> Option<Table> {
    let w = words();
    let heads = [
        (w.column("part"), 44.0, false),
        (w.column("material"), 56.0, false),
        (w.column("area"), 22.0, true),
        (w.column("colour"), 34.0, false),
    ];
    let mut t = Table::new(w.head("finishes"), &heads);
    let mut put = |part: String, material: String, m2: f64| {
        if m2 > 0.005 {
            t.rows.push(vec![part, material, num2(m2), String::new()]);
        }
    };
    let grade = |id: &MatId| {
        let m = p.lib.materials.iter().find(|m| &m.id == id);
        m.map_or(String::new(), |m| m.grade.clone())
    };
    let outer = |ty: &WallType| {
        let mut own = p.arch.walls.iter().filter(|w| w.wall_type == ty.id);
        own.any(|w| w.external)
    };
    for ty in p.lib.wall_types.iter().filter(|t| outer(t)) {
        // The layer one sees, or the wall itself.
        let mut own = covered_walls(p).into_iter().filter(|c| c.ty.id == ty.id);
        if let Some(c) = own.next_back() {
            let of = c.material.map(grade).unwrap_or_default();
            put(ty.name.clone(), of, c.gross_m2 - c.open_m2);
        }
    }
    for r in &p.arch.roofs {
        let m2: f64 = slopes_of(r).iter().map(|s| s.area_mm2()).sum::<f64>() / 1e6;
        put(
            w.told("roof", &[]),
            w.told(super::roof::cover_of(r), &[]),
            m2,
        );
    }
    let mut fill: BTreeMap<(bool, &str), f64> = BTreeMap::new();
    for o in &p.arch.openings {
        let host = p.arch.walls.iter().find(|w| w.id == o.host);
        let ty = p.lib.opening_types.iter().find(|t| t.id == o.opening_type);
        if let Some(t) = ty.filter(|_| host.is_some_and(|w| w.external)) {
            let m2 = (o.width_mm.0 * (o.head_mm.0 - o.sill_mm.0)) as f64 / 1e6;
            let of = match t.material_or_default() {
                OpeningMaterial::Aluminium => "aluminium",
                OpeningMaterial::Pvc => "pvc",
                OpeningMaterial::Wood => "wood",
            };
            *fill.entry((o.kind == OpeningKind::Door, of)).or_default() += m2;
        }
    }
    for ((door, of), m2) in fill {
        let part = w.told(if door { "doors" } else { "windows" }, &[]);
        put(part, w.told(of, &[]), m2);
    }
    (!t.rows.is_empty()).then(|| t.fitted())
}

/// The whole house from over a corner.
struct Whole {
    bodies: Vec<Body>,
    seen: Seen,
    reach: [f64; 4],
}

/// How much smaller than the drawings beside it the whole house is: the largest of these that has
/// room.
const PARTS: [f64; 8] = [1.0, 0.9, 0.8, 0.7, 0.6, 0.5, 0.42, 0.35];

impl Whole {
    fn new(p: &Project, two: [&Look; 2]) -> Whole {
        let bodies = all_round(p, two);
        let solids: Vec<_> = bodies.iter().map(|b| b.solid.clone()).collect();
        let side = [0, 1].map(|c| two[0].out[c] + two[1].out[c]);
        let seen = look(&solids, &Eye::aslant([0.0; 3], side), None, f64::MAX);
        let reach = reach(&seen);
        Whole {
            bodies,
            seen,
            reach,
        }
    }

    /// As large as the sheet has room for: with that part of its size and its box there.
    fn placed(self, sheet: &mut Spread) -> Option<(Whole, f64, usize)> {
        let [x0, y0, x1, y1] = self.reach;
        let own = PARTS.into_iter().find_map(|part| {
            let size = [x1 - x0, y1 - y0].map(|v| v * part / sheet.scale);
            Some((part, sheet.put(size)?))
        });
        own.map(|(part, at)| (self, part, at))
    }

    fn draw(&self, paper: &mut Paper, low: P2, part: f64, name: Name) {
        let on = |q: P2| [0, 1].map(|c| low[c] + (q[c] - self.reach[c]) * part);
        for s in &self.seen.strokes {
            let b = &self.bodies[s.of];
            let (layer, _) = drawn_as(b.kind);
            paper.shows(vec![name(&b.id)]);
            paper.line(on(s.a), on(s.b), layer, Ink::Thin);
        }
        paper.shows(Vec::new());
    }
}

/// The layer and the width of the lines of a body.
pub(super) fn drawn_as(kind: Kind) -> (&'static str, Ink) {
    match kind {
        Kind::Wall => ("WALL", Ink::Seen),
        Kind::Frame => ("COL", Ink::Seen),
        Kind::Stair => ("STAIR", Ink::Seen),
        Kind::Window => ("WINDOW", Ink::Thin),
        Kind::Door => ("DOOR", Ink::Thin),
        Kind::Roof => ("COVER", Ink::Seen),
        Kind::Cover => ("COVER-RIB", Ink::Thin),
    }
}

/// The box of all lines one sees.
fn reach(seen: &Seen) -> [f64; 4] {
    let ends = seen.strokes.iter().flat_map(|s| [s.a, s.b]);
    ends.fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |r, q| {
        [
            r[0].min(q[0]),
            r[1].min(q[1]),
            r[2].max(q[0]),
            r[3].max(q[1]),
        ]
    })
}

impl Side {
    fn new(p: &Project, look_from: Look) -> Option<Side> {
        let bodies = bodies(p, &look_from);
        let solids: Vec<_> = bodies.iter().map(|b| b.solid.clone()).collect();
        let [rx, ry] = look_from.right;
        let eye = Eye::new([0.0; 3], [rx, ry, 0.0], [0.0, 0.0, 1.0]);
        let seen = look(&solids, &eye, None, f64::MAX);
        let reach = reach(&seen);
        if reach[0] > reach[2] {
            return None;
        }
        let mut house = vec![ground(p)];
        house.extend(storeys(p).iter().map(|l| l.elevation_mm.0 as f64));
        let there: Vec<f64> = seen.strokes.iter().flat_map(|s| [s.a[1], s.b[1]]).collect();
        house.extend(roof_levels(p, &there));
        let mut s = Side {
            axes: axes(p, &look_from),
            look: look_from,
            bodies,
            seen,
            reach,
            house: ends_of(house),
            openings: Vec::new(),
        };
        let own = s.shown(p).into_iter().flat_map(|(_, _, z)| z);
        // A door begins on its floor, whose height is told on the other side.
        let floors: Vec<f64> = storeys(p).iter().map(|l| l.elevation_mm.0 as f64).collect();
        s.openings = own
            .filter(|z| floors.iter().all(|f| (f - z).abs() > 1.0))
            .collect();
        Some(s)
    }

    /// The doors and windows one sees whole: the body of each, from where to where to the right and up.
    fn shown(&self, p: &Project) -> Vec<(usize, [f64; 2], [f64; 2])> {
        let mut out = Vec::new();
        for (i, b) in self.bodies.iter().enumerate() {
            if !matches!(b.kind, Kind::Window | Kind::Door) {
                continue;
            }
            let ring: Vec<P2> = b
                .solid
                .faces
                .iter()
                .flatten()
                .map(|q| self.flat(*q))
                .collect();
            let of = |c: usize| {
                let all = ring.iter().map(|q| q[c]);
                all.fold([f64::MAX, f64::MIN], |[a, b], v| [a.min(v), b.max(v)])
            };
            let (u, z) = (of(0), of(1));
            let on = |a: f64, b: f64| [u[0] + (u[1] - u[0]) * a, z[0] + (z[1] - z[0]) * b];
            let points = [
                on(0.5, 0.5),
                on(0.05, 0.05),
                on(0.95, 0.05),
                on(0.95, 0.95),
                on(0.05, 0.95),
            ];
            let own = |q: &P2| self.seen.front(*q).is_some_and(|(n, _)| n == i);
            if points.iter().all(own) {
                out.push((i, u, z));
            }
        }
        let _ = p;
        out
    }

    fn flat(&self, q: [f64; 3]) -> P2 {
        [self.look.see([q[0], q[1]])[0], q[2]]
    }

    /// What stands about it: on the left, below, on the right and above, millimetres of paper.
    fn margins(&self, k: f64) -> [f64; 4] {
        let deep = |z: &Vec<f64>| Levels::new(z.clone(), k).deep().max(GROUND_MM) + 1.0;
        [
            deep(&self.house),
            deep_under(&self.axes, k),
            deep(&self.openings),
            NAME_MM,
        ]
    }

    /// `1–8`: the axes it is between, from left to right.
    fn name(&self) -> String {
        match (self.axes.first(), self.axes.last()) {
            (Some(a), Some(b)) => format!("{}\u{2013}{}", a.1, b.1),
            _ => String::new(),
        }
    }

    /// Draws it so that the point of the house to the right of nothing and at the height 0 is at
    /// `zero`.
    fn draw(&self, p: &Project, paper: &mut Paper, zero: P2, name: Name) {
        let k = paper.scale;
        let on = |q: P2| [zero[0] + q[0], zero[1] + q[1]];
        let marks = marks(p);
        let shown = self.shown(p);
        for (i, u, z) in &shown {
            let b = &self.bodies[*i];
            let Some(o) = p.arch.openings.iter().find(|o| o.id.as_str() == b.id) else {
                continue;
            };
            let ty = p.lib.opening_types.iter().find(|t| t.id == o.opening_type);
            paper.shows(vec![name(&b.id)]);
            let lines = frame_lines(o, ty, *u, *z);
            let glass = b.kind == Kind::Window || ty.is_some_and(|t| t.glazed());
            if glass {
                paper.fill_all(&panes(&lines, &on), Fill::Glass);
            }
        }
        for s in &self.seen.strokes {
            let b = &self.bodies[s.of];
            let (layer, ink) = drawn_as(b.kind);
            paper.shows(vec![name(&b.id)]);
            paper.line(on(s.a), on(s.b), layer, ink);
        }
        // The mark of a door or a window over it, or under it where a line is in its way.
        let high = 2.0;
        let mut taken = Taken::default();
        for s in &self.seen.strokes {
            taken.line(s.a, s.b);
        }
        for (i, u, z) in &shown {
            let b = &self.bodies[*i];
            let own = p.arch.openings.iter().find(|o| o.id.as_str() == b.id);
            let Some(mark) = own.and_then(|o| marks.get(o.opening_type.as_str())) else {
                continue;
            };
            let (long, tall) = (wide(mark) * high * k, high * k);
            let left = (u[0] + u[1] - long) / 2.0;
            let feet = [
                z[1] + 1.2 * k,
                z[0] - 1.2 * k - tall,
                (z[0] + z[1] - tall) / 2.0,
            ];
            let places = feet.map(|y| ([left, y], [1.0, 0.0]));
            if let Some((at, _)) = taken.first(&places, long, tall) {
                paper.shows(vec![name(&b.id)]);
                paper.text(mark, on(at), high, Stand::Left, "TEXT");
            }
        }
        paper.shows(Vec::new());
        let [x0, y0, x1, y1] = self.reach;
        let ends = [on([x0 - GROUND_MM * k, y0]), on([x1 + GROUND_MM * k, y0])];
        paper.line(ends[0], ends[1], "GROUND", Ink::Frame);
        under(paper, zero, self.reach[1], &self.axes);
        Levels::new(self.house.clone(), k).draw(paper, zero[0] + x0, zero[1], false);
        Levels::new(self.openings.clone(), k).draw(paper, zero[0] + x1, zero[1], true);
        let title = words().title("side", &[("axes", self.name())]);
        let l = &style().letters_mm;
        let foot = on([(x0 + x1) / 2.0, y1 + 6.0 * k]);
        paper.text(&title, foot, l.title - 0.5, Stand::Middle, "TEXT");
    }
}

/// The room there is for the numbers between the axes under a drawing: they go through the row.
fn between(lines: &[[f64; 2]]) -> Room<'_> {
    Room {
        open: [true; 2],
        under: true,
        lines,
        firm: lines,
    }
}

/// From the row of sizes under a drawing to where the axes bend to their circles, millimetres of
/// paper: under the numbers that have no room over the line.
fn to_circles(axes: &[(f64, String)], k: f64) -> f64 {
    let mut at: Vec<f64> = axes.iter().map(|a| a.0).collect();
    at.sort_by(f64::total_cmp);
    let lines: Vec<[f64; 2]> = at.iter().map(|v| [*v; 2]).collect();
    CIRCLE_MM.max(crate::row::deep(&at, k, between(&lines)) + 0.4)
}

/// How much room the axes under a drawing take, millimetres of paper.
pub(super) fn deep_under(axes: &[(f64, String)], k: f64) -> f64 {
    ROW_MM + to_circles(axes, k) + crate::paper::BUBBLE_END + AROUND_MM
}

/// The axes under a drawing whose foot is at the height `low`, with the distances between them.
pub(super) fn under(paper: &mut Paper, zero: P2, low: f64, axes: &[(f64, String)]) {
    let k = paper.scale;
    let y = zero[1] + low;
    let way = [1.0, 0.0];
    let row = y - ROW_MM * k;
    let points: Vec<P2> = axes
        .iter()
        .map(|(u, _)| [zero[0] + u, y - 5.0 * k])
        .collect();
    if points.len() > 1 {
        let lines: Vec<[f64; 2]> = points.iter().map(|q| [q[0]; 2]).collect();
        paper.row(&points, way, [0.0, row], between(&lines));
    }
    let circles = row - (to_circles(axes, k) + crate::paper::BUBBLE_END) * k;
    let place = |(u, label)| ([zero[0] + u, circles], label);
    let all: Vec<(P2, &str)> = axes.iter().map(|(u, l)| place((*u, l.as_str()))).collect();
    paper.bubbles(&all, [0.0, -1.0]);
    for (at, _) in &all {
        paper.axis(
            [at[0], circles + crate::paper::BUBBLE_END * k],
            [at[0], y - 1.5 * k],
        );
    }
}

/// The heights of the eaves and of the ridges, or of the top of a flat roof, and of the parapets of
/// terraces: those there is a line at in what one sees.
pub(super) fn roof_levels(p: &Project, there: &[f64]) -> Vec<f64> {
    let mut out = Vec::new();
    for r in &p.arch.roofs {
        let thick = r.thickness_or_default().0 as f64;
        for s in slopes_of(r) {
            let up = upright_mm(r).unwrap_or(thick * s.long());
            let z = s.ring().iter().map(|q| q[2]);
            if r.kind != RoofKind::Flat {
                out.push(z.clone().fold(f64::MAX, f64::min));
            }
            out.push(z.fold(f64::MIN, f64::max) + up);
        }
    }
    for w in p.arch.walls.iter().filter(|w| parapet_of(p, w).is_some()) {
        let level = p.levels.iter().find(|l| l.id == w.level);
        out.extend(level.map(|l| l.elevation_mm.0 as f64 + w.top_at(0.0)));
    }
    out.retain(|z| there.iter().any(|v| (v - z).abs() < 5.0));
    out
}

/// The lowest and the highest of the heights of the roof, and all others, each once.
fn ends_of(mut z: Vec<f64>) -> Vec<f64> {
    z.sort_by(f64::total_cmp);
    z.dedup_by(|a, b| (*a - *b).abs() < 5.0);
    z
}

/// The axes one tells a side by: the first and the last one, and those where its wall steps back or
/// forward.
fn axes(p: &Project, from: &Look) -> Vec<(f64, String)> {
    let dir = if from.right[0].abs() > 0.5 {
        GridDir::X
    } else {
        GridDir::Y
    };
    let c = if dir == GridDir::X {
        from.right[0]
    } else {
        from.right[1]
    };
    let mut all: Vec<(f64, String)> = p
        .grid
        .iter()
        .filter(|g| g.dir == dir)
        .map(|g| (g.pos_mm.0 as f64 * c, g.label.clone()))
        .collect();
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    // Where the outside walls that look this way begin and end, by how near they are.
    let mut ends: BTreeSet<(i64, i64)> = BTreeSet::new();
    for w in p.arch.walls.iter().filter(|w| w.external) {
        let Some(line) = Along::of(w) else { continue };
        if line.out[0] * from.out[0] + line.out[1] * from.out[1] > 0.5 {
            for t in [0.0, line.long] {
                let [u, near] = from.see(line.at(t, 0.0));
                ends.insert((u.round() as i64, near.round() as i64));
            }
        }
    }
    let steps = |u: f64| {
        let here: BTreeSet<i64> = ends
            .iter()
            .filter(|(v, _)| (*v as f64 - u).abs() < 1.0)
            .map(|(_, near)| *near)
            .collect();
        here.len() > 1
    };
    let last = all.len().saturating_sub(1);
    let keep: Vec<bool> = all
        .iter()
        .enumerate()
        .map(|(i, (u, _))| i == 0 || i == last || steps(*u))
        .collect();
    let mut keep = keep.into_iter();
    all.retain(|_| keep.next() == Some(true));
    all
}
