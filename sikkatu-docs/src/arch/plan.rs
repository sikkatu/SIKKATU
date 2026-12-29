// SPDX-License-Identifier: AGPL-3.0-or-later
//! The plan of a storey: the walls with their layers where a plane 1200 mm over the floor goes
//! through them, the doors with the way they open, the windows, the stairs, the rooms with their
//! names and areas. Who lays the walls has the sizes outside ([`super::sides`]) and between the
//! walls inside, with the places of the doors; who orders the windows has the marks and a table.

use sikkatu_model::catalog::flights;
use sikkatu_model::{
    Jamb, Level, OpeningKind, Operation, Project, RoomKind, Stair, StairHand, StairKind,
    StairStart, SwingSide,
};

use super::blocks::{landings, Niche};
use super::inside::box_along;
use super::lay::{larger, Laid};
use super::lists;
use super::marks::marks;
use super::planes::Plane;
use super::sides::Side;
use super::soft::Soft;
use super::storey::{around_boxes, Box4, Hole, Of, Storey, CUT_MM};
use super::{words, Name, Page};
use crate::paper::{cut_box_on, style, wide, Fill, Ink, Paper, Stand, Taken, P2};

/// The box of the arrow to the north, millimetres of paper.
pub(super) const NORTH_MM: P2 = [22.0, 24.0];

/// How much room the end of the line of a section takes beside the plan, millimetres of paper.
const CUT_MARK_MM: f64 = 8.0;

/// A sheet of the plan of the storey `level`, the `n`th from the ground; `cuts`: the sections with the
/// sheets they are on.
pub(super) fn page(
    p: &Project,
    level: &Level,
    n: usize,
    cuts: &[(Plane, String)],
    name: Name,
) -> Result<Page, String> {
    let s = Storey::new(p, level);
    let around = around(p, &s).ok_or("a storey has no walls")?;
    let sides = |k: f64| OUT.map(|out| Side::new(p, &s, around, out, k));
    // The upper storeys of a house may be smaller than the others.
    let through = |c: &&(Plane, String)| {
        let ends = [[around[0], around[1]], [around[2], around[3]]].map(|q| c.0.look.see(q)[1]);
        ends[0].min(ends[1]) < c.0.near && c.0.near < ends[0].max(ends[1])
    };
    let cuts: Vec<&(Plane, String)> = cuts.iter().filter(through).collect();
    let size = |k: f64| -> P2 {
        let [below, right, above, left] = deeps(&sides(k), &cuts);
        [
            (around[2] - around[0]) / k + left + right,
            (around[3] - around[1]) / k + below + above,
        ]
    };
    let tables = [
        lists::rooms(p, level),
        lists::openings(p, level),
        lists::walls(p, &s),
        lists::stair(p, level),
        lists::niche(p, level),
    ];
    let tables: Vec<lists::List> = tables.into_iter().flatten().collect();
    let mut beside: Vec<P2> = tables.iter().map(lists::List::size).collect();
    let north_deg = p.site.north_angle_deg.as_ref().map(|a| a.value.0);
    beside.extend(north_deg.map(|_| NORTH_MM));
    // On this paper, and how many of its words have something in their way.
    let drawn = |laid: Laid| -> Result<(usize, Page), String> {
        let k = laid.scale;
        let sides = sides(k);
        let [_, _, above, left] = deeps(&sides, &cuts);
        let corner = laid.corner([around[0] - left * k, around[3] + above * k]);
        let mut paper = Paper::new(k)?;
        let mut d = Drawing {
            p,
            s: &s,
            name,
            paper: &mut paper,
            taken: Taken::default(),
            words: Vec::new(),
            outer: Vec::new(),
            soft: Soft::default(),
            stairs: Vec::new(),
            of: Vec::new(),
        };
        d.structure();
        d.open_below();
        d.openings();
        d.stairs();
        for side in &sides {
            side.draw(d.paper, &mut d.taken, &mut d.soft, &s);
        }
        d.marks();
        for (plane, sheet) in &cuts {
            d.cut(plane, sheet, around, &sides);
        }
        let bad = d.rooms();
        for b in std::mem::take(&mut d.words) {
            d.soft.word(b);
        }
        std::mem::take(&mut d.soft).draw(d.paper, [0.0; 2]);
        for (t, at) in tables.iter().zip(&laid.beside) {
            t.draw(&mut paper, laid.on(corner, *at));
        }
        if let Some((deg, at)) = north_deg.zip(laid.beside.last()) {
            north(deg, &mut paper, laid.on(corner, *at));
        }
        let page = Page {
            number: format!("A-{n:02}"),
            name: format!("plan-{}", level.id.as_str()),
            title: words().title("plan", &[("n", n.to_string())]),
            paper,
            format: laid.format,
            corner,
        };
        Ok((bad, page))
    };
    // Rooms too small for their words get a larger drawing.
    let mut best: Option<(usize, Page)> = None;
    for laid in larger("plan", &size, &beside) {
        let own = drawn(laid)?;
        if best.as_ref().is_none_or(|b| own.0 < b.0) {
            best = Some(own);
        }
        if best.as_ref().is_some_and(|b| b.0 == 0) {
            break;
        }
    }
    best.map(|b| b.1)
        .ok_or_else(|| "a storey is larger than any paper".to_string())
}

