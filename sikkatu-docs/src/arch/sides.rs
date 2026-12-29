// SPDX-License-Identifier: AGPL-3.0-or-later
//! The rows of sizes beside the four sides of a plan. The nearest row is for who lays the walls and
//! leaves the openings: the corners of the house, the jambs of its doors and windows, and the axes a
//! wall or a column stands on, for everything is measured from these. The next one has the distances
//! between the axes, the last one the whole length. The two outer rows and the circles of the axes
//! stand on the left and below (GOST R 21.101-2026, 5.3.4).

use sikkatu_model::facade::{corner, type_of};
use sikkatu_model::{GridAxis, GridDir, Project};

use super::marks::marks;
use super::soft::Soft;
use super::storey::{Along, Box4, Hole, Storey};
use crate::paper::{over, style, wide, Ink, Paper, Taken, P2};
use crate::row::{deep, Room};

/// From the house to the first row, from row to row, and from the last one to the end of the line of
/// an axis, millimetres of paper.
const FIRST_MM: f64 = 10.0;
/// So much farther on the right: the last number of the row there and that of the one below stand in
/// one corner.
const RIGHT_MM: f64 = 1.5;
const NEXT_MM: f64 = 7.0;
const CIRCLE_MM: f64 = 2.0;
/// The circle of an axis: from the end of its line to its middle, and its radius.
const TO_MIDDLE_MM: f64 = crate::paper::BUBBLE_END;
const RADIUS_MM: f64 = 4.0;
/// An axis inside the first row stands so far from other points of it at the least: a number of
/// three digits has room there.
const APART_MM: f64 = 7.2;
/// An axis goes on so far beyond the walls and columns that stand on it.
const BEYOND_MM: f64 = 3.0;
/// The mark of a door or a window beside its wall goes so far out.
const MARK_MM: f64 = 3.2;
/// The lines from the outer rows begin so far from them: the axes go on to the house.
const FROM_MM: f64 = 3.0;
/// From the numbers of a row to the line of the next one, with those of that row between them.
const NUMBER_MM: f64 = 3.8;

/// Walls in one plane as one sees them from a side of the house.
struct Face<'a> {
    holes: Vec<&'a Hole<'a>>,
    /// From where to where along that side, corners and all.
    at: [f64; 2],
    /// How far out it stands.
    deep: f64,
}

/// A row of sizes: the places along the side and how far from the house it stands, millimetres of
/// paper.
struct Row {
    at: Vec<f64>,
    off: f64,
}

/// What stands beside one side of the plan.
pub(super) struct Side {
    /// Along X or along Y, and out of the house.
    way: P2,
    out: P2,
    /// How far out the house goes there.
    edge: f64,
    rows: Vec<Row>,
    axes: Vec<(f64, String)>,
    /// The jambs of the openings that are narrower than their marks: the lines from these begin
    /// beyond the mark.
    tight: Vec<f64>,
    /// How far from the house the middles of their circles stand.
    circles: f64,
    /// How far from the house all of that goes, millimetres of paper.
    pub deep: f64,
}

fn dot(a: P2, b: P2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

/// The walls of the house one sees from the side `out`, the parts of each that no other one hides.
fn faces<'a>(p: &Project, s: &'a Storey, way: P2, out: P2) -> Vec<Face<'a>> {
    let mut all: Vec<Face> = Vec::new();
    for w in p
        .arch
        .walls
        .iter()
        .filter(|w| w.external && w.level == s.level.id)
    {
        let Some((line, ty)) = Along::of(w).zip(type_of(p, w)) else {
            continue;
        };
        if dot(line.out, out) < 0.5 {
            continue;
        }
        let face = ty.faces()[1] + ty.outside_mm() as f64;
        // A corner that sticks out goes on to the face of the other wall, one that goes in ends there.
        let end = |last: bool| match corner(&p.arch.walls, w, last) {
            Some(true) => face,
            Some(false) => -face,
            None => 0.0,
        };
        let ends = [
            line.at(-end(false), face),
            line.at(line.long + end(true), face),
        ];
        let [a, b] = ends.map(|q| dot(q, way));
        all.push(Face {
            holes: s.holes.iter().filter(|h| h.wall.id == w.id).collect(),
            at: [a.min(b), a.max(b)],
            deep: dot(ends[0], out),
        });
    }
    all.sort_by(|a, b| b.deep.total_cmp(&a.deep).then(a.at[0].total_cmp(&b.at[0])));
    // One wall may be several of the model.
    let mut out: Vec<Face> = Vec::new();
    for f in all {
        match out.last_mut() {
            Some(o) if (o.deep - f.deep).abs() < 1.0 && f.at[0] <= o.at[1] + 1.0 => {
                o.at[1] = o.at[1].max(f.at[1]);
                o.holes.extend(f.holes);
            }
            _ => out.push(f),
        }
    }
    out
}

