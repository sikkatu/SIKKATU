// SPDX-License-Identifier: AGPL-3.0-or-later
//! What a plan says inside the rooms: how large each of them is between its walls, where its doors
//! are, its name with its number and its area, the level of the floor. All of it looks for a place
//! off the walls, off the lines and off each other: a small room keeps one for its number first, a
//! door is told on that side of its wall and from that corner where there is room for it. When all
//! have a place what is in the way of something gives its own up and looks for another one, alone or
//! with all of its room; then it is drawn.

use sikkatu_model::extent::free_floor;
use sikkatu_model::lang::num2;
use sikkatu_model::{cmp_ids, Operation, RoomKind, Space, SwingSide};

use super::marks::{marks, number};
use super::plan::{beside, holds, ring, Drawing};
use super::storey::{around_boxes, Box4, Hole};
use super::words;
use crate::paper::{lines, style, wide, Ink, Paper, Stand, Taken, P2};
use crate::rafters::metres;
use crate::row;

/// From one row of sizes in a room to the next beside it, millimetres of paper.
const ROW_MM: f64 = 4.5;
/// The face of a wall with other layers beside a door is not farther than this from it, millimetres.
const FACE_MM: f64 = 170.0;
/// A room narrower than this on paper keeps a place for its number before anything else.
const SMALL_MM: f64 = 24.0;
/// The least air round the number of a room, millimetres of paper.
const CLOSE_MM: f64 = 0.3;

/// How often the rooms with something in the way try all orders, one after another.
const ROUNDS: usize = 2;
/// How often one thing after another looks for a better place.
const MENDS: usize = 40;

/// In which order the sizes look for their places. What comes first has the better ones, and which
/// of them that has to be is another thing in every house: a few orders are tried, and the plan has
/// the one in which the least is in the way of something else. Where something still is, the rooms it
/// is in try orders of their own.
#[derive(Clone, Copy, PartialEq)]
struct Order {
    /// From the last room and the last door to the first one.
    back: bool,
    /// The width of a room first above and on the left, not below and on the right.
    other_side: bool,
    /// The widths of the rooms before the places of the doors.
    widths_first: bool,
    /// A row with all doors beside a wall where it has room.
    chains: bool,
    /// The marks of the doors before the sizes.
    marks_first: bool,
    /// The number of a small room close to its wall.
    close: bool,
}

impl Order {
    /// The first `n` of them, 64 at the most.
    fn all(n: u8) -> impl Iterator<Item = Order> {
        (0..n).map(|n| Order {
            back: n & 1 != 0,
            other_side: n & 2 != 0,
            widths_first: n & 4 != 0,
            chains: n & 8 == 0,
            marks_first: n & 16 != 0,
            close: n & 32 != 0,
        })
    }
}

/// The orders of the rooms of a storey: one for all of them, and that of each.
#[derive(Clone)]
struct Orders {
    all: Order,
    own: Vec<Order>,
}

impl Orders {
    /// In which order to take things, each of one of the rooms: from the last to the first where the
    /// order for all says so, and those of a room among themselves the other way where its own does.
    fn turned(&self, of: &[usize]) -> Vec<usize> {
        let mut all: Vec<usize> = (0..of.len()).collect();
        if self.all.back {
            all.reverse();
        }
        for (room, own) in self.own.iter().enumerate() {
            if own.back != self.all.back {
                let at: Vec<usize> = (0..all.len()).filter(|i| of[all[*i]] == room).collect();
                for j in 0..at.len() / 2 {
                    all.swap(at[j], at[at.len() - 1 - j]);
                }
            }
        }
        all
    }
}

/// A door inside in a wall along X or along Y, from jamb to jamb; the rooms its place may be told in
/// with the face of the wall there, the better one first.
struct Door {
    k: usize,
    jambs: [f64; 2],
    sides: Vec<(usize, f64)>,
}

impl Door {
    /// The room whose order it follows.
    fn room(&self) -> usize {
        self.sides.first().map_or(0, |s| s.0)
    }
}

/// One width of a room along X or along Y.
struct Strip {
    room: usize,
    k: usize,
    b: Box4,
}

impl Strip {
    /// Whether a door that is told in a room stands beside its lower or left wall, or beside the
    /// other one.
    fn low(&self, d: &Door, (room, face): (usize, f64)) -> Option<bool> {
        let (k, b) = (self.k, self.b);
        let within = b[k] - 1.0 <= d.jambs[0] && d.jambs[1] <= b[k + 2] + 1.0;
        let beside = |side: f64| (face - side).abs() < FACE_MM;
        if room != self.room || d.k != k || !within {
            return None;
        }
        match (beside(b[1 - k]), beside(b[3 - k])) {
            (true, _) => Some(true),
            (_, true) => Some(false),
            _ => None,
        }
    }

    /// The row that says how wide it is, beside its lower or left wall or beside the other one.
    fn row(&self, scale: f64, from_low: bool) -> Row {
        let (k, b) = (self.k, self.b);
        Row {
            k,
            b,
            at: vec![b[k], b[k + 2]],
            from_low,
            open: [false; 2],
            from: self.from(scale),
        }
    }

    /// From its wall to a row, millimetres of paper, with room for the mark of a door between them;
    /// in a narrow room it stands nearer.
    fn from(&self, scale: f64) -> f64 {
        let deep = (self.b[3 - self.k] - self.b[1 - self.k]) / scale;
        if deep < 22.0 {
            2.4
        } else {
            5.0
        }
    }
}

/// A row of sizes across a part of a room along X or along Y.
#[derive(Clone)]
struct Row {
    k: usize,
    b: Box4,
    at: Vec<f64>,
    /// Beside the lower or the left wall of that part, or beside the other one.
    from_low: bool,
    /// Whether its numbers may stand before it and after it.
    open: [bool; 2],
    /// How far from the wall it stands at the least, millimetres of paper.
    from: f64,
}

/// Where a row of sizes across a room stands.
struct Spot {
    across: f64,
    /// What is in the way of its numbers there: words and lines beside them, lines through them.
    bad: (usize, usize),
    /// What goes through the row there.
    lines: Vec<[f64; 2]>,
}

/// What stands in a room: the rows of its name with their height, whether its area, and whether that
/// is beside its number or under it.
#[derive(Clone)]
struct Label {
    rows: Vec<String>,
    high: f64,
    area: bool,
    beside: bool,
}