/// How deep the sides of a plan are with the ends of the lines of the sections.
fn deeps(sides: &[Side; 4], cuts: &[&(Plane, String)]) -> [f64; 4] {
    let mut out = [0, 1, 2, 3].map(|i| sides[i].deep);
    for (plane, _) in cuts {
        for (deep, way) in out.iter_mut().zip(OUT) {
            let along = way[0] * plane.look.right[0] + way[1] * plane.look.right[1];
            if along.abs() > 0.5 {
                *deep += CUT_MARK_MM;
            }
        }
    }
    out
}

/// Out of the house: below, on the right, above and on the left of its plan.
const OUT: [P2; 4] = [[0.0, -1.0], [1.0, 0.0], [0.0, 1.0], [-1.0, 0.0]];

/// The box around the storey with its open rooms.
fn around(p: &Project, s: &Storey) -> Option<Box4> {
    let own = p.arch.spaces.iter().filter(|r| r.level == s.level.id);
    let rooms: Vec<Box4> = own
        .flat_map(|r| &r.contour)
        .map(|c| [c.0 .0 as f64, c.1 .0 as f64])
        .map(|[x, y]| [x, y, x, y])
        .collect();
    around_boxes(s.reach().iter().chain(&rooms))
}

pub(super) fn ring([x0, y0, x1, y1]: Box4) -> Vec<P2> {
    vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
}

/// A plan that is being drawn.
pub(super) struct Drawing<'a> {
    pub p: &'a Project,
    pub s: &'a Storey<'a>,
    pub name: Name<'a>,
    pub paper: &'a mut Paper,
    pub taken: Taken,
    /// The boxes of the words and the numbers in the rooms, and those of the marks beside the
    /// outside walls.
    pub words: Vec<Box4>,
    pub outer: Vec<Box4>,
    /// The stairs: the number of their room may stand on them.
    soft: Soft,
    /// Their places among what is taken.
    pub stairs: Vec<usize>,
    /// What is drawn now shows these.
    of: Vec<String>,
}

/// Whether a point is inside a ring.
pub(super) fn holds(ring: &[P2], at: P2) -> bool {
    let mut inside = false;
    for (i, a) in ring.iter().enumerate() {
        let b = ring[(i + 1) % ring.len()];
        if (a[1] > at[1]) != (b[1] > at[1]) {
            let x = a[0] + (b[0] - a[0]) * (at[1] - a[1]) / (b[1] - a[1]);
            inside ^= at[0] < x;
        }
    }
    inside
}