/// The places of the nearest row: those of all walls one sees from that side at once, and for every
/// wall behind another one a row of its own.
fn first(p: &Project, s: &Storey, way: P2, out: P2, k: f64) -> Vec<f64> {
    let faces = faces(p, s, way, out);
    let mut at: Vec<f64> = Vec::new();
    let mut jambs: Vec<[f64; 2]> = Vec::new();
    for (i, f) in faces.iter().enumerate() {
        let hidden = |v: f64| {
            let mut before = faces[..i].iter().filter(|o| o.deep > f.deep + 1.0);
            before.any(|o| o.at[0] < v && v < o.at[1])
        };
        at.extend(f.at.into_iter().filter(|v| !hidden(*v)));
        for h in &f.holes {
            let ends = h.at.map(|u| dot(h.line.at(u, 0.0), way));
            let own = [ends[0].min(ends[1]), ends[0].max(ends[1])];
            if !hidden((own[0] + own[1]) / 2.0) {
                jambs.push(own);
            }
        }
    }
    at.extend(jambs.iter().flatten());
    if jambs.is_empty() && at.len() < 3 {
        return Vec::new();
    }
    // The axes a column or a wall stands on behind these walls.
    let mut axes = Vec::new();
    for (pos, _) in axes_of(p, way) {
        let on = |b: &Box4| {
            let k = usize::from(way[1].abs() > 0.5);
            b[k] - 1.0 < pos && pos < b[k + 2] + 1.0
        };
        let near = |b: &Box4| {
            let far = |c: P2| dot(c, out);
            let ends = [far([b[0], b[1]]), far([b[2], b[3]])];
            let top = ends[0].max(ends[1]);
            faces.iter().any(|f| {
                let here = f.at[0] < pos && pos < f.at[1];
                here && (f.deep - 700.0..=f.deep + 60.0).contains(&top)
            })
        };
        let across = |line: Option<Along>| line.is_some_and(|l| dot(l.way, way).abs() < 0.5);
        let walls = s.parts.iter().filter(|q| across(Along::of(q.wall)));
        let mut all = walls
            .flat_map(|q| &q.boxes)
            .chain(s.columns.iter().map(|c| &c.1));
        let open = jambs.iter().any(|j| j[0] < pos && pos < j[1]);
        if !open && all.any(|b| on(b) && near(b)) {
            axes.push(pos);
        }
    }
    let ends = [axes.first().copied(), axes.last().copied()];
    for pos in axes {
        let clear = at.iter().all(|v| (v - pos).abs() >= APART_MM * k);
        if clear || ends.contains(&Some(pos)) {
            at.push(pos);
        }
    }
    in_order(at)
}

fn in_order(mut at: Vec<f64>) -> Vec<f64> {
    at.sort_by(f64::total_cmp);
    at.dedup_by(|a, b| (*a - *b).abs() < 1.0);
    at
}

/// The axes that go across `way`, by their places along it.
fn axes_of(p: &Project, way: P2) -> Vec<(f64, String)> {
    let dir = if way[0] > 0.5 { GridDir::X } else { GridDir::Y };
    let mut all: Vec<&GridAxis> = p.grid.iter().filter(|g| g.dir == dir).collect();
    all.sort_by_key(|g| g.pos_mm.0);
    all.into_iter()
        .map(|g| (g.pos_mm.0 as f64, g.label.clone()))
        .collect()
}