impl Row {
    /// The face of the wall it stands beside.
    fn wall(&self) -> f64 {
        if self.from_low {
            self.b[1 - self.k]
        } else {
            self.b[3 - self.k]
        }
    }

    /// Whether it goes from wall to wall.
    fn whole(&self) -> bool {
        self.at == [self.b[self.k], self.b[self.k + 2]]
    }

    fn point(&self, along: f64, across: f64) -> P2 {
        if self.k == 0 {
            [along, across]
        } else {
            [across, along]
        }
    }
}

/// A room between the faces of its walls.
struct Room<'a> {
    own: &'a Space,
    /// Its floor: the outline of each part of it.
    rings: Vec<Vec<P2>>,
}

impl Room<'_> {
    fn reach(&self) -> Box4 {
        let boxes: Vec<Box4> = self
            .rings
            .iter()
            .flatten()
            .map(|q| [q[0], q[1], q[0], q[1]])
            .collect();
        around_boxes(boxes.iter()).unwrap_or_default()
    }

    /// Whether a box is on its floor.
    fn holds(&self, b: Box4) -> bool {
        let corners = [[b[0], b[1]], [b[2], b[1]], [b[2], b[3]], [b[0], b[3]]];
        self.rings.iter().any(|r| {
            let within = corners.iter().all(|c| holds(r, *c));
            let free = |q: &P2| !(b[0] < q[0] && q[0] < b[2] && b[1] < q[1] && q[1] < b[3]);
            within && r.iter().all(free)
        })
    }

    /// The rectangles it is made of when it is cut across `k`: where it is as wide along that, one.
    /// A step of its floor beside a thicker wall makes none of its own.
    fn strips(&self, k: usize) -> Vec<Box4> {
        const STEP_MM: f64 = 160.0;
        let mut out: Vec<Box4> = Vec::new();
        for r in &self.rings {
            let mut cuts: Vec<f64> = r.iter().map(|q| q[1 - k]).collect();
            cuts.sort_by(f64::total_cmp);
            cuts.dedup_by(|a, b| (*a - *b).abs() < 1.0);
            for w in cuts.windows(2) {
                let mid = (w[0] + w[1]) / 2.0;
                let mut at: Vec<f64> = Vec::new();
                for (i, a) in r.iter().enumerate() {
                    let b = r[(i + 1) % r.len()];
                    if (a[1 - k] > mid) != (b[1 - k] > mid) {
                        at.push(a[k]);
                    }
                }
                at.sort_by(f64::total_cmp);
                for [u, v] in at.as_chunks::<2>().0 {
                    let mut own = [0.0; 4];
                    (own[k], own[k + 2]) = (*u, *v);
                    (own[1 - k], own[3 - k]) = (w[0], w[1]);
                    let on = |o: &&mut Box4| {
                        (o[k] - u).abs() < 1.0
                            && (o[k + 2] - v).abs() < 1.0
                            && (o[3 - k] - w[0]).abs() < 1.0
                    };
                    match out.iter_mut().find(on) {
                        Some(o) => o[3 - k] = w[1],
                        None => out.push(own),
                    }
                }
            }
        }
        let deep = |b: &Box4| b[3 - k] - b[1 - k];
        // One as wide as a deeper one beside it says nothing new: the deeper one goes on over it.
        let mut told: Vec<Box4> = Vec::new();
        out.sort_by(|a, b| deep(b).total_cmp(&deep(a)));
        for b in out {
            let like = |o: &&mut Box4| {
                let ends = [k, k + 2].iter().all(|c| (o[*c] - b[*c]).abs() < STEP_MM);
                ends && b[1 - k] < o[3 - k] + STEP_MM && o[1 - k] < b[3 - k] + STEP_MM
            };
            let first = told.is_empty();
            match told.iter_mut().find(like) {
                Some(o) => {
                    o[1 - k] = o[1 - k].min(b[1 - k]);
                    o[3 - k] = o[3 - k].max(b[3 - k]);
                }
                None if first || deep(&b) > 3.0 * STEP_MM => told.push(b),
                None => {}
            }
        }
        told
    }
}

/// The ring round the number of a room, wide and high, millimetres of paper.
fn ring_of(number: &str) -> P2 {
    [wide(number) * style().letters_mm.usual + 2.6, 5.0]
}

/// A long ring with round ends about a point, of this size.
fn pill(c: P2, [w, h]: P2) -> Vec<P2> {
    let r = h / 2.0;
    let half = |side: f64| {
        let on = move |i: i32| {
            let (sin, cos) = libm::sincos(f64::from(i) * core::f64::consts::PI / 8.0);
            [c[0] + side * (w / 2.0 - r + r * sin), c[1] - side * r * cos]
        };
        (0..=8).map(on)
    };
    half(1.0).chain(half(-1.0)).collect()
}

/// What a row of sizes tells.
#[derive(Clone)]
enum Of {
    /// How wide a room is there: which of the strips.
    Width(usize),
    /// Where a door is, from a wall or from the jamb of another one.
    Door(usize, Option<usize>),
    /// The same width with all doors in a wall across it.
    Wall(usize, Vec<usize>),
}

#[derive(Clone)]
enum What {
    /// A row of sizes so far across its room, with what goes through it there.
    Sizes {
        row: Row,
        across: f64,
        lines: Vec<[f64; 2]>,
        of: Of,
    },
    /// The mark of a door inside, where it begins and its way.
    Mark {
        door: usize,
        text: String,
        at: P2,
        way: P2,
    },
    /// The number of a room with what stands about it, how large that is, its lower left corner.
    Name { label: Label, size: P2, at: P2 },
    /// The level of the floor.
    Level { at: P2 },
}

/// Something in a room that has its place.
#[derive(Clone)]
struct Item {
    room: usize,
    what: What,
    /// The boxes of its words, and the lines that come with them.
    words: Vec<Box4>,
    lines: Vec<[P2; 2]>,
}

/// What there is to find places for, and what is there before.
struct Given<'a> {
    /// Millimetres of the house in one of the paper.
    scale: f64,
    rooms: &'a [Room<'a>],
    doors: &'a [Door],
    strips: &'a [Strip],
    /// The doors inside with their marks, as in `doors`.
    holes: Vec<(&'a Hole<'a>, Option<&'a String>)>,
    numbers: Vec<String>,
    level: String,
    base: &'a Taken,
    /// The same without the stairs, on which the number of their room stands.
    before: &'a Taken,
    /// The marks beside the outside walls: a size of a room out there may be in their way.
    outer: &'a [Box4],
}