/// The places a mark may have beside its door or window, the better ones first, and how long and high
/// it is; `sides`: whether it stands outside of the wall.
pub(super) fn beside(h: &Hole, mark: &str, scale: f64, sides: &[bool]) -> (Vec<(P2, P2)>, P2) {
    let high = style().letters_mm.usual;
    let mm = |v: f64| v * scale;
    let way = h.line.way.map(f64::abs);
    let (long, tall) = (mm(wide(mark) * high), mm(high));
    let gap = mm(1.4);
    let up = crate::paper::over(way);
    let mid = h.line.at(h.middle(), 0.0);
    // The foot of the letters so far from the axis on a side of the wall.
    let foot = |outside: bool, more: f64| -> P2 {
        let (q, out) = match outside {
            true => (h.face + gap + more, h.line.out),
            false => (-h.core[0] + gap + more, h.line.out.map(|v| -v)),
        };
        let on = [0, 1].map(|c| mid[c] + out[c] * q);
        let same = up[0] * out[0] + up[1] * out[1] > 0.0;
        let down = if same { 0.0 } else { tall };
        [0, 1].map(|c| on[c] + out[c] * down - way[c] * long / 2.0)
    };
    let slides = |at: P2, by: f64| [0, 1].map(|c| at[c] + way[c] * by);
    let mut places = Vec::new();
    // Between the jambs, first in the middle; then beside the opening.
    let spare = ((h.wide() - long) / 2.0 - mm(0.6)).max(0.0);
    let beyond = [0.6, 1.0].map(|v| h.wide() / 2.0 + long / 2.0 + mm(v));
    for more in [0.0, 1.0, 2.4, 3.8, 5.2].map(mm) {
        for by in [0.0, 0.5, -0.5, 1.0, -1.0].map(|v| v * spare) {
            places.extend(sides.iter().map(|s| (slides(foot(*s, more), by), way)));
        }
    }
    for more in [0.0, mm(1.0)] {
        for by in beyond.into_iter().flat_map(|v| [v, -v]) {
            places.extend(sides.iter().map(|s| (slides(foot(*s, more), by), way)));
        }
    }
    (places, [long, tall])
}