/// The numbers of a row that have no room in it stand on its outer side, where no line comes to it
/// from the house: under the line where the others are on its inner side.
fn under(way: P2, out: P2) -> bool {
    dot(over(way), out) < 0.0
}

/// The axes go through all the rows to their circles.
fn lines(axes: &[(f64, String)], main: bool) -> Vec<[f64; 2]> {
    axes.iter().filter(|_| main).map(|a| [a.0; 2]).collect()
}

impl Side {
    /// What stands on the side `out` of the storey, whose plan takes the box `around`, at the scale
    /// `k`.
    pub fn new(p: &Project, s: &Storey, around: Box4, out: P2, k: f64) -> Side {
        let way = [out[1].abs(), out[0].abs()];
        let ends = [[around[0], around[1]], [around[2], around[3]]].map(|c| dot(c, out));
        let edge = ends[0].max(ends[1]);
        let axes = axes_of(p, way);
        let main = out[0] < -0.5 || out[1] < -0.5;
        let near = first(p, s, way, out, k);
        let mut lists = vec![near];
        if main {
            lists.push(axes.iter().map(|a| a.0).collect());
            // The whole length by the faces of the walls.
            let all = [out, [-out[0], -out[1]]]
                .map(|o| faces(p, s, way, o))
                .into_iter()
                .flatten();
            let ends: Vec<f64> = all.flat_map(|f| f.at).collect();
            let of = |f: fn(f64, f64) -> f64, from: f64| ends.iter().copied().fold(from, f);
            lists.push(vec![of(f64::min, f64::MAX), of(f64::max, f64::MIN)]);
        }
        lists.retain(|at| at.len() > 1);
        let lines = lines(&axes, main);
        let first = FIRST_MM + if out[0] > 0.5 { RIGHT_MM } else { 0.0 };
        let mut rows: Vec<Row> = Vec::new();
        // How far out the numbers of the row before go.
        let mut last = 0.0;
        for at in lists {
            let room = Room {
                open: [true; 2],
                under: under(way, out),
                lines: &lines,
                firm: &[],
            };
            let off = rows
                .last()
                .map_or(first, |r| r.off + NEXT_MM.max(last + NUMBER_MM));
            last = deep(&at, k, room);
            rows.push(Row { at, off });
        }
        let last = rows.last().map_or(3.0, |r| r.off + last + 0.5);
        let (axes, circles, deep) = match main && !axes.is_empty() {
            true => {
                let off = rows.last().map_or(0.0, |r| r.off);
                let circles = last.max(off + CIRCLE_MM) + TO_MIDDLE_MM;
                (axes, circles, circles + RADIUS_MM + 0.5)
            }
            false => (Vec::new(), 0.0, last + 1.0),
        };
        let marks = marks(p);
        let own = faces(p, s, way, out).into_iter().flat_map(|f| f.holes);
        let tight = own.filter(|h| {
            let mark = marks
                .get(h.own.opening_type.as_str())
                .map_or(0.0, |m| wide(m));
            h.wide() / k < mark * style().letters_mm.usual + 1.6
        });
        let jambs = tight
            .flat_map(|h| h.at.map(|u| dot(h.line.at(u, 0.0), way)))
            .collect();
        Side {
            way,
            out,
            edge,
            rows,
            axes,
            tight: jambs,
            circles,
            deep,
        }
    }

    /// The point so far along the side and so far out of the house on paper.
    fn at(&self, along: f64, off: f64, k: f64) -> P2 {
        let out = self.edge + off * k;
        [0, 1].map(|c| self.way[c] * along + self.out[c] * out)
    }