/// What a storey has inside so far.
#[derive(Clone)]
struct Inside<'a> {
    of: &'a Given<'a>,
    items: Vec<Item>,
    /// Through how many marks beside the outside walls the lines of each of them go.
    on: Vec<usize>,
    /// What was there before, with all of these.
    taken: Taken,
    /// The doors whose place is told, and the widths.
    told: Vec<bool>,
    whole: Vec<bool>,
}

/// The size of a room's label by its parts, millimetres of paper.
fn size_of(t: &Label, number: &str, area: &str) -> P2 {
    let l = &style().letters_mm;
    let ([ring_mm, tall], area_mm) = (ring_of(number), wide(area) * l.usual);
    let widest = t.rows.iter().map(|w| wide(w) * t.high).fold(0.0, f64::max);
    let foot = match (t.area, t.beside) {
        (true, true) => ring_mm + 1.2 + area_mm,
        (true, false) => ring_mm.max(area_mm),
        _ => ring_mm,
    };
    let under = if t.area && !t.beside {
        l.usual + 2.4
    } else {
        0.0
    };
    let name = t.rows.len() as f64 * t.high * 1.5;
    let air = if t.rows.is_empty() { 0.0 } else { 0.6 };
    [widest.max(foot), tall + name + air + under]
}

/// What is said of the area of a room.
fn area_of(r: &Space) -> String {
    words().told("area", &[("m2", num2(r.net_area_m2.0))])
}

/// The size of the box round the level of a floor, millimetres of paper.
fn level_size(text: &str) -> P2 {
    let high = style().letters_mm.usual;
    [wide(text) * high + 2.0, high + 1.8]
}

fn apart(a: &Box4, b: &Box4) -> bool {
    a[2] <= b[0] || b[2] <= a[0] || a[3] <= b[1] || b[3] <= a[1]
}

/// The box round a word from `at` along `way`, so long and high.
pub(super) fn box_along(at: P2, way: P2, [long, high]: P2) -> Box4 {
    let up = [-way[1], way[0]];
    let to = [0, 1].map(|c| at[c] + way[c] * long + up[c] * high);
    [
        at[0].min(to[0]),
        at[1].min(to[1]),
        at[0].max(to[0]),
        at[1].max(to[1]),
    ]
}

impl Drawing<'_> {
    /// The rooms: their sizes between the walls with the places of the doors, the marks of these, the
    /// names, the level of the floor. How many words still have something in their way.
    pub(super) fn rooms(&mut self) -> usize {
        let (p, s, level) = (self.p, self.s, &self.s.level.id);
        let mut own: Vec<&Space> = p.arch.spaces.iter().filter(|r| &r.level == level).collect();
        own.sort_by(|a, b| cmp_ids(a.id.as_str(), b.id.as_str()));
        let point = |q: &(i64, i64)| [q.0 as f64, q.1 as f64];
        let rooms: Vec<Room> = own
            .into_iter()
            .map(|own| Room {
                own,
                rings: free_floor(p, own)
                    .iter()
                    .map(|(outer, _)| outer.iter().map(point).collect())
                    .collect(),
            })
            .collect();
        if rooms.is_empty() {
            return 0;
        }
        let doors = self.doors_of(&rooms);
        let mut strips: Vec<Strip> = Vec::new();
        let sized = rooms.iter().enumerate();
        for (room, r) in sized.filter(|r| r.1.own.kind != RoomKind::Stair) {
            for k in [0, 1] {
                strips.extend(r.strips(k).into_iter().map(|b| Strip { room, k, b }));
            }
        }
        let base = self.taken.clone();
        // On a stair stands the number of its room alone, and the lines make way for it.
        let mut before = base.clone();
        self.stairs.iter().for_each(|i| before.release(*i));
        let (marks, outer) = (marks(p), self.outer.clone());
        let holes = s.holes.iter().filter(|h| !h.wall.external);
        let given = Given {
            scale: self.paper.scale,
            rooms: &rooms,
            doors: &doors,
            strips: &strips,
            holes: holes
                .map(|h| (h, marks.get(h.own.opening_type.as_str())))
                .collect(),
            numbers: rooms.iter().map(|r| number(p, r.own)).collect(),
            level: metres(s.level.elevation_mm.0 as f64),
            base: &base,
            before: &before,
            outer: &outer,
        };
        let best = given.best();
        let left = best.trouble().iter().sum();
        for i in best.items {
            self.item(i, &given);
        }
        self.shows(&[]);
        left
    }

    /// Draws what has its place.
    fn item(&mut self, i: Item, given: &Given) {
        for b in &i.words {
            self.take(*b);
            self.words.push(*b);
        }
        for [a, b] in &i.lines {
            self.taken.line(*a, *b);
        }
        let k = self.paper.scale;
        match i.what {
            What::Sizes {
                row, across, lines, ..
            } => {
                self.shows(&[]);
                let way = [[1.0, 0.0], [0.0, 1.0]][row.k];
                let room = row::Room {
                    open: row.open,
                    under: false,
                    lines: &lines,
                    firm: &lines,
                };
                // Its lines begin at the wall with the jambs.
                let foot = if row.whole() { across } else { row.wall() };
                let from: Vec<P2> = row.at.iter().map(|v| row.point(*v, foot)).collect();
                self.paper.row(&from, way, row.point(0.0, across), room);
            }
            What::Mark {
                door,
                text,
                at,
                way,
            } => {
                self.shows(&[given.holes[door].0.own.id.as_str()]);
                let high = style().letters_mm.usual;
                self.paper.text_along(&text, at, high, way, Stand::Left);
            }
            What::Name { label, size, at } => {
                let r = &given.rooms[i.room];
                self.label(r, &given.numbers[i.room], &label, size, at);
            }
            What::Level { at } => {
                self.shows(&[]);
                let [w, h] = level_size(&given.level);
                let b = [at[0], at[1], at[0] + w * k, at[1] + h * k];
                self.paper.path(&ring(b), true, "ROOM", Ink::Thin);
                let foot = [at[0] + k, at[1] + 0.9 * k];
                let high = style().letters_mm.usual;
                self.paper
                    .text(&given.level, foot, high, Stand::Left, "ROOM");
            }
        }
    }

    /// The name of a room, under it its number in a ring and its area with a line under it.
    fn label(&mut self, r: &Room, number: &str, t: &Label, size: P2, at: P2) {
        let l = &style().letters_mm;
        let area = area_of(r.own);
        let k = self.paper.scale;
        let [ring_mm, tall] = ring_of(number);
        let area_mm = wide(&area) * l.usual;
        self.shows(&[r.own.id.as_str()]);
        let mid = at[0] + size[0] * k / 2.0;
        let mut y = at[1];
        let under = |p: &mut Paper, from: P2| {
            p.text(&area, from, l.usual, Stand::Left, "ROOM");
            let to = [from[0] + area_mm * k, from[1] - 0.8 * k];
            p.line([from[0], to[1]], to, "ROOM", Ink::Thin);
        };
        if t.area && !t.beside {
            under(self.paper, [mid - area_mm / 2.0 * k, y + 1.4 * k]);
            y += (l.usual + 2.4) * k;
        }
        let foot = if t.area && t.beside {
            ring_mm + 1.2 + area_mm
        } else {
            ring_mm
        };
        let left = mid - foot * k / 2.0;
        let c = [left + ring_mm / 2.0 * k, y + tall / 2.0 * k];
        self.paper
            .path(&pill(c, [ring_mm * k, tall * k]), true, "ROOM", Ink::Thin);
        let low = c[1] - l.usual / 2.0 * k;
        self.paper
            .text(number, [c[0], low], l.usual, Stand::Middle, "ROOM");
        if t.area && t.beside {
            under(self.paper, [left + (ring_mm + 1.2) * k, low]);
        }
        for (i, w) in t.rows.iter().rev().enumerate() {
            let foot = y + (tall + 1.6 + i as f64 * t.high * 1.5) * k;
            self.paper
                .text(w, [mid, foot], t.high, Stand::Middle, "ROOM");
        }
    }

    /// Where the place of each door inside may be told: first where the leaf does not swing and there
    /// is more room.
    fn doors_of(&self, rooms: &[Room]) -> Vec<Door> {
        let mut out = Vec::new();
        for h in self.s.holes.iter().filter(|h| !h.wall.external) {
            let k = usize::from(h.line.way[1].abs() > 0.5);
            let mut sides: Vec<(f64, (usize, f64))> = Vec::new();
            for left in [true, false] {
                let q = if left {
                    h.core[0] - 5.0
                } else {
                    h.core[1] + 5.0
                };
                let beside = h.line.at(h.middle(), q);
                let own = |r: &Room| r.rings.iter().any(|c| holds(c, beside));
                let Some(room) = rooms.iter().position(own) else {
                    continue;
                };
                if rooms[room].own.kind == RoomKind::Stair {
                    continue;
                }
                let b = rooms[room].reach();
                let deep = (b[2] - b[0]).min(b[3] - b[1]) / self.paper.scale;
                let hinged =
                    h.ty.is_none_or(|t| t.operation_or_default() == Operation::Hinged);
                let swings = hinged && (h.own.swing_or_default().side == SwingSide::Left) == left;
                let worth = deep.min(40.0) - if swings { 12.0 } else { 0.0 };
                sides.push((worth, (room, beside[1 - k])));
            }
            sides.sort_by(|a, b| b.0.total_cmp(&a.0));
            let strip = h.line.strip(h.at, [0.0; 2]);
            let sides = sides.into_iter().map(|s| s.1).collect();
            out.push(Door {
                k,
                jambs: [strip[k], strip[k + 2]],
                sides,
            });
        }
        out
    }
}