impl Drawing<'_> {
    pub(super) fn shows(&mut self, ids: &[&str]) {
        self.of = ids.iter().map(|id| (self.name)(id)).collect();
        self.paper.shows(self.of.clone());
    }

    pub(super) fn take(&mut self, b: Box4) {
        self.taken.take([b[0], b[1]], [b[2], b[3]]);
    }

    /// The walls and the columns.
    fn structure(&mut self) {
        let s = self.s;
        // The parts of one kind that touch are one outline, whatever walls they are of.
        let mut kinds: Vec<Of> = Vec::new();
        for q in &s.parts {
            if !kinds.contains(&q.of) {
                kinds.push(q.of);
            }
        }
        for q in &s.parts {
            let id = q.wall.id.as_str();
            self.shows(&[id]);
            let rings: Vec<Vec<P2>> = q.boxes.iter().map(|b| ring(*b)).collect();
            match q.of {
                Of::Core(fill) | Of::Layer(Some(fill)) => self.paper.fill_all(&rings, fill),
                _ => {}
            }
            for b in &q.boxes {
                self.take(*b);
            }
        }
        for kind in kinds {
            let own = s.parts.iter().filter(|q| q.of == kind);
            let boxes: Vec<(&str, Box4)> = own
                .flat_map(|q| q.boxes.iter().map(|b| (q.wall.id.as_str(), *b)))
                .collect();
            let all: Vec<Box4> = boxes.iter().map(|b| b.1).collect();
            let (layer, ink) = match kind {
                Of::Core(_) => ("WALL", Ink::Cut),
                Of::Layer(_) => ("WALL-LAYER", Ink::Thin),
                Of::Below => ("WALL", Ink::Thin),
            };
            for outline in sikkatu_model::solid::around(&all) {
                // The walls it is the outline of.
                let on = |b: &Box4| {
                    ring(*b).iter().any(|c| {
                        outline
                            .iter()
                            .any(|q| (q[0] - c[0]).abs() < 1.0 && (q[1] - c[1]).abs() < 1.0)
                    })
                };
                let mut ids: Vec<&str> = boxes
                    .iter()
                    .filter(|(_, b)| on(b))
                    .map(|(id, _)| *id)
                    .collect();
                ids.dedup();
                self.shows(&ids);
                self.paper.path(&outline, true, layer, ink);
            }
        }
        for (c, b) in &s.columns {
            self.shows(&[c.id.as_str()]);
            self.paper.fill(&ring(*b), Fill::Solid);
            self.paper.path(&ring(*b), true, "COL", Ink::Seen);
            self.take(*b);
        }
        // Where a room ends without a wall.
        let own = self.p.arch.spaces.iter().filter(|r| r.level == s.level.id);
        for r in own {
            self.shows(&[r.id.as_str()]);
            for i in &r.open_sides {
                let n = r.contour.len();
                let (a, b) = (
                    &r.contour[*i as usize % n],
                    &r.contour[(*i as usize + 1) % n],
                );
                let [a, b] = [a, b].map(|q| [q.0 .0 as f64, q.1 .0 as f64]);
                if r.kind != RoomKind::Stair {
                    self.paper.line(a, b, "FLOOR", Ink::Thin);
                    self.taken.line(a, b);
                }
            }
        }
        self.shows(&[]);
    }

    /// Where a room below is two storeys high and there is no floor: crossed out, with its word.
    fn open_below(&mut self) {
        // From the axes of the walls to where one sees the opening.
        const EDGE_MM: i64 = 130;
        let parts = crate::sheet::open_above(&self.p.arch, &self.p.levels, self.s.level);
        for (n, [x0, y0, x1, y1]) in parts.into_iter().enumerate() {
            let lo = [x0 + EDGE_MM, y0 + EDGE_MM].map(|v| v as f64);
            let hi = [x1 - EDGE_MM, y1 - EDGE_MM].map(|v| v as f64);
            for [a, b] in [[lo, hi], [[lo[0], hi[1]], [hi[0], lo[1]]]] {
                self.step(a, b, "FLOOR", Ink::Thin);
            }
            if n > 0 {
                continue;
            }
            let word = crate::sheet::words()
                .get("open_above")
                .cloned()
                .unwrap_or_default();
            let high = style().letters_mm.usual;
            let room = (hi[0] - lo[0]) / self.paper.scale - 2.0;
            let rows = crate::paper::lines(&word, room / high);
            let mid = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
            for (i, row) in rows.iter().enumerate() {
                let up = (rows.len() as f64 / 2.0 - i as f64 - 1.0) * 1.5 * high + 0.25 * high;
                let foot = [mid[0], mid[1] + self.paper.mm(up)];
                self.paper.text(row, foot, high, Stand::Middle, "ROOM");
                let half = self.paper.mm(wide(row) * high / 2.0);
                let own = [
                    foot[0] - half,
                    foot[1],
                    foot[0] + half,
                    foot[1] + self.paper.mm(high),
                ];
                self.take(own);
                self.soft.word(own);
            }
        }
    }

    /// The doors and windows as the standards of all countries show them.
    fn openings(&mut self) {
        for h in &self.s.holes {
            self.shows(&[h.own.id.as_str()]);
            let op = h.ty.map(|t| t.operation_or_default());
            match h.own.kind {
                OpeningKind::Window => self.window(h),
                OpeningKind::Door if op.unwrap_or(Operation::Hinged) == Operation::Hinged => {
                    self.hinged(h);
                }
                OpeningKind::Door => self.sliding(h),
            }
        }
        self.shows(&[]);
    }

    fn line(&mut self, a: P2, b: P2, layer: &str, ink: Ink) {
        self.paper.line(a, b, layer, ink);
        self.taken.line(a, b);
    }

    /// The two edges of the sill and the frame between them.
    fn window(&mut self, h: &Hole) {
        let [u, v] = h.at;
        let at = |u: f64, q: f64| h.line.at(u, q);
        for q in [h.core[0], h.face] {
            self.line(at(u, q), at(v, q), "WINDOW", Ink::Thin);
        }
        let deep = h.ty.map_or(75.0, |t| t.depth_or_default().0 as f64);
        let mid = (h.core[0] + h.core[1]) / 2.0;
        let frame = h.line.strip([u, v], [mid - deep / 2.0, mid + deep / 2.0]);
        self.paper.path(&ring(frame), true, "WINDOW", Ink::Seen);
        self.line(at(u, mid), at(v, mid), "WINDOW", Ink::Thin);
        self.take(h.line.strip([u, v], [h.core[0], h.face]));
    }

    fn hinged(&mut self, h: &Hole) {
        let [u, v] = h.at;
        let swing = h.own.swing_or_default();
        // The rooms are on the left of a wall, the outside is on its right.
        let left = swing.side == SwingSide::Left;
        let face = if left { h.core[0] } else { h.face };
        let (hinge, free) = match swing.hinge {
            Jamb::A => (u, v),
            Jamb::B => (v, u),
        };
        let long = h.wide();
        let from = h.line.at(hinge, face);
        let open = h.line.at(hinge, face + if left { -long } else { long });
        let shut = h.line.at(free, face);
        self.step(from, open, "DOOR", Ink::Seen);
        // Counterclockwise from the one to the other.
        let angle = |q: P2| libm::atan2(q[1] - from[1], q[0] - from[0]);
        let turn = |a: P2, b: P2| {
            (a[0] - from[0]) * (b[1] - from[1]) - (a[1] - from[1]) * (b[0] - from[0])
        };
        let (a, b) = if turn(shut, open) > 0.0 {
            (shut, open)
        } else {
            (open, shut)
        };
        self.paper
            .arc(from, long, angle(a), angle(b), "DOOR", Ink::Thin);
        let on = |t: f64| {
            let (sin, cos) = libm::sincos(t * core::f64::consts::FRAC_PI_2);
            [0, 1].map(|c| from[c] + (shut[c] - from[c]) * cos + (open[c] - from[c]) * sin)
        };
        for i in 0..6 {
            let [a, b] = [i, i + 1].map(|i| on(f64::from(i) / 6.0));
            self.taken.soft(a, b);
        }
        // The threshold of a door that leads out.
        if h.wall.external {
            for q in [h.core[0], h.face] {
                self.line(h.line.at(u, q), h.line.at(v, q), "DOOR", Ink::Thin);
            }
        }
        self.take(h.line.strip([u, v], [h.core[0], h.face]));
    }

    /// Two leaves one behind the other, each half as wide as the opening and a little more.
    fn sliding(&mut self, h: &Hole) {
        let [u, v] = h.at;
        let mid = (h.core[0] + h.core[1]) / 2.0;
        let deep = h.ty.map_or(100.0, |t| t.depth_or_default().0 as f64) / 2.0;
        let over = h.wide() / 2.0 + 40.0;
        for (at, q) in [([u, u + over], mid - deep), ([v - over, v], mid)] {
            let leaf = h.line.strip(at, [q, q + deep]);
            self.paper.path(&ring(leaf), true, "DOOR", Ink::Seen);
        }
        for q in [h.core[0], h.face] {
            self.line(h.line.at(u, q), h.line.at(v, q), "DOOR", Ink::Thin);
        }
        self.take(h.line.strip([u, v], [h.core[0], h.face]));
    }

    /// The marks of the doors and windows in the outside walls, beside them outside.
    fn marks(&mut self) {
        let marks = marks(self.p);
        let k = self.paper.scale;
        for h in self.s.holes.iter().filter(|h| h.wall.external) {
            let Some(mark) = marks.get(h.own.opening_type.as_str()) else {
                continue;
            };
            let (mut places, size) = beside(h, mark, k, &[true]);
            // In an inner corner of the house another one may have all of them: then it stands inside.
            if !self.taken.is_free(&places, size[0], size[1]) {
                places = beside(h, mark, k, &[false]).0;
            }
            // The nearest one with nothing in it but an axis, which makes way for it.
            if let Some(own) = self.taken.open(&places, size, 0.4 * k).first() {
                places = vec![*own];
            }
            self.paper.shows(vec![(self.name)(h.own.id.as_str())]);
            if let Some((at, way)) = self.taken.airy(&places, size, 0.4 * k) {
                let high = style().letters_mm.usual;
                self.paper.text_along(mark, at, high, way, Stand::Left);
                self.soft.word_along((at, way), size[0], size[1]);
                self.outer.push(box_along(at, way, size));
            }
        }
        self.shows(&[]);
    }

    /// The two ends of the line a section goes along, as near to the house as the sizes leave room.
    fn cut(&mut self, c: &Plane, sheet: &str, around: Box4, sides: &[Side; 4]) {
        let k = self.paper.scale;
        let name = c.name.split('\u{2013}').next().unwrap_or_default();
        let ends = [[around[0], around[1]], [around[2], around[3]]].map(|q| c.look.see(q)[0]);
        let looks = c.look.out.map(|v| -v);
        for (u, way) in [(ends[0].min(ends[1]), -1.0), (ends[0].max(ends[1]), 1.0)] {
            let [x, y, _] = c.look.at(u, 0.0, c.near);
            let out = c.look.right.map(|v| v * way);
            let side = OUT.iter().position(|o| *o == out).unwrap_or(0);
            let far = sides[side].deep + 1.0;
            let end = |off: f64| ([x + out[0] * off * k, y + out[1] * off * k], out, looks);
            // Beyond all the sizes it is free.
            let mut places: Vec<f64> = vec![far];
            places.extend((0..).map(|i| 1.0 + f64::from(i)).take_while(|v| *v < far));
            let bad = |off: &&f64| {
                let [x0, y0, x1, y1] = cut_box_on(k, end(**off), name, sheet);
                let air = 0.6 * k;
                (
                    self.taken.under(&[x0 - air, y0 - air, x1 + air, y1 + air]),
                    **off as i64,
                )
            };
            let off = places.iter().min_by_key(bad).copied().unwrap_or(far);
            let [x0, y0, x1, y1] = self.paper.cut_mark_on(end(off), name, sheet);
            self.taken.take([x0, y0], [x1, y1]);
        }
    }

    /// The stairs that begin on this storey up to the plane, and those that end on it whole.
    fn stairs(&mut self) {
        let level = &self.s.level.id;
        let all = &self.p.arch.stairs;
        for t in all.iter().filter(|t| &t.from == level || &t.to == level) {
            self.shows(&[t.id.as_str()]);
            self.stair(t, &t.from == level);
        }
        for t in all.iter().filter(|t| &t.from == level) {
            self.shows(&[t.id.as_str()]);
            let own = landings(self.p, t).into_iter().filter_map(|l| l.niche);
            own.for_each(|n| self.niche(&n));
        }
        self.shows(&[]);
    }

    /// A niche in a wall for the edge of a landing, over the plane, and its word on the other side of
    /// the wall.
    fn niche(&mut self, n: &Niche) {
        let ring = ring(n.at);
        for (i, a) in ring.iter().enumerate() {
            self.paper.line(*a, ring[(i + 1) % 4], "HIDDEN", Ink::Thin);
        }
        let k = self.paper.scale;
        let high = style().letters_mm.usual;
        let text = words().told("niche_mark", &[]);
        let (long, tall) = (wide(&text) * high * k, high * k);
        let way = [n.out[1].abs(), n.out[0].abs()];
        let up = crate::paper::over(way);
        let same = up[0] * n.out[0] + up[1] * n.out[1] > 0.0;
        // The wall goes on behind the niche: as far as anything of it is there.
        let mid = [(n.at[0] + n.at[2]) / 2.0, (n.at[1] + n.at[3]) / 2.0];
        let past = |b: &Box4| {
            let far = [[b[0], b[1]], [b[2], b[3]]].map(|q| q[0] * n.out[0] + q[1] * n.out[1]);
            let there = b[0] - 1.0 < mid[0] && mid[0] < b[2] + 1.0;
            let there = there && b[1] - 1.0 < mid[1] && mid[1] < b[3] + 1.0;
            there.then_some(far[0].max(far[1]))
        };
        let walls = self.s.parts.iter().flat_map(|q| &q.boxes).filter_map(past);
        let own = mid[0] * n.out[0] + mid[1] * n.out[1];
        let Some(face) = walls.reduce(f64::max) else {
            return;
        };
        let room = (n.at[2] - n.at[0]).max(n.at[3] - n.at[1]);
        let mut places = Vec::new();
        for off in [1.4, 2.4, 3.8, 5.2] {
            let off = face - own + off * k + if same { 0.0 } else { tall };
            for by in [0.0, 0.25, -0.25, 0.45, -0.45, 0.7, -0.7] {
                let at =
                    [0, 1].map(|c| mid[c] + n.out[c] * off + way[c] * (by * room - long / 2.0));
                places.push((at, way));
            }
        }
        if let Some((at, way)) = self.taken.airy(&places, [long, tall], 0.4 * k) {
            self.paper.text_along(&text, at, high, way, Stand::Left);
            self.soft.word_along((at, way), long, tall);
            self.outer.push(box_along(at, way, [long, tall]));
        }
    }

    fn step(&mut self, a: P2, b: P2, layer: &'static str, ink: Ink) {
        self.soft
            .line([a, b], (layer, ink), &self.of, &mut self.taken);
    }

    fn stair(&mut self, t: &Stair, up: bool) {
        let z = |id: &sikkatu_model::LvlId| {
            let l = self.p.levels.iter().find(|l| &l.id == id);
            l.map_or(0.0, |l| l.elevation_mm.0 as f64)
        };
        let high = z(&t.to) - z(&t.from);
        let riser = high / f64::from(t.risers.max(1));
        let (x0, y0) = (t.rect.min.0 .0 as f64, t.rect.min.1 .0 as f64);
        let (x1, y1) = (t.rect.max.0 .0 as f64, t.rect.max.1 .0 as f64);
        let (run, corner, long, side): (P2, P2, f64, f64) = match t.start_or_default() {
            StairStart::XMin => ([1.0, 0.0], [x0, y0], x1 - x0, y1 - y0),
            StairStart::XMax => ([-1.0, 0.0], [x1, y1], x1 - x0, y1 - y0),
            StairStart::YMin => ([0.0, 1.0], [x1, y0], y1 - y0, x1 - x0),
            StairStart::YMax => ([0.0, -1.0], [x0, y1], y1 - y0, x1 - x0),
        };
        let left = [-run[1], run[0]];
        let at = |a: f64, b: f64| [0, 1].map(|c| corner[c] + run[c] * a + left[c] * b);
        let (tread, width) = (t.tread_mm.0 as f64, t.width_mm.0 as f64);
        let right = t.hand_or_default() == StairHand::Right;
        let flights = flights(t.kind, t.risers, high as i64);
        // Each flight: where it begins, which way it goes, its side, its risers.
        let mut all: Vec<(f64, f64, f64, u32)> = Vec::new();
        let mut path: Vec<P2> = Vec::new();
        let near = if right { 0.0 } else { side - width };
        match t.kind {
            StairKind::Straight => {
                let mut a = 0.0;
                for n in &flights {
                    all.push((a, 1.0, near, *n));
                    a += f64::from(n.saturating_sub(1)) * tread + width;
                }
                path.push(at(0.0, near + width / 2.0));
                path.push(at(a - width, near + width / 2.0));
            }
            StairKind::UShape => {
                let far = if right { side - width } else { 0.0 };
                let first = flights.first().copied().unwrap_or(0);
                let second = flights.get(1).copied().unwrap_or(0);
                let top = f64::from(first.saturating_sub(1)) * tread;
                all.push((0.0, 1.0, near, first));
                all.push((top, -1.0, far, second));
                let turn = (top + long) / 2.0;
                let end = top - f64::from(second.saturating_sub(1)) * tread;
                path.push(at(0.0, near + width / 2.0));
                path.push(at(turn, near + width / 2.0));
                path.push(at(turn, far + width / 2.0));
                path.push(at(end, far + width / 2.0));
            }
        }
        // The risers of each flight; from the plane up they are seen on the storey above only.
        let mut count = 0;
        let mut broken = None;
        for (from, way, b, n) in &all {
            for i in 0..*n {
                count += 1;
                let a = from + way * f64::from(i) * tread;
                let cut = up && f64::from(count) * riser > CUT_MM;
                let (layer, ink) = if cut {
                    ("HIDDEN", Ink::Thin)
                } else {
                    ("STAIR", Ink::Thin)
                };
                if cut && broken.is_none() {
                    broken = Some((a - way * tread / 2.0, *b, *way));
                }
                self.step(at(a, *b), at(a, b + width), layer, ink);
            }
            let last = from + way * f64::from(n.saturating_sub(1)) * tread;
            let cut = up && f64::from(count) * riser > CUT_MM;
            for b in [*b, b + width] {
                match broken.filter(|_| cut) {
                    Some((a, side, _)) if (side - b).abs() <= width => {
                        self.step(at(*from, b), at(a, b), "STAIR", Ink::Thin);
                        self.step(at(a, b), at(last, b), "HIDDEN", Ink::Thin);
                    }
                    Some(_) => self.step(at(*from, b), at(last, b), "HIDDEN", Ink::Thin),
                    None => self.step(at(*from, b), at(last, b), "STAIR", Ink::Thin),
                }
            }
        }
        if let Some((a, b, _)) = broken {
            // Two slanted lines across the flight.
            let over = self.paper.mm(1.2);
            for off in [0.0, self.paper.mm(1.3)] {
                let from = at(a + off - tread / 2.0, b - over);
                let to = at(a + off + tread / 2.0, b + width + over);
                self.step(from, to, "STAIR", Ink::Seen);
            }
        }
        // Up the stairs: from a small circle to an arrow.
        let up_to = match broken {
            Some((a, b, _)) => vec![path[0], at(a - tread / 2.0, b + width / 2.0)],
            None => path,
        };
        let r = self.paper.mm(0.8);
        self.paper.circle(up_to[0], r, "STAIR", Ink::Thin);
        for w in up_to.windows(2) {
            self.step(w[0], w[1], "STAIR", Ink::Thin);
        }
        if let [.., a, b] = up_to[..] {
            let long = crate::paper::far(a, b).max(1e-6);
            let way = [(b[0] - a[0]) / long, (b[1] - a[1]) / long];
            for s in [0.35, -0.35] {
                let back = [0, 1].map(|c| b[c] - way[c] * self.paper.mm(2.6));
                let wing = [
                    back[0] - way[1] * s * self.paper.mm(2.6),
                    back[1] + way[0] * s * self.paper.mm(2.6),
                ];
                self.step(wing, b, "STAIR", Ink::Seen);
            }
        }
        self.stairs.push(self.taken.hold([x0, y0], [x1, y1]));
    }
}