    /// Draws the rows, and the axes with their circles: each goes to the house and on along the walls
    /// and through the columns of the storey that stand on it, not across its rooms, and is broken
    /// off beside a word.
    pub fn draw(&self, p: &mut Paper, taken: &mut Taken, soft: &mut Soft, s: &Storey) {
        let k = p.scale;
        let lines = lines(&self.axes, true);
        let room = Room {
            open: [true; 2],
            under: under(self.way, self.out),
            lines: &lines,
            firm: &[],
        };
        for (n, r) in self.rows.iter().enumerate() {
            // The nearest row is measured from the house, the others from the axes.
            let from = |v: &f64| match n {
                0 if self.tight.iter().any(|j| (j - v).abs() < 1.0) => MARK_MM,
                0 => 0.0,
                _ => r.off - FROM_MM,
            };
            let from: Vec<f64> = r.at.iter().map(from).collect();
            let points =
                r.at.iter()
                    .zip(&from)
                    .map(|(v, from)| self.at(*v, *from, k));
            let points: Vec<P2> = points.collect();
            // The line goes on under the numbers that stand beyond its ends.
            let mut ends = [r.at[0], r.at[r.at.len() - 1]];
            for b in p.row(&points, self.way, self.at(0.0, r.off, k), room) {
                taken.take([b[0], b[1]], [b[2], b[3]]);
                soft.word(b);
                ends[0] = ends[0].min(dot([b[0], b[1]], self.way));
                ends[1] = ends[1].max(dot([b[2], b[3]], self.way));
            }
            let over = style().beyond_mm();
            taken.line(
                self.at(ends[0] - over * k, r.off, k),
                self.at(ends[1] + over * k, r.off, k),
            );
            for (v, from) in r.at.iter().zip(from) {
                let from = from + style().from_mm();
                taken.line(self.at(*v, from, k), self.at(*v, r.off + over, k));
            }
        }
        if self.axes.is_empty() {
            return;
        }
        let all: Vec<(P2, &str)> = self
            .axes
            .iter()
            .map(|(v, label)| (self.at(*v, self.circles, k), label.as_str()))
            .collect();
        for b in p.bubbles(&all, self.out) {
            taken.take([b[0], b[1]], [b[2], b[3]]);
        }
        for (v, _) in &self.axes {
            for [a, b] in self.along(*v, s, k) {
                let line = [a, b].map(|off| self.at(*v, off / k, k));
                soft.line(line, ("AXIS", Ink::Thin), &[], taken);
            }
        }
    }

    /// The stretches an axis at `pos` is drawn along, by how far out of the house they are: from its
    /// circle through the first wall it meets, along the walls and through the columns on it.
    fn along(&self, pos: f64, s: &Storey, k: f64) -> Vec<[f64; 2]> {
        let c = usize::from(self.way[1].abs() > 0.5);
        let off = |b: &Box4| {
            let ends = [[b[0], b[1]], [b[2], b[3]]].map(|q| dot(q, self.out) - self.edge);
            [ends[0].min(ends[1]), ends[0].max(ends[1])]
        };
        let on = |b: &&Box4| b[c] < pos + 1.0 && pos - 1.0 < b[c + 2];
        let mut all: Vec<[f64; 2]> = Vec::new();
        let mut first = f64::MIN;
        for q in &s.parts {
            let along = Along::of(q.wall).is_some_and(|l| dot(l.way, self.way).abs() < 0.5);
            for b in q.boxes.iter().filter(on) {
                match along {
                    true => all.push(off(b)),
                    // The wall across it that is met first.
                    false => first = first.max(off(b)[0]),
                }
            }
        }
        // An opening on the axis is a part of the wall too.
        for h in &s.holes {
            let b = h.line.strip(h.at, [h.core[0], h.face]);
            if on(&&b) {
                match dot(h.line.way, self.way).abs() < 0.5 {
                    true => all.push(off(&b)),
                    false => first = first.max(off(&b)[0]),
                }
            }
        }
        all.extend(s.columns.iter().filter(|c| on(&&c.1)).map(|c| off(&c.1)));
        let first = if first == f64::MIN {
            0.0
        } else {
            first.min(0.0)
        };
        all.push([first, (self.circles - TO_MIDDLE_MM) * k]);
        let beyond = BEYOND_MM * k;
        let mut all: Vec<[f64; 2]> = all
            .into_iter()
            .map(|[a, b]| [a - beyond, b + beyond])
            .collect();
        if let Some(last) = all.last_mut() {
            last[1] -= beyond;
        }
        all.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let mut out: Vec<[f64; 2]> = Vec::new();
        for [a, b] in all {
            match out.last_mut() {
                Some(o) if a <= o[1] + beyond => o[1] = o[1].max(b),
                _ => out.push([a, b]),
            }
        }
        out
    }
}