/// The box of a word without its edge: what touches that alone is not in its way.
fn core(b: &Box4, scale: f64) -> Box4 {
    let near = 0.25 * scale;
    [b[0] + near, b[1] + near, b[2] - near, b[3] - near]
}

impl<'a> Given<'a> {
    /// How many marks beside the outside walls these lines go through.
    fn through(&self, lines: &[[P2; 2]]) -> usize {
        let on = |m: &&Box4| {
            let m = core(m, self.scale);
            lines.iter().any(|l| crate::paper::strikes(*l, &m))
        };
        self.outer.iter().filter(on).count()
    }

    /// All of it in its places, with as little in the way of something else as there can be.
    fn best(&'a self) -> Inside<'a> {
        let n = self.rooms.len();
        let mut best: Option<(usize, Inside, Orders)> = None;
        for order in Order::all(32) {
            let orders = Orders {
                all: order,
                own: vec![order; n],
            };
            let mut own = self.bare(Vec::new());
            own.lay(&orders, None);
            let bad = own.total();
            if best.as_ref().is_none_or(|b| bad < b.0) {
                best = Some((bad, own, orders));
            }
            if bad == 0 {
                break;
            }
        }
        let Some((_, best, mut orders)) = best else {
            return self.bare(Vec::new());
        };
        let mut best = best.mended();
        // No order may be good for every room at once: those with something in the way try others,
        // while the rest stay as they are.
        for _ in 0..ROUNDS {
            let was = best.total();
            for room in 0..n {
                if !best.concerned().iter().any(|i| best.items[*i].room == room) {
                    continue;
                }
                let bare = best.without(|_, i| i.room == room);
                for order in Order::all(64) {
                    let mut next = orders.clone();
                    next.own[room] = order;
                    let mut own = bare.clone();
                    own.lay(&next, Some(room));
                    let own = own.mended();
                    let bad = own.total();
                    if bad < best.total() {
                        (best, orders) = (own, next);
                    }
                    if bad == 0 {
                        return best;
                    }
                }
            }
            if best.total() == was {
                break;
            }
        }
        best
    }

    /// Only these in their places.
    fn bare(&'a self, items: Vec<Item>) -> Inside<'a> {
        let mut out = Inside {
            of: self,
            items: Vec::new(),
            taken: self.base.clone(),
            on: Vec::new(),
            told: vec![false; self.doors.len()],
            whole: vec![false; self.strips.len()],
        };
        items.into_iter().for_each(|i| out.put(i));
        out
    }
}

impl<'a> Inside<'a> {
    fn put(&mut self, i: Item) {
        for b in &i.words {
            self.taken.take([b[0], b[1]], [b[2], b[3]]);
        }
        for [a, b] in &i.lines {
            self.taken.line(*a, *b);
        }
        if let What::Sizes { of, .. } = &i.what {
            match of {
                Of::Width(s) => self.whole[*s] = true,
                Of::Door(d, _) => self.told[*d] = true,
                Of::Wall(s, all) => {
                    self.whole[*s] = true;
                    all.iter().for_each(|d| self.told[*d] = true);
                }
            }
        }
        self.on.push(self.of.through(&i.lines));
        self.items.push(i);
    }

    /// The same without what is `gone`.
    fn without(&self, gone: impl Fn(usize, &Item) -> bool) -> Inside<'a> {
        let all = self.items.iter().enumerate();
        let left = all.filter(|(n, i)| !gone(*n, i));
        self.of.bare(left.map(|i| i.1.clone()).collect())
    }

    /// How many things are in the way of the words of each item: another word, a line, what was there
    /// before; and how many marks beside the outside walls it is in the way of.
    fn trouble(&self) -> Vec<usize> {
        let own = |b: &Box4| core(b, self.of.scale);
        let all = self.items.iter().enumerate();
        let all: Vec<(usize, Box4)> = all
            .flat_map(|(n, i)| i.words.iter().map(move |b| (n, own(b))))
            .collect();
        let mut out = self.on.clone();
        for (at, (n, b)) in all.iter().enumerate() {
            let others = all.iter().enumerate().filter(|(o, _)| *o != at);
            let on = others.filter(|(_, (_, o))| !apart(b, o)).count();
            let under = usize::from(self.of.before.under(b).0);
            out[*n] += on + self.taken.through(b) + under;
        }
        out
    }

    fn total(&self) -> usize {
        self.trouble().iter().sum()
    }

    /// The items with something in their way, and those that are in it.
    fn concerned(&self) -> Vec<usize> {
        let bad = self.trouble();
        let mut out: Vec<usize> = (0..bad.len()).filter(|i| bad[*i] > 0).collect();
        let words: Vec<Box4> = out
            .iter()
            .flat_map(|i| self.items[*i].words.clone())
            .collect();
        for (n, i) in self.items.iter().enumerate().filter(|(n, _)| bad[*n] == 0) {
            let mut own = Taken::default();
            i.lines.iter().for_each(|[a, b]| own.line(*a, *b));
            if words
                .iter()
                .any(|b| own.through(&core(b, self.of.scale)) > 0)
            {
                out.push(n);
            }
        }
        out
    }

    /// What is in the way of something gives its place up and looks for another one, as long as that
    /// is better.
    fn mended(mut self) -> Inside<'a> {
        for _ in 0..MENDS {
            let bad = self.total();
            if bad == 0 {
                break;
            }
            let all = self.concerned();
            let better = all.into_iter().flat_map(|i| self.others(i));
            let Some(next) = better.into_iter().find(|n| n.total() < bad) else {
                break;
            };
            self = next;
        }
        self
    }