/// The arrow to the north, `deg` from the Y axis, its box with the upper left corner `at`.
pub(super) fn north(deg: f64, paper: &mut Paper, at: P2) {
    let k = paper.scale;
    let (east, north) = sikkatu_geom::from_north(deg);
    let c = [
        at[0] + NORTH_MM[0] / 2.0 * k,
        at[1] - (NORTH_MM[1] / 2.0 + 1.0) * k,
    ];
    let (r, up) = (7.0 * k, [east, north]);
    let on = |a: f64, b: f64| [c[0] + up[0] * a + up[1] * b, c[1] + up[1] * a - up[0] * b];
    paper.circle(c, r, "TEXT", Ink::Thin);
    let (tip, foot) = (on(r, 0.0), on(-r, 0.0));
    paper.line(foot, tip, "TEXT", Ink::Thin);
    let wing = [tip, on(-0.55 * r, 0.42 * r), on(-0.25 * r, 0.0)];
    paper.fill(&wing, Fill::Solid);
    paper.path(&wing, true, "TEXT", Ink::Thin);
    let other = [tip, on(-0.55 * r, -0.42 * r), on(-0.25 * r, 0.0)];
    paper.path(&other, true, "TEXT", Ink::Thin);
    let letter = words().told("north", &[]);
    let high = style().letters_mm.head;
    let mid = on(r + 2.6 * k, 0.0);
    paper.text(
        &letter,
        [mid[0], mid[1] - high / 2.0 * k],
        high,
        Stand::Middle,
        "TEXT",
    );
}