    /// The same with an item at its other places.
    fn others(&self, i: usize) -> Vec<Inside<'a>> {
        let own = &self.items[i];
        let bare = self.without(|n, _| n == i);
        let with = |f: &dyn Fn(&mut Inside<'a>)| {
            let mut next = bare.clone();
            f(&mut next);
            next
        };
        match &own.what {
            What::Sizes { row, of, .. } => match of {
                Of::Width(s) => {
                    let row = |low| self.of.strips[*s].row(self.of.scale, low);
                    let both = [true, false].map(|low| {
                        with(&|n: &mut Inside<'a>| n.sizes(row(low), Of::Width(*s), own.room))
                    });
                    both.into_iter().collect()
                }
                Of::Door(d, _) => {
                    let all = bare.ways(*d, false);
                    let all = all.into_iter().map(|(_, row, from)| {
                        with(&|n: &mut Inside<'a>| {
                            n.sizes(row.clone(), Of::Door(*d, from), own.room);
                        })
                    });
                    all.collect()
                }
                // At another place, or every door by itself.
                Of::Wall(s, doors) => vec![
                    with(&|n: &mut Inside<'a>| n.sizes(row.clone(), of.clone(), own.room)),
                    with(&|n: &mut Inside<'a>| {
                        doors.iter().for_each(|d| n.door(*d, false));
                        n.width(*s, false, false);
                    }),
                ],
            },
            What::Mark { door, .. } => vec![with(&|n: &mut Inside<'a>| n.mark(*door))],
            What::Name { .. } => vec![with(&|n: &mut Inside<'a>| n.name_of(own.room))],
            What::Level { .. } => vec![with(&|n: &mut Inside<'a>| n.level())],
        }
    }

    /// Gives everything a place in these orders, or what is of the room `only`.
    fn lay(&mut self, orders: &Orders, only: Option<usize>) {
        let of = self.of;
        let mine = |room: usize| only.is_none_or(|r| r == room);
        let rooms: Vec<usize> = (0..of.rooms.len()).filter(|r| mine(*r)).collect();
        let doors = (0..of.doors.len()).filter(|d| mine(of.doors[*d].room()));
        let doors: Vec<usize> = doors.collect();
        let held = rooms.iter().map(|r| self.hold(*r, orders.own[*r].close));
        let held: Vec<Option<usize>> = held.collect();
        // A mark finds room beside its door where the sizes leave it, a row has less of it.
        for first in [true, false] {
            for d in &doors {
                if orders.own[of.doors[*d].room()].marks_first == first {
                    self.mark(*d);
                }
            }
            if first {
                self.told_by(orders, &mine);
            }
        }
        for (r, held) in rooms.into_iter().zip(held) {
            if let Some(held) = held {
                self.taken.release(held);
            }
            self.name_of(r);
        }
        let level = |i: &Item| matches!(i.what, What::Level { .. });
        if !self.items.iter().any(level) {
            self.level();
        }
    }

    /// Keeps a place for the number of a small room, `close` to its wall or with a little air.
    fn hold(&mut self, room: usize, close: bool) -> Option<usize> {
        let (r, k) = (&self.of.rooms[room], self.of.scale);
        let b = r.reach();
        if (b[2] - b[0]).min(b[3] - b[1]) > SMALL_MM * k {
            return None;
        }
        let [w, h] = ring_of(&self.of.numbers[room]);
        // A row along a narrow room goes on its right or below: the number keeps to the other side.
        let narrow = usize::from(b[3] - b[1] < b[2] - b[0]);
        let air = if close { CLOSE_MM } else { 1.0 };
        let spare = (b[narrow + 2] - b[narrow]) / 2.0 - ([w, h][narrow] / 2.0 + air) * k;
        let mut off = [0.0; 2];
        off[narrow] = if narrow == 0 {
            -spare.max(0.0)
        } else {
            spare.max(0.0)
        };
        let at = self.near_in(r, [w, h], off, [air.min(0.8), 0.5], false);
        let at = at.or_else(|| self.free_in(r, [w, h], false))?;
        Some(self.taken.hold(at, [at[0] + w * k, at[1] + h * k]))
    }

    /// The mark of a door beside it, off all that is there.
    fn mark(&mut self, door: usize) {
        let (h, Some(text)) = self.of.holes[door] else {
            return;
        };
        let k = self.of.scale;
        let (places, size) = beside(h, text, k, &[false, true]);
        let Some((at, way)) = self.taken.clone().airy(&places, size, 0.4 * k) else {
            return;
        };
        self.put(Item {
            room: self.of.doors[door].room(),
            words: vec![box_along(at, way, size)],
            lines: Vec::new(),
            what: What::Mark {
                door,
                text: text.clone(),
                at,
                way,
            },
        });
    }

    /// The sizes of the rooms along both ways, each once for every width a room has. A row beside a
    /// wall with doors has their jambs too where all its numbers have room in it; else every door is
    /// told by how far it is from a corner.
    fn told_by(&mut self, orders: &Orders, mine: &dyn Fn(usize) -> bool) {
        let of = self.of;
        let (strips, doors) = (of.strips, of.doors);
        let mut in_turn = orders.turned(&strips.iter().map(|s| s.room).collect::<Vec<_>>());
        in_turn.retain(|n| mine(strips[*n].room));
        let mut doors_in_turn = orders.turned(&doors.iter().map(Door::room).collect::<Vec<_>>());
        doors_in_turn.retain(|n| mine(doors[*n].room()));
        for n in in_turn.iter().copied() {
            let s = &strips[n];
            if !orders.own[s.room].chains {
                continue;
            }
            for from_low in [true, false] {
                let own = |d: &usize| {
                    let side = doors[*d].sides.first();
                    side.is_some_and(|side| s.low(&doors[*d], *side) == Some(from_low))
                };
                let own: Vec<usize> = (0..doors.len()).filter(own).collect();
                if own.is_empty() || own.iter().any(|d| !mine(doors[*d].room())) {
                    continue;
                }
                let jambs = own.iter().flat_map(|i| doors[*i].jambs);
                let mut row = s.row(of.scale, from_low);
                row.at.extend(jambs);
                row.at.sort_by(f64::total_cmp);
                row.at.dedup_by(|a, b| (*a - *b).abs() < 1.0);
                let spot = self.place(&row);
                let room = row::Room {
                    lines: &spot.lines,
                    firm: &spot.lines,
                    ..Default::default()
                };
                if spot.bad == (0, 0) && row::fits(&row.at, of.scale, room) {
                    self.sizes(row, Of::Wall(n, own), s.room);
                }
            }
        }
        // What has a free place comes first, then the rest where it is the least in the way.
        for first in [true, false] {
            for free in [true, false] {
                for d in doors_in_turn.iter().copied() {
                    let own = orders.own[doors[d].room()].widths_first != first;
                    if own && !self.told[d] {
                        self.door(d, free);
                    }
                }
                for n in in_turn.iter().copied() {
                    let order = orders.own[strips[n].room];
                    if order.widths_first == first && !self.whole[n] {
                        self.width(n, free, order.other_side);
                    }
                }
            }
        }
    }

    /// Whether a row there is already says how far apart the same walls are.
    fn like(&self, s: &Strip) -> bool {
        self.items.iter().any(|i| match &i.what {
            What::Sizes { row, .. } => {
                let ends = [row.at[0], row.at[row.at.len() - 1]];
                let own = [s.b[s.k], s.b[s.k + 2]];
                row.k == s.k && (0..2).all(|c| (ends[c] - own[c]).abs() < 1.0)
            }
            _ => false,
        })
    }

    /// How wide a room is from wall to wall; `free`: only where the row has a free place. One without
    /// such a place is not where a row beside it says how far apart the same walls are.
    fn width(&mut self, n: usize, free: bool, other_side: bool) {
        let s = &self.of.strips[n];
        // Below and on the right, or on the other side where that is better.
        let two = [(s.k == 0) != other_side, (s.k == 1) != other_side];
        let two = two.map(|low| s.row(self.of.scale, low));
        let [one, other] = [&two[0], &two[1]].map(|r| self.place(r).bad);
        let there = one.min(other) == (0, 0);
        if free && !there {
            return;
        }
        if there || !self.like(s) {
            let [first, second] = two;
            let row = if other < one { second } else { first };
            self.sizes(row, Of::Width(n), s.room);
        } else {
            self.whole[n] = true;
        }
    }

    /// The door the place of which hangs on another one: whether that is told from a wall at last.
    fn stands(&self, mut door: usize) -> bool {
        for _ in 0..self.of.doors.len() {
            let from = self.items.iter().find_map(|i| match &i.what {
                What::Sizes { of, .. } => match of {
                    Of::Door(d, from) if *d == door => Some(*from),
                    Of::Wall(_, all) if all.contains(&door) => Some(None),
                    _ => None,
                },
                _ => None,
            });
            match from {
                Some(Some(next)) => door = next,
                Some(None) => return true,
                None => return false,
            }
        }
        false
    }

    /// The rows that may tell how far a door is from a corner of a room, or from the jamb of another
    /// one there that is told already: from the nearest one on the better side of its wall, or where
    /// there is more room; the least in the way first. `free`: only those that have a free place.
    fn ways(&self, d: usize, free: bool) -> Vec<((usize, usize), Row, Option<usize>)> {
        let (strips, doors) = (self.of.strips, self.of.doors);
        let door = &doors[d];
        let [u, v] = door.jambs;
        let mut out: Vec<((usize, usize), Row, Option<usize>)> = Vec::new();
        for (n, side) in door.sides.iter().enumerate() {
            for s in strips {
                let Some(from_low) = s.low(door, *side) else {
                    continue;
                };
                let (k, b) = (s.k, s.b);
                let there = |o: &usize| {
                    let mut sides = doors[*o].sides.iter();
                    let beside = sides.any(|side| s.low(&doors[*o], *side) == Some(from_low));
                    *o != d && beside && self.stands(*o)
                };
                let others = (0..doors.len()).filter(there);
                let mut ends: Vec<(f64, Option<usize>)> = others
                    .flat_map(|o| doors[o].jambs.map(|j| (j, Some(o))))
                    .collect();
                ends.extend([(b[k], None), (b[k + 2], None)]);
                let near = |a: &&(f64, Option<usize>), b: &&(f64, Option<usize>)| {
                    a.0.total_cmp(&b.0).then(b.1.cmp(&a.1))
                };
                let low = ends.iter().filter(|e| e.0 < u - 1.0).max_by(near);
                let high = ends.iter().filter(|e| e.0 > v + 1.0).min_by(near);
                let far = [low.map(|e| u - e.0), high.map(|e| e.0 - v)];
                for (before, end) in [(true, low), (false, high)] {
                    let Some((end, from)) = end.copied() else {
                        continue;
                    };
                    let own = far[usize::from(!before)];
                    let other = far[usize::from(before)];
                    let farther = usize::from(own > other && other.is_some());
                    let mut row = s.row(self.of.scale, from_low);
                    row.at = if before { vec![end, u] } else { vec![v, end] };
                    row.open = [!before, before];
                    let bad = self.place(&row).bad;
                    if free && bad != (0, 0) {
                        continue;
                    }
                    out.push(((bad.0 * 4 + 2 * n + farther, bad.1), row, from));
                }
            }
        }
        out.sort_by_key(|w| w.0);
        out
    }

    /// Tells where a door is by the best of these ways, if there is one.
    fn door(&mut self, d: usize, free: bool) {
        if let Some((_, row, from)) = self.ways(d, free).into_iter().next() {
            self.sizes(row, Of::Door(d, from), self.of.doors[d].room());
        }
    }

    /// A row of sizes at the best place it has.
    fn sizes(&mut self, r: Row, of: Of, room: usize) {
        let k = self.of.scale;
        let Spot { across, lines, .. } = self.place(&r);
        let way = [[1.0, 0.0], [0.0, 1.0]][r.k];
        let there = row::Room {
            open: r.open,
            under: false,
            lines: &lines,
            firm: &lines,
        };
        let points: Vec<P2> = r.at.iter().map(|v| r.point(*v, across)).collect();
        let words = row::boxes(&points, way, r.point(0.0, across), k, there);
        // The line goes on under a number that stands beyond its end, and every line a little beyond
        // the one it meets.
        let ends = [r.at[0], r.at[r.at.len() - 1]];
        let ends = words
            .iter()
            .fold(ends, |[a, b], n| [a.min(n[r.k]), b.max(n[r.k + 2])]);
        let over = style().beyond_mm() * k;
        let mut own = vec![[
            r.point(ends[0] - over, across),
            r.point(ends[1] + over, across),
        ]];
        if !r.whole() {
            let to = across + if r.from_low { over } else { -over };
            let jambs = r.at.iter();
            own.extend(jambs.map(|v| [r.point(*v, r.wall()), r.point(*v, to)]));
        }
        // The slanted strokes at its ends.
        let half = style().stroke_mm() * k;
        let up = if r.k == 0 { half } else { -half };
        own.extend(r.at.iter().map(|v| {
            let end = |s: f64| r.point(v + s * up, across + s * half);
            [end(-1.0), end(1.0)]
        }));
        self.put(Item {
            room,
            words,
            lines: own,
            what: What::Sizes {
                row: r,
                across,
                lines,
                of,
            },
        });
    }

    /// Where a row of sizes across a room stands: as near to its wall as the numbers have room.
    fn place(&self, r: &Row) -> Spot {
        let (k, b, scale) = (r.k, r.b, self.of.scale);
        let way = [[1.0, 0.0], [0.0, 1.0]][k];
        let deep = b[3 - k] - b[1 - k];
        // Numbers of a row along X stand over it, of one along Y on its left.
        let wallwards = r.from_low == (k == 1);
        let half = style().dim_mm() / 2.0 + 0.2;
        let stripe = [style().over_mm() - half, style().over_mm() + half].map(|v| v * scale);
        // Only what is in the room is in its way.
        let air = 5.0 * scale;
        let taken = self
            .taken
            .about(&[b[0] - air, b[1] - air, b[2] + air, b[3] + air]);
        let rows: Vec<(f64, [f64; 2])> = self
            .items
            .iter()
            .filter_map(|i| match &i.what {
                What::Sizes { row, across, .. } if row.k == k => {
                    Some((*across, [row.at[0], row.at[row.at.len() - 1]]))
                }
                _ => None,
            })
            .collect();
        let mut best: Option<Spot> = None;
        let mut off = r.from + if wallwards { 2.6 } else { 0.0 };
        while off * scale < deep - 1.5 * scale {
            let across = match r.from_low {
                true => b[1 - k] + off * scale,
                false => b[3 - k] - off * scale,
            };
            let on = r.point(0.0, across);
            let points: Vec<P2> = r.at.iter().map(|v| r.point(*v, across)).collect();
            let mut lines = taken.across(way, on, stripe, true);
            // The numbers beside the row keep to the room, and off its own lines from the wall.
            lines.extend([
                [f64::MIN, b[k] + 0.2 * scale],
                [b[k + 2] - 0.2 * scale, f64::MAX],
            ]);
            if wallwards && !r.whole() {
                lines.extend(r.at.iter().map(|v| [*v; 2]));
            }
            let room = row::Room {
                open: r.open,
                under: false,
                lines: &lines,
                firm: &lines,
            };
            let boxes = row::boxes(&points, way, on, scale, room);
            let inside = |n: &Box4| b[0] <= n[0] && n[2] <= b[2] && b[1] <= n[1] && n[3] <= b[3];
            let bad = |n: &&Box4| taken.under(n).0 || !inside(n);
            let words = boxes.iter().filter(bad).count();
            let crossed: usize = boxes.iter().map(|n| taken.under(n).1).sum();
            // Its own line, and those from the jambs to it.
            let ends = [r.at[0], r.at[r.at.len() - 1]];
            let ends = boxes
                .iter()
                .fold(ends, |[a, b], n| [a.min(n[k]), b.max(n[k + 2])]);
            let mut own = vec![ends.map(|v| r.point(v, across))];
            if !r.whole() {
                own.extend(
                    r.at.iter()
                        .map(|v| [r.point(*v, r.wall()), r.point(*v, across)]),
                );
            }
            let struck = own.iter().filter(|l| taken.struck(**l)).count() + self.of.through(&own);
            // Beside another row there is room for its numbers; two lines on one another are none.
            let near = |(at, [u, v]): &(f64, [f64; 2])| {
                let along = r.at[0] < *v && *u < r.at[r.at.len() - 1];
                match (at - across).abs() / scale {
                    far if !along || far > ROW_MM => 0,
                    far if far > 2.0 => 2,
                    _ => 6,
                }
            };
            let near: usize = rows.iter().map(near).sum();
            let along = taken.beside([points[0], points[points.len() - 1]], 0.9 * scale);
            let bad = (words * 4 + struck * 3 + near + crossed + along * 2, crossed);
            if best.as_ref().is_none_or(|s| bad < s.bad) {
                best = Some(Spot { across, bad, lines });
            }
            if bad == (0, 0) {
                break;
            }
            off += 0.5;
        }
        let middle = b[1 - k] + deep / 2.0;
        best.unwrap_or(Spot {
            across: middle,
            bad: (usize::MAX / 8, usize::MAX / 8),
            lines: Vec::new(),
        })
    }

    /// The name of a room, under it its number in a ring and its area with a line under it, as near
    /// to its middle as there is room; in a narrow room one under another, in a small one without
    /// its name, which the list tells.
    fn name_of(&mut self, n: usize) {
        let l = &style().letters_mm;
        let r = &self.of.rooms[n];
        let (number, area) = (&self.of.numbers[n], area_of(r.own));
        let k = self.of.scale;
        let b = r.reach();
        let room = (b[2] - b[0]) / k - 2.0;
        let mut tries: Vec<Label> = Vec::new();
        for high in [l.head, 3.0, l.usual] {
            let rows = lines(&r.own.name, room.min(42.0) / high);
            for beside in [true, false] {
                tries.push(Label {
                    rows: rows.clone(),
                    high,
                    area: true,
                    beside,
                });
            }
        }
        for (area, beside) in [(true, true), (true, false), (false, true)] {
            tries.push(Label {
                rows: Vec::new(),
                high: l.usual,
                area,
                beside,
            });
        }
        // Where nothing is in its way; the number of a room has to stand somewhere.
        let own = tries.iter().find_map(|t| {
            let size = size_of(t, number, &area);
            let at = (size[0] <= room + 1.0).then(|| self.free_in(r, size, false))??;
            Some((t.clone(), size, at))
        });
        let own = own.or_else(|| {
            let t = tries.last()?;
            let size = size_of(t, number, &area);
            let close = self.near_in(r, size, [0.0; 2], [CLOSE_MM, 0.5], false);
            let at = close.or_else(|| self.free_in(r, size, true))?;
            Some((t.clone(), size, at))
        });
        let Some((label, size, at)) = own else {
            return;
        };
        self.put(Item {
            room: n,
            words: vec![[at[0], at[1], at[0] + size[0] * k, at[1] + size[1] * k]],
            lines: Vec::new(),
            what: What::Name { label, size, at },
        });
    }

    /// The place on the floor of a room for a box of paper `size` that is off all words and lines,
    /// the nearest to the middle of the room; its lower left corner. `anyhow`: the best one where
    /// there is none.
    fn free_in(&self, r: &Room, size: P2, anyhow: bool) -> Option<P2> {
        let near = |air: f64, step: f64, anyhow: bool| {
            self.near_in(r, size, [0.0; 2], [air, step], anyhow)
        };
        let free = near(0.8, 1.0, false).or_else(|| near(0.4, 0.5, false));
        free.or_else(|| near(0.2, 1.0, true).filter(|_| anyhow))
    }

    /// The same `off` the middle of the room, with so much air round it, on a grid with such steps,
    /// millimetres of paper.
    fn near_in(&self, r: &Room, size: P2, off: P2, [air, step]: P2, anyhow: bool) -> Option<P2> {
        let k = self.of.scale;
        let b = r.reach();
        let [w, h] = size.map(|v| v * k);
        let (air, step) = (air * k, step * k);
        let mid = [
            (b[0] + b[2] - w) / 2.0 + off[0],
            (b[1] + b[3] - h) / 2.0 + off[1],
        ];
        // As many steps to each side as it is in the room, the nearest to the middle first.
        let steps = |c: usize, long: f64| {
            let free = (b[c + 2] - b[c] - long) / 2.0 - air + off[c].abs();
            let most = if free < 0.0 { -1 } else { (free / step) as i32 };
            (0..=2 * most).map(|n| if n % 2 == 0 { n / 2 } else { -(n + 1) / 2 })
        };
        let taken = self.taken.about(&b);
        let mut best: Option<((bool, usize, i32), P2)> = None;
        for i in steps(0, w) {
            for j in steps(1, h) {
                let far = i * i + j * j;
                // Nothing is better than what is near and free.
                if best.is_some_and(|(c, _)| c <= (false, 0, far)) {
                    break;
                }
                let at = [mid[0] + f64::from(i) * step, mid[1] + f64::from(j) * step];
                let own = [at[0] - air, at[1] - air, at[0] + w + air, at[1] + h + air];
                if !r.holds(own) {
                    continue;
                }
                let (bad, crossed) = taken.under(&own);
                let cost = (bad, crossed, far);
                if (anyhow || !bad && crossed == 0) && best.is_none_or(|(c, _)| cost < c) {
                    best = Some((cost, at));
                }
            }
        }
        best.map(|b| b.1)
    }

    /// The level of the floor in its box, in the largest room it has a place in.
    fn level(&mut self) {
        let (of, k) = (self.of, self.of.scale);
        let size = level_size(&of.level);
        let rooms = of.rooms.iter().enumerate();
        let mut all: Vec<(usize, &Room)> = rooms.filter(|r| r.1.own.open_sky.is_none()).collect();
        all.sort_by(|(_, a), (_, b)| {
            let hall = |r: &Room| !matches!(r.own.kind, RoomKind::Hall | RoomKind::Corridor);
            let area = b.own.net_area_m2.0.total_cmp(&a.own.net_area_m2.0);
            hall(a).cmp(&hall(b)).then(area)
        });
        let own = all
            .into_iter()
            .find_map(|(n, r)| Some((n, self.free_in(r, size, false)?)));
        if let Some((room, at)) = own {
            self.put(Item {
                room,
                words: vec![[at[0], at[1], at[0] + size[0] * k, at[1] + size[1] * k]],
                lines: Vec::new(),
                what: What::Level { at },
            });
        }
    }
}
