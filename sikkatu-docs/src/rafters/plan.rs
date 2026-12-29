// SPDX-License-Identifier: AGPL-3.0-or-later
//! The two plans of a roof: that of the rafters with their marks, and that of the plates, the
//! posts and all that has to stand in the concrete before it is poured. Both lie in the
//! millimetres of the house.

use sikkatu_model::rafters::{
    batten_places, Detail, Fix, JointKind, Member, Part, PartKind, SetKind, Thing, Way, What,
};
use sikkatu_model::roof::Slope;
use sikkatu_model::solid::around;

use super::house::{outline, side, House, Side};
use super::table::{fits, Table};
use super::words::words;
use super::{Page, Refs};
use crate::paper::{
    far, plus, raised_steps, sheets, wide, Fill, Ink, Paper, Stand, Taken, ALIKE, BUBBLE_END, P2,
};

/// Beside the edge of the roof on the paper: the rows of sizes with the marks of the axes, and
/// one row alone.
const WIDE: f64 = 39.0;
const NARROW: f64 = 18.0;
/// From the edge to the first row: the lines of the sections begin between them.
const FIRST: f64 = 11.0;

/// The sheet of a plan: its paper with the lower left corner, and what room is left beside the
/// plan for a table.
struct Ground {
    paper: Paper,
    format: &'static str,
    corner: P2,
    /// The upper left corner of the room for a table and how wide and high it is, on paper.
    beside: P2,
    room: P2,
    /// How much farther out the rows of the axes go on the left and below: the numbers of the
    /// narrow bays in the row before them stand there.
    more: P2,
}

/// The least scale the plan fits its sheet at; the places told below it, over it, on its left and
/// on its right.
fn ground(h: &House, [below, over, left, right]: &[Vec<f64>; 4]) -> Result<Ground, String> {
    let [x0, y0, x1, y1] = h.edge;
    let title = sheets().title_mm;
    // Beside one row alone there is room for the numbers of short steps, up to so much of it.
    let beyond = |more: f64, room: f64| (more - room).max(0.0);
    let on_top = |k: f64| NARROW + 8.0 + beyond(raised_steps(over, k, false), 10.0);
    let of = |format: &'static str, k: f64| -> Option<(P2, P2)> {
        let [w, t] = sheets().formats_mm[format];
        let [l, b, r, u] = sheets().margins_mm;
        let inner = [w - l - r - 4.0, t - b - u - 4.0];
        let need = [
            (x1 - x0) / k
                + WIDE
                + raised_steps(left, k, false)
                + NARROW
                + beyond(raised_steps(right, k, true), 2.0),
            (y1 - y0) / k + WIDE + raised_steps(below, k, true) + on_top(k),
        ];
        let over = need[0] <= inner[0] && need[1] <= inner[1] - title[1];
        let beside = need[0] <= inner[0] - title[0] && need[1] <= inner[1];
        (over || beside).then_some((need, inner))
    };
    let scales = &sheets().scales;
    let mut found = None;
    for format in ["A3", "A2"] {
        for k in scales.iter().filter(|k| **k >= 50.0 && **k <= 100.0) {
            if found.is_none() {
                found = of(format, *k).map(|(need, inner)| (format, *k, need, inner));
            }
        }
    }
    let (format, k, need, inner) = found
        .or_else(|| of("A2", 200.0).map(|(n, i)| ("A2", 200.0, n, i)))
        .ok_or("no sheet is large enough for the roof")?;
    let paper = Paper::new(k)?;
    let more = [(left, false), (below, true)].map(|(at, down)| raised_steps(at, k, down));
    let [l, _, _, u] = sheets().margins_mm;
    let high = sheets().formats_mm[format][1];
    // The upper left corner of the plan with its sizes is that of the frame.
    let corner = [
        x0 - (WIDE + more[0] + l + 2.0) * k,
        y1 + (on_top(k) + u + 2.0 - high) * k,
    ];
    let beside = [
        corner[0] + (l + 2.0 + need[0] + 4.0) * k,
        corner[1] + (high - u - 3.0) * k,
    ];
    Ok(Ground {
        paper,
        format,
        corner,
        beside,
        room: [inner[0] - need[0] - 6.0, inner[1] - title[1] - 4.0],
        more,
    })
}

/// The concrete, the edge of the roof and the axes with their sizes, on the left and below so
/// much farther out.
fn base(h: &House, p: &mut Paper, more: P2, taken: &mut Taken) {
    let [x0, y0, x1, y1] = h.edge;
    // Beams that meet go on to their outer faces: all of them are one body.
    let beams = h.beams.iter().map(|b| {
        let half = b.wide / 2.0;
        let (lo, hi, a, c) = (b.lo - half, b.hi + half, b.pos - half, b.pos + half);
        if b.along_x {
            [lo, a, hi, c]
        } else {
            [a, lo, c, hi]
        }
    });
    for ring in around(&beams.collect::<Vec<_>>()) {
        p.path(&ring, true, "CONC", Ink::Thin);
    }
    let on = [
        x0 - p.mm(WIDE + more[0] - 4.5),
        y0 - p.mm(WIDE + more[1] - 4.5),
    ];
    for (dir, axes) in h.axes.iter().enumerate() {
        let mut points: Vec<P2> = Vec::new();
        let mut marks: Vec<(P2, &str)> = Vec::new();
        for (v, label) in axes {
            let (from, to) = match dir {
                0 => ([*v, on[1] + p.mm(BUBBLE_END)], [*v, y1 + p.mm(3.0)]),
                _ => ([on[0] + p.mm(BUBBLE_END), *v], [x1 + p.mm(3.0), *v]),
            };
            p.axis(from, to);
            marks.push((if dir == 0 { [*v, on[1]] } else { [on[0], *v] }, label));
            points.push(if dir == 0 { [*v, y0] } else { [x0, *v] });
        }
        for b in p.bubbles(&marks, if dir == 0 { [0.0, -1.0] } else { [-1.0, 0.0] }) {
            taken.take([b[0], b[1]], [b[2], b[3]]);
        }
        let way = if dir == 0 { [1.0, 0.0] } else { [0.0, 1.0] };
        let k = p.scale;
        let row = |n: f64| {
            let out = FIRST + 7.0 * n;
            [x0 - (out + more[0]) * k, y0 - (out + more[1]) * k]
        };
        let one = row(1.0);
        // Under the line where it has another row over it.
        p.chain_by(&points, way, one, dir == 0, &[]);
        let mut numbers = Taken::default();
        for b in p.numbers(&points, way, one, dir == 0) {
            numbers.take([b[0], b[1]], [b[2], b[3]]);
            taken.take([b[0], b[1]], [b[2], b[3]]);
        }
        if let (true, Some(a), Some(b)) = (points.len() > 2, points.first(), points.last()) {
            // A little farther out where its number would stand on one of those.
            let ends = [*a, *b];
            let clear = |(n, at): &(f64, f64)| {
                numbers.covered(&[p.number_at(ends, way, row(*n), *at)]) == 0
            };
            let places = [
                (2.0, 0.5),
                (2.4, 0.5),
                (2.0, 0.4),
                (2.0, 0.6),
                (2.0, 0.3),
                (2.0, 0.7),
            ];
            let (n, at) = places.into_iter().find(clear).unwrap_or(places[0]);
            p.dim_at(ends, way, row(n), at);
            let b = p.number_at(ends, way, row(n), at);
            taken.take([b[0], b[1]], [b[2], b[3]]);
        }
    }
}

/// The layer a member is on.
fn layer(part: &Part) -> &'static str {
    if part.made.t_mm.is_some() {
        "STEEL"
    } else {
        "TIMBER"
    }
}

fn flat(v: [i64; 3]) -> P2 {
    [v[0] as f64, v[1] as f64]
}

/// The letters of the marks on a plan, millimetres of paper, and how far some of them go under
/// their line.
const MARK: f64 = 2.0;
const LOW: f64 = 0.45;

/// The mark of a member beside its line, `from` millimetres of paper from its lower end or as
/// near to that as there is room for it.
///
/// It stands first on the side that looks to `mid`, away from the corner of the roof.
fn mark(p: &mut Paper, taken: &mut Taken, (m, part): (&Member, &Part), from: f64, mid: P2) {
    let w = Way::of(m);
    let a = [w.a[0], w.a[1]];
    let back = w.along[0] < -1e-9 || w.along[0].abs() < 1e-9 && w.along[1] < 0.0;
    let read = if back { w.along.map(|v| -v) } else { w.along };
    let up = [-read[1], read[0]];
    let long = p.mm(wide(&m.mark) * MARK);
    // Beside the middle of a short one.
    let from = from.min((w.long - long) / 2.0 / p.scale);
    let half = side(&part.made) / 2.0 + p.mm(0.6);
    let inwards = (mid[0] - a[0]) * up[0] + (mid[1] - a[1]) * up[1] >= -1.0;
    let mut sides = [half, -half - p.mm(MARK)];
    if !inwards {
        sides.reverse();
    }
    let mut places = Vec::new();
    // Nearer to its end where that keeps the mark clear, else a little off its line.
    let steps = (0..12).map(|i| (from + f64::from(i) * 3.0, 0.0));
    let near = [0.2, 0.7].into_iter().filter(|v| *v < from);
    let off = [0.6, 1.2].map(|o| [from, 0.2].map(|s| (s, o))).concat();
    let others = near.map(|s| (s, 0.0)).chain(off);
    for (i, (start, off)) in steps.chain(others).enumerate() {
        let start = p.mm(start);
        if (1..12).contains(&i) && start + long > w.long {
            continue;
        }
        let along = if back { start + long } else { start };
        for side in sides {
            let off = side + side.signum() * p.mm(off) - p.mm(LOW);
            places.push((plus(plus(a, w.along, along), up, off), read));
        }
    }
    // Else right before one of its ends, on its line.
    for start in [-long - p.mm(0.8), w.long + p.mm(0.8)] {
        let along = if back { start + long } else { start };
        let off = -p.mm(MARK / 2.0 + LOW);
        places.push((plus(plus(a, w.along, along), up, off), read));
    }
    // With the room of the letters that go under their line.
    let high = p.mm(MARK + LOW);
    if !taken.is_free(&places, long, high) && aside(p, taken, (&w, &m.mark), long) {
        return;
    }
    if let Some((at, way)) = taken.first(&places, long, high) {
        p.text_along(&m.mark, plus(at, up, LOW * p.scale), MARK, way, Stand::Left);
    }
}

/// The mark of a member that has no room beside it: on a shelf aside, with a line to the member.
fn aside(p: &mut Paper, taken: &mut Taken, (w, name): (&Way, &str), long: f64) -> bool {
    let (long, high) = (long + p.mm(0.8), p.mm(MARK + 1.0));
    let mut places = Vec::new();
    for far in [4.0, 6.0, 9.0, 13.0] {
        for part in [0.5, 0.3, 0.7] {
            let from = plus([w.a[0], w.a[1]], w.along, w.long * part);
            for [x, y] in [[1.0, 1.0], [-1.0, 1.0], [1.0, -1.0], [-1.0, -1.0]] {
                let to = plus(from, [x, y], p.mm(far * core::f64::consts::FRAC_1_SQRT_2));
                let left = if x < 0.0 { to[0] - long } else { to[0] };
                places.push(([left, to[1]], from, to));
            }
        }
    }
    let free = |x: &&(P2, P2, P2)| taken.is_free(&[(x.0, [1.0, 0.0])], long, high);
    let all = || places.iter().filter(free);
    let clear = all().find(|x| !taken.struck([x.1, x.2]));
    let Some(&(at, from, to)) = clear.or_else(|| all().next()) else {
        return false;
    };
    taken.first(&[(at, [1.0, 0.0])], long, high);
    taken.lead(from, to);
    p.line(from, to, "TEXT", Ink::Thin);
    p.line(at, plus(at, [1.0, 0.0], long), "TEXT", Ink::Thin);
    p.dot(from);
    let on = plus(at, [0.4, 0.6], p.scale);
    p.text(name, on, MARK, Stand::Left, "TEXT");
    true
}

/// Keeps other words off the circle of a joint.
pub fn circled(p: &Paper, taken: &mut Taken, at: P2) {
    let r = p.mm(3.0);
    taken.take(plus(at, [-r, -r], 1.0), plus(at, [r, r], 1.0));
}

/// A joint that is told on a plan or on a section: where it is, which way its shelf goes out
/// first, its number and the sheet it is drawn on.
pub struct Call<'a> {
    pub at: P2,
    pub out: P2,
    pub number: &'a str,
    pub sheet: &'a str,
}

/// A place for the shelf of one: where it begins, and the room of its words.
type Shelf = (P2, [f64; 4]);

impl Call<'_> {
    /// Where its shelf may be, the first ones where it would be best.
    fn places(&self, p: &Paper) -> Vec<Shelf> {
        const HIGH: f64 = 2.5;
        let long = p.mm(wide(self.number).max(wide(self.sheet)) * HIGH + 1.6);
        let ways = [[1.0, 1.0], [1.0, 0.4], [0.4, 1.0]];
        let fars = [7.0, 11.0, 16.0, 22.0, 30.0, 40.0, 50.0];
        let all = ways.into_iter().flat_map(|w| fars.map(|f| (f, w)));
        let of = |(far, [a, b]): (f64, P2)| {
            [[a, b], [a, -b], [-a, b], [-a, -b]].map(|[x, y]| {
                let shelf = plus(self.at, [self.out[0] * x, self.out[1] * y], p.mm(far));
                let left = if shelf[0] < self.at[0] {
                    shelf[0] - long
                } else {
                    shelf[0]
                };
                let low = shelf[1] - p.mm(3.6);
                (shelf, [left, low, left + long, low + p.mm(7.4)])
            })
        };
        all.flat_map(of).collect()
    }
}

/// Where the joints are drawn: the circle of each and its shelf, where there is room for that and
/// its line goes through no other word and crosses no other one.
pub fn calls(p: &mut Paper, taken: &mut Taken, all: &[Call]) {
    let places: Vec<Vec<Shelf>> = all.iter().map(|c| c.places(p)).collect();
    // How bad a place is with what is there, first of all words on words, then lines through them.
    let bad = |on: &Taken, i: usize, n: usize| -> usize {
        let (shelf, room) = &places[i][n];
        let (words, lines) = on.under(room);
        let through = on.struck([all[i].at, *shelf]);
        usize::from(words) * 1_000_000 + usize::from(through) * 10_000 + lines * 100 + n
    };
    let with = |on: &mut Taken, i: usize, n: usize| {
        let (shelf, [x0, y0, x1, y1]) = places[i][n];
        on.take([x0, y0], [x1, y1]);
        on.lead(all[i].at, shelf);
    };
    let mut at: Vec<usize> = Vec::new();
    for (i, own) in places.iter().enumerate() {
        let mut there = taken.clone();
        for (j, n) in at.iter().enumerate() {
            with(&mut there, j, *n);
        }
        let best = (0..own.len()).min_by_key(|n| bad(&there, i, *n));
        at.push(best.unwrap_or(0));
    }
    // Two that are in each other's way find their places together.
    for i in 0..all.len() {
        for j in 0..i {
            // How bad each of the two is for the other one: words on words, or lines through them.
            let between = |n: usize, m: usize| -> usize {
                let of = |a: usize, n: usize, b: usize, m: usize| {
                    let mut other = Taken::default();
                    with(&mut other, b, m);
                    bad(&other, a, n) / 10_000
                };
                of(i, n, j, m) + of(j, m, i, n)
            };
            if between(at[i], at[j]) == 0 {
                continue;
            }
            let mut there = taken.clone();
            for (k, n) in at.iter().enumerate() {
                if k != i && k != j {
                    with(&mut there, k, *n);
                }
            }
            let alone = |i: usize| -> Vec<usize> {
                let own = 0..places[i].len();
                own.map(|n| bad(&there, i, n)).collect()
            };
            let (a, b) = (alone(i), alone(j));
            let both = (0..a.len()).flat_map(|n| (0..b.len()).map(move |m| (n, m)));
            let cost = |(n, m): &(usize, usize)| a[*n] + b[*m] + 10_000 * between(*n, *m);
            if let Some((n, m)) = both.min_by_key(cost) {
                (at[i], at[j]) = (n, m);
            }
        }
    }
    for (i, n) in at.into_iter().enumerate() {
        with(taken, i, n);
        let c = &all[i];
        p.callout(c.at, places[i][n].0, c.number, c.sheet);
    }
}

/// Where the rafters stand that begin at the eaves over a wall, with its ends.
fn row(h: &House, s: &Side) -> Vec<f64> {
    const NEAR_MM: f64 = 5.0;
    let k = usize::from(!s.along_x);
    let mut out = Vec::new();
    for (m, part) in h.members() {
        if !matches!(
            part.kind,
            PartKind::Rafter | PartKind::Edge | PartKind::Jack
        ) {
            continue;
        }
        let (a, way) = (flat(m.a), Way::of(m).along);
        let up = way[1 - k] * s.inwards > 0.5;
        // Of a rectangle all of them do; else some begin at a valley.
        let here = (a[1 - k] - s.edge).abs() < NEAR_MM && a[k] > s.lo - 1.0 && a[k] < s.hi + 1.0;
        if up && (h.whole() || here) {
            out.push(a[k]);
        }
    }
    if !out.is_empty() {
        out.extend([s.lo, s.hi]);
    }
    out
}

/// A row of sizes along a wall, from points on the edge of the roof beyond that.
struct Walled {
    points: Vec<P2>,
    way: P2,
    /// Out from the edge of the roof, and where that is.
    out: P2,
    edge: P2,
    /// Short ones have their numbers under the line; so many like ones are told as one.
    down: bool,
    least: usize,
}

impl Walled {
    fn new(s: &Side, at: &[f64]) -> Walled {
        let point = |v: f64| if s.along_x { [v, s.edge] } else { [s.edge, v] };
        let axis = |v: f64| if s.along_x { [0.0, v] } else { [v, 0.0] };
        Walled {
            points: at.iter().map(|v| point(*v)).collect(),
            way: if s.along_x { [1.0, 0.0] } else { [0.0, 1.0] },
            out: axis(-s.inwards),
            edge: axis(s.edge),
            // Those have their numbers away from the house.
            down: matches!(s.place(), 0 | 3),
            // Those in the inner corner cross each other there.
            least: if s.outer { ALIKE } else { ALIKE - 1 },
        }
    }

    fn on(&self, off: f64) -> P2 {
        plus(self.edge, self.out, off)
    }

    /// The room its numbers take where it stands so far from the edge of the roof, and its lines.
    fn laid(&self, p: &Paper, off: f64) -> (Vec<[f64; 4]>, Vec<[P2; 2]>) {
        // Without the gaps at the ends of the numbers.
        const GAP_MM: f64 = 0.4;
        let boxes = p.step_boxes(
            &self.points,
            self.way,
            self.on(off),
            (self.down, self.least),
        );
        let gap = self.way.map(|v| v * p.mm(GAP_MM));
        let own = |[x0, y0, x1, y1]: [f64; 4]| [x0 + gap[0], y0 + gap[1], x1 - gap[0], y1 - gap[1]];
        let boxes = boxes.into_iter().map(own).collect();
        let feet: Vec<[P2; 2]> = self
            .points
            .iter()
            .map(|q| [*q, plus(*q, self.out, off)])
            .collect();
        let along = |q: &P2| q[0] * self.way[0] + q[1] * self.way[1];
        let ends = feet.iter().map(|f| f[1]);
        let first = ends.clone().min_by(|a, b| along(a).total_cmp(&along(b)));
        let last = ends.max_by(|a, b| along(a).total_cmp(&along(b)));
        let line = first.zip(last).map(|(a, b)| [a, b]);
        (boxes, feet.into_iter().chain(line).collect())
    }

    fn draw(&self, p: &mut Paper, off: f64, taken: &mut Taken) {
        for b in p.steps(
            &self.points,
            self.way,
            self.on(off),
            (self.down, self.least),
        ) {
            taken.take([b[0], b[1]], [b[2], b[3]]);
        }
    }
}

/// The rows along the walls at the outer sides of the house, each as far out as the others.
fn outside(h: &House, of: &dyn Fn(&Side) -> Vec<f64>, p: &mut Paper, taken: &mut Taken) {
    for s in h.sides.iter().filter(|s| s.outer) {
        let at = of(s);
        if !at.is_empty() {
            Walled::new(s, &at).draw(p, p.mm(FIRST), taken);
        }
    }
}

/// The numbers of these rows and nothing else.
fn row_words(h: &House, of: &dyn Fn(&Side) -> Vec<f64>, p: &Paper) -> Taken {
    let mut out = Taken::default();
    for s in h.sides.iter().filter(|s| s.outer) {
        let at = of(s);
        if !at.is_empty() {
            for b in Walled::new(s, &at).laid(p, p.mm(FIRST)).0 {
                out.take([b[0], b[1]], [b[2], b[3]]);
            }
        }
    }
    out
}

/// How bad it is that numbers stand on what is there: one on another is worse than any number of
/// lines through it.
fn worth(on: &Taken, boxes: &[[f64; 4]]) -> usize {
    const ON_WORDS: usize = 1_000;
    let of = |b: &[f64; 4]| {
        let (words, lines) = on.under(b);
        ON_WORDS * usize::from(words) + lines.min(2)
    };
    boxes.iter().map(of).sum()
}

/// The rows along the walls in its inner corners: each so far from its wall that their numbers
/// and lines stand clear of each other and of the boxes `also`. What stands there right across
/// from what an outer row tells needs none.
fn in_corners(
    h: &House,
    of: &dyn Fn(&Side) -> Vec<f64>,
    also: &[[f64; 4]],
    p: &mut Paper,
    taken: &mut Taken,
) {
    // So many places a quarter of a millimetre of paper apart, from the first one on.
    const PLACES: usize = 220;
    const FROM_MM: f64 = 7.0;
    let mut there = taken.clone();
    for b in also {
        there.take([b[0], b[1]], [b[2], b[3]]);
    }
    // The rows outside come after these, each where it has to.
    for s in h.sides.iter().filter(|s| s.outer) {
        let at = of(s);
        if at.is_empty() {
            continue;
        }
        let (boxes, lines) = Walled::new(s, &at).laid(p, p.mm(FIRST));
        for b in boxes {
            there.take([b[0], b[1]], [b[2], b[3]]);
        }
        for [a, b] in lines {
            there.line(a, b);
        }
    }
    let told = |along_x: bool| -> Vec<f64> {
        let outer = h.sides.iter().filter(|s| s.outer && s.along_x == along_x);
        outer.flat_map(of).collect()
    };
    let told = [false, true].map(told);
    let own = h.sides.iter().filter(|s| !s.outer).map(|s| (s, of(s)));
    let own = own.filter(|(s, at)| {
        let there = |v: &f64| {
            told[usize::from(s.along_x)]
                .iter()
                .any(|o| (o - v).abs() < 1.0)
        };
        let ends = |v: &f64| (v - s.lo).abs().min((v - s.hi).abs()) < 1.0;
        !at.iter().all(|v| ends(v) || there(v))
    });
    let rows: Vec<Walled> = own.map(|(s, at)| Walled::new(s, &at)).collect();
    // What each of them takes at each place, and how much of that stands on what is there.
    type Laid = (Vec<[f64; 4]>, Vec<[P2; 2]>, usize);
    let far = |n: usize| FROM_MM + 0.25 * n as f64;
    let laid = |row: &Walled| -> Vec<Laid> {
        let of = |n: usize| {
            let (boxes, lines) = row.laid(p, p.mm(far(n)));
            let own = worth(&there, &boxes);
            (boxes, lines, own)
        };
        (0..PLACES).map(of).collect()
    };
    let laid: Vec<Vec<Laid>> = rows.iter().map(laid).collect();
    let between = |a: &Laid, b: &Laid| {
        let mut on = Taken::default();
        for b in &b.0 {
            on.take([b[0], b[1]], [b[2], b[3]]);
        }
        for [a, b] in &b.1 {
            on.line(*a, *b);
        }
        worth(&on, &a.0)
    };
    // Of each two of them at each two places.
    let n = rows.len();
    let of = |i: usize, j: usize| -> Vec<usize> {
        let all = (0..PLACES).flat_map(|a| (0..PLACES).map(move |b| (a, b)));
        let one = |(a, b): (usize, usize)| {
            let (a, b) = (&laid[i][a], &laid[j][b]);
            between(a, b) + between(b, a)
        };
        all.map(one).collect()
    };
    let pairs: Vec<Vec<Vec<usize>>> = (0..n).map(|i| (0..i).map(|j| of(i, j)).collect()).collect();
    let worse = |at: &[usize]| -> usize {
        let one = |i: usize| {
            let others = (0..i).map(|j| pairs[i][j][at[i] * PLACES + at[j]]);
            laid[i][at[i]].2 + others.sum::<usize>()
        };
        (0..n).map(one).sum()
    };
    // Two of them at a time, the others where they are.
    let mut at = vec![0; n];
    for _ in 0..3 {
        let was = at.clone();
        for i in 0..n {
            for j in 0..=i {
                let ways = (0..PLACES).flat_map(|a| (0..PLACES).map(move |b| [a, b]));
                let of = |[a, b]: [usize; 2]| {
                    let mut own = at.clone();
                    (own[j], own[i]) = (b, a);
                    own
                };
                let best = ways.map(of);
                let best = best.min_by_key(|v| (worse(v), v.iter().sum::<usize>()));
                at = best.unwrap_or_else(|| at.clone());
            }
        }
        if at == was {
            break;
        }
    }
    for (row, n) in rows.iter().zip(at) {
        let (_, lines) = row.laid(p, p.mm(far(n)));
        for [a, b] in lines {
            taken.line(a, b);
        }
        row.draw(p, p.mm(far(n)), taken);
    }
}

/// The places told below the house, over it, on its left and on its right.
fn outer_rows(h: &House, of: &dyn Fn(&Side) -> Vec<f64>) -> [Vec<f64>; 4] {
    [0, 1, 2, 3].map(|place| {
        let own = h.sides.iter().filter(|s| s.outer && s.place() == place);
        own.map(of).next().unwrap_or_default()
    })
}

/// The plan of the rafters.
pub fn rafters(h: &House, refs: &Refs) -> Result<Page, String> {
    let w = words();
    let mut g = ground(h, &outer_rows(h, &|s| row(h, s)))?;
    let more = g.more;
    let mut taken = Taken::default();
    let table = members(h, &|k| !matches!(k, PartKind::Batten | PartKind::Plate));
    let tables = beside(&g, vec![table], &mut taken);
    let p = &mut g.paper;
    base(h, p, more, &mut taken);
    let [x0, y0, x1, y1] = h.edge;
    let mid = [(x0 + x1) / 2.0, (y0 + y1) / 2.0];
    let own: Vec<usize> = (0..h.f.details.len())
        .filter(|i| refs.on_plan[*i])
        .collect();
    for i in &own {
        circled(p, &mut taken, flat(h.f.details[*i].at));
    }
    for (m, part) in h.members() {
        if !matches!(part.kind, PartKind::Plate | PartKind::Batten) {
            let ring = outline(m, &part.made);
            for (i, a) in ring.iter().enumerate() {
                taken.line(*a, ring[(i + 1) % ring.len()]);
            }
        }
    }
    if !h.whole() {
        // Some of the sections end in the inner corner, where a row of sizes finds its place.
        lookouts(h, p, &mut taken);
        let marks = super::cuts::mark_boxes(h, p);
        in_corners(h, &|s| row(h, s), &marks, p, &mut taken);
        outside(h, &|s| row(h, s), p, &mut taken);
        super::cuts::marks(h, p, &Taken::default(), &mut taken);
    } else {
        // The marks of the sections stand where they do: words keep off them.
        for [x0, y0, x1, y1] in super::cuts::mark_boxes(h, p) {
            taken.take([x0, y0], [x1, y1]);
        }
    }
    slopes(h, p, &mut taken);
    if h.whole() {
        lookouts(h, p, &mut taken);
    }
    // What lies under the rafters first, in dashes.
    let mut hips: Vec<(&Member, &Part)> = Vec::new();
    let mut rafters: Vec<(&Member, &Part)> = Vec::new();
    for (m, part) in h.members() {
        let ring = outline(m, &part.made);
        match part.kind {
            PartKind::Plate | PartKind::Batten => {}
            PartKind::Post => p.fill(&ring, Fill::Solid),
            PartKind::Purlin | PartKind::Girder => p.path(&ring, true, "HIDDEN", Ink::Seen),
            _ => p.path(&ring, true, layer(part), Ink::Seen),
        }
        match part.kind {
            PartKind::Rafter | PartKind::Edge | PartKind::Jack => rafters.push((m, part)),
            PartKind::Hip | PartKind::Valley => hips.push((m, part)),
            PartKind::Purlin | PartKind::Ridge | PartKind::Girder => hips.push((m, part)),
            _ => {}
        }
    }
    // The shortest first: there are not many places beside them.
    rafters.sort_by(|x, y| Way::of(x.0).long.total_cmp(&Way::of(y.0).long));
    for of in rafters {
        mark(p, &mut taken, of, 1.5, mid);
    }
    for (m, part) in hips {
        let from = if matches!(part.kind, PartKind::Hip | PartKind::Valley) {
            18.0
        } else {
            6.0
        };
        mark(p, &mut taken, (m, part), from, mid);
    }
    braces(h, p, &mut taken);
    if h.whole() {
        let rows = row_words(h, &|s| row(h, s), p);
        outside(h, &|s| row(h, s), p, &mut taken);
        super::cuts::marks(h, p, &rows, &mut taken);
    }
    // The joints no section shows.
    let of = |i: usize| {
        let at = flat(h.f.details[i].at);
        Call {
            at,
            // Outwards from the middle of the house.
            out: [0, 1].map(|c| if at[c] < mid[c] - 1.0 { -1.0 } else { 1.0 }),
            number: &refs.numbers[i],
            sheet: &refs.sheets[i],
        }
    };
    let joints: Vec<Call> = own.into_iter().map(of).collect();
    calls(p, &mut taken, &joints);
    for (t, at) in tables {
        t.draw(p, at);
    }
    Ok(Page {
        name: "rafters".into(),
        title: w.head("plan"),
        paper: g.paper,
        format: g.format,
        corner: g.corner,
        aslant: false,
    })
}

/// The slopes of the roof: their edges, and in each an arrow down it with its angle, between two
/// rafters as near to its middle as there is room.
fn slopes(h: &House, p: &mut Paper, taken: &mut Taken) {
    const HIGH: f64 = 3.5;
    for plane in &h.roof.planes {
        let ring: Vec<P2> = plane
            .points
            .iter()
            .map(|q| [q.0 .0 as f64, q.1 .0 as f64])
            .collect();
        p.path(&ring, true, "ROOF", Ink::Thin);
        let Some(s) = Slope::of(plane) else { continue };
        let [gx, gy] = s.rise;
        let long = (gx * gx + gy * gy).sqrt();
        if long < 1e-6 {
            continue;
        }
        let down = [-gx / long, -gy / long];
        let back = down[0] < -1e-9 || down[0].abs() < 1e-9 && down[1] < 0.0;
        let read = if back { down.map(|v| -v) } else { down };
        let up = [-read[1], read[0]];
        let n = ring.len().max(1) as f64;
        let mid = ring
            .iter()
            .fold([0.0; 2], |a, q| [a[0] + q[0] / n, a[1] + q[1] / n]);
        // The room of the arrow with the text over it: from a little under its line.
        let text = format!("{}\u{b0}", sikkatu_model::lang::num(s.degrees()));
        let arrow = 12.0f64.max(wide(&text) * HIGH + 1.0);
        let (long, high, under) = (p.mm(arrow), p.mm(HIGH + 2.3), p.mm(1.0));
        let mut places = Vec::new();
        for i in 0..=24 {
            for side in [1.0, -1.0] {
                for along in [0.0, 1.0, -1.0, 2.0, -2.0] {
                    let at = plus(mid, up, side * f64::from(i) * h.f.spacing_mm as f64 / 8.0);
                    let at = plus(at, read, along * p.mm(7.0) - long / 2.0);
                    let low = plus(at, up, -under);
                    let far = [plus(low, read, long), plus(low, up, high)];
                    let last = plus(far[0], up, high);
                    if [low, far[0], far[1], last].iter().all(|q| holds(&ring, *q)) {
                        places.push((low, read));
                    }
                }
            }
        }
        let Some((low, _)) = taken.first(&places, long, high) else {
            continue;
        };
        let a = plus(low, up, under);
        let b = plus(a, read, long);
        let (tail, head) = if back { (b, a) } else { (a, b) };
        p.arrow(tail, head);
        let at = plus(a, read, (long - p.mm(wide(&text) * HIGH)) / 2.0);
        p.text_along(&text, plus(at, up, p.mm(1.0)), HIGH, read, Stand::Left);
    }
}

/// Whether a point is inside a ring.
pub fn holds(ring: &[P2], at: P2) -> bool {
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

/// The straps over the rafters, each with its mark.
fn braces(h: &House, p: &mut Paper, taken: &mut Taken) {
    for b in &h.f.braces {
        let (a, c) = (flat(b.a), flat(b.b));
        p.line(a, c, "STEEL", Ink::Seen);
        let long = far(a, c).max(1.0);
        let way = [(c[0] - a[0]) / long, (c[1] - a[1]) / long];
        // Read from the left, over the line or under it.
        let read = if way[0] < 0.0 { way.map(|v| -v) } else { way };
        let up = [-read[1], read[0]];
        let word = p.mm(wide(&b.mark) * MARK);
        let mut places = Vec::new();
        for k in [0.12, 0.2, 0.28, 0.36, 0.64, 0.72, 0.8] {
            let mid = plus(a, way, long * k);
            for off in [p.mm(0.6), -p.mm(0.6 + MARK)] {
                places.push((plus(plus(mid, read, -word / 2.0), up, off), read));
            }
        }
        if let Some((at, way)) = taken.first(&places, word, p.mm(MARK)) {
            p.text_along(&b.mark, at, MARK, way, Stand::Left);
        }
    }
}

/// The line the boards of the eaves on a last rafter go from: at a gable the edge of the roof
/// beyond it, at a corner under a hip the edge that meets its eaves there, where no other jack
/// rafter is nearer to that. Where it is, and which way it is from there to the rafter.
fn from_edge(h: &House, m: &Member, part: &Part) -> Option<(f64, f64)> {
    const NEAR_MM: f64 = 5.0;
    let w = Way::of(m);
    let k = usize::from(w.along[0].abs() > 0.5);
    let n = h.outline.len();
    let edges = (0..n).map(|i| (h.outline[i], h.outline[(i + 1) % n]));
    if part.kind == PartKind::Edge {
        let beside = edges.filter(|(a, b)| {
            let (lo, hi) = (a[1 - k].min(b[1 - k]), a[1 - k].max(b[1 - k]));
            let mid = (m.a[1 - k] + m.b[1 - k]) as f64 / 2.0;
            (a[k] - b[k]).abs() < 1.0 && lo < mid && mid < hi
        });
        let far = |e: &(P2, P2)| (e.0[k] - w.a[k]).abs();
        let near = beside.min_by(|a, b| far(a).total_cmp(&far(b)))?;
        return Some((near.0[k], (w.a[k] - near.0[k]).signum()));
    }
    // It has to begin at the eaves, and those to end at a corner that looks out.
    let on = |p: P2, (a, b): (P2, P2)| {
        let (lo, hi) = (a[k].min(b[k]), a[k].max(b[k]));
        let level = (a[1 - k] - b[1 - k]).abs() < 1.0;
        level && (p[1 - k] - a[1 - k]).abs() < NEAR_MM && lo < p[k] && p[k] < hi
    };
    let mut own = edges.enumerate().filter(|(_, e)| on([w.a[0], w.a[1]], *e));
    let (i, eaves) = own.next()?;
    let ends = [(i, eaves.0), ((i + 1) % n, eaves.1)];
    let far = |e: &(usize, P2)| (e.1[k] - w.a[k]).abs();
    let near = ends.into_iter().min_by(|a, b| far(a).total_cmp(&far(b)))?;
    let (a, b, c) = (
        h.outline[(near.0 + n - 1) % n],
        near.1,
        h.outline[(near.0 + 1) % n],
    );
    let out = (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0]) > 0.0;
    let hip = h.members().any(|(o, q)| {
        let d = [o.a[0] as f64 - b[0], o.a[1] as f64 - b[1]];
        q.kind == PartKind::Hip && d[0].abs().max(d[1].abs()) < 300.0
    });
    let nearer = h.members().any(|(o, q)| {
        let p = flat(o.a);
        q.kind == PartKind::Jack
            && turned_as(Way::of(o).along, w.along)
            && on(p, eaves)
            && (p[k] - b[k]).abs() < (w.a[k] - b[k]).abs() - 1.0
    });
    (out && hip && !nearer).then_some((b[k], (w.a[k] - b[k]).signum()))
}

/// Whether two ways are one.
fn turned_as(a: P2, b: P2) -> bool {
    far(a, b) < 0.1
}

/// The boards that carry the eaves beyond the last rafters, over what they lie on, and their
/// mark once on each side: at a gable from inside over the last rafter to the edge of the roof,
/// at a corner from the second jack rafter to the hip.
fn lookouts(h: &House, p: &mut Paper, taken: &mut Taken) {
    let of = |k: PartKind| h.f.parts.iter().filter(move |x| x.kind == k);
    let (boards, Some(batten)): (Vec<&Part>, _) =
        (of(PartKind::Lookout).collect(), of(PartKind::Batten).next())
    else {
        return;
    };
    // Those of the gables come first; the battens may do it there.
    let gables = of(PartKind::Edge).next().is_some();
    let own = |d: &Detail| {
        let lies = |t: &Thing| t.what == What::Lookout;
        d.kind == JointKind::Batten && d.things.iter().any(lies)
    };
    let wider = gables && h.f.details.iter().any(own);
    let at_gable = boards.first().filter(|_| wider);
    let at_corner = boards.get(usize::from(wider));
    let step = h.f.batten_step_mm as f64;
    let apart = h.f.spacing_mm as f64;
    for (m, part) in h.members() {
        let first = !h.f.members.iter().any(|o| o.b == m.a);
        let gable = part.kind == PartKind::Edge;
        let own = match part.kind {
            PartKind::Edge => at_gable,
            PartKind::Jack if first => at_corner,
            _ => None,
        };
        let Some((own, (from, way))) = own.zip(from_edge(h, m, part)) else {
            continue;
        };
        let broad = side(&own.made);
        let w = Way::of(m);
        let steep = w.steep();
        let k = usize::from(w.along[0].abs() > 0.5);
        // From the edge of the roof inwards.
        let here = (w.a[k] - from) * way;
        let on = |x: f64, s: f64| {
            let at = w.at(s, 0.0, 0.0);
            let x = from + way * x;
            if k == 0 {
                [x, at[1]]
            } else {
                [at[0], x]
            }
        };
        let rows = batten_places(w.long * steep, step, side(&batten.made));
        // The hip is as far from one edge of the roof as from the other.
        let begins = |s: f64| if gable { 0.0 } else { s };
        let far_in = if gable {
            own.length_mm as f64
        } else {
            here + apart
        };
        let rows: Vec<f64> = rows.into_iter().map(|r| r / steep).collect();
        let rows: Vec<f64> = rows
            .into_iter()
            .filter(|r| gable || here - r > apart + 1.0)
            .collect();
        let wide_on = broad / steep;
        for r in &rows {
            let (a, b) = (*r, r + wide_on);
            let ring = [
                on(begins(a), a),
                on(far_in, a),
                on(far_in, b),
                on(begins(b), b),
            ];
            p.path(&ring, true, "BATTEN", Ink::Thin);
        }
        // The mark between two of them, beyond the last rafter.
        let at = if gable { rows.len().div_ceil(2) } else { 0 };
        let Some(r) = rows.get(at) else { continue };
        let (a, room) = (r + wide_on, (step - broad) / steep);
        let high = p.mm(MARK);
        let long = p.mm(wide(&own.mark) * MARK);
        let free = [begins(a + room), here - side(&part.made) / 2.0];
        if room < 1.1 * high || long > free[1] - free[0] {
            continue;
        }
        let c = plus(on((free[0] + free[1]) / 2.0, a + room / 2.0), [0.0; 2], 0.0);
        let (at, read) = if k == 0 {
            ([c[0] - long / 2.0, c[1] - high / 2.0], [1.0, 0.0])
        } else {
            ([c[0] + high / 2.0, c[1] - long / 2.0], [0.0, 1.0])
        };
        if let Some((at, read)) = taken.first(&[(at, read)], long, high) {
            p.text_along(&own.mark, at, MARK, read, Stand::Left);
        }
    }
}

/// The tables that fit into the room beside a plan, one under another, with the upper left corner
/// of each: nothing else stands there, nor on the title block, nor beyond the frame.
fn beside(g: &Ground, tables: Vec<Table>, taken: &mut Taken) -> Vec<(Table, P2)> {
    let [lo, hi] = g.paper.inside(g.corner, g.format);
    let k = g.paper.scale;
    taken.within(plus(lo, [1.0, 1.0], k), plus(hi, [-1.0, -1.0], k));
    let [w, t] = sheets().title_mm;
    let title = plus([hi[0], lo[1]], [-w - 1.0, t + 1.0], k);
    taken.take([title[0], lo[1]], [hi[0], title[1]]);
    let mut y = 0.0;
    let mut out = Vec::new();
    for t in tables {
        let (wide, high) = (t.wide(), t.high());
        if wide <= g.room[0] && y + high <= g.room[1] {
            let at = plus(g.beside, [0.0, -y], g.paper.scale);
            let low = plus(at, [0.0, -high], g.paper.scale);
            taken.take(low, plus(at, [wide, 0.0], g.paper.scale));
            out.push((t, at));
            y += high + 6.0;
        }
    }
    out
}

/// The marks on a plan with what they are.
fn members(h: &House, own: &dyn Fn(PartKind) -> bool) -> Table {
    let w = words();
    let rows: Vec<Vec<String>> =
        h.f.parts
            .iter()
            .filter(|p| own(p.kind))
            .map(|p| {
                vec![
                    p.mark.clone(),
                    w.part(p.kind, h.f.material),
                    w.made(&p.made),
                    p.length_mm.to_string(),
                    p.count.to_string(),
                ]
            })
            .collect();
    let heads = ["mark", "name", "section", "length", "count"].map(|k| w.column(k));
    let wide = |i: usize, least: f64, most: f64| {
        let cells = rows.iter().map(|r| &r[i]);
        fits(cells, least).min(most)
    };
    let sizes = [
        wide(0, 14.0, 20.0),
        wide(1, 24.0, 46.0),
        wide(2, 24.0, 40.0),
        16.0,
        12.0,
    ];
    let columns: Vec<(String, f64, bool)> = heads
        .into_iter()
        .zip(sizes)
        .enumerate()
        .map(|(i, (h, s))| (h, s, i > 2))
        .collect();
    let mut t = Table::new(w.head("schedule"), &columns);
    t.rows = rows;
    t.fitted()
}

/// The posts on a beam inside with the axes beside them: along `k`, the beam at `pos` on the
/// other axis.
struct Along {
    k: usize,
    pos: f64,
    on: Vec<f64>,
}

impl Along {
    fn way(&self) -> P2 {
        [[1.0, 0.0], [0.0, 1.0]][self.k]
    }

    fn at(&self, along: f64, off: f64) -> P2 {
        if self.k == 0 {
            [along, self.pos + off]
        } else {
            [self.pos + off, along]
        }
    }

    fn points(&self) -> Vec<P2> {
        self.on.iter().map(|v| self.at(*v, 0.0)).collect()
    }

    /// The room its numbers take where the row stands so far from the beam, and its line.
    fn laid(&self, p: &Paper, off: f64) -> (Vec<[f64; 4]>, [P2; 2]) {
        let numbers = p.numbers(&self.points(), self.way(), self.at(0.0, off), false);
        let ends = [self.on[0], self.on[self.on.len() - 1]];
        (numbers, ends.map(|v| self.at(v, off)))
    }
}

/// Rows of sizes along beams that cross: each beside its beam where its numbers stand clear of
/// the others, and those of its line.
fn along_beams(rows: &[Along], p: &mut Paper, taken: &mut Taken) {
    const PLACES: [f64; 14] = [
        -7.5, 7.5, -13.0, 13.0, -10.0, 10.0, -16.0, 16.0, -20.0, 20.0, -24.0, 24.0, -28.0, 28.0,
    ];
    let mut at = vec![0; rows.len()];
    // Each in its turn, until none has a better place.
    for _ in 0..4 {
        let was = at.clone();
        for (i, row) in rows.iter().enumerate() {
            let others = rows.iter().zip(&at).enumerate().filter(|(j, _)| *j != i);
            let others = others.map(|(_, (r, n))| r.laid(p, p.mm(PLACES[*n])));
            let others: Vec<(Vec<[f64; 4]>, [P2; 2])> = others.collect();
            let mut all = taken.clone();
            for (boxes, [a, b]) in &others {
                for b in boxes {
                    all.take([b[0], b[1]], [b[2], b[3]]);
                }
                all.line(*a, *b);
            }
            let worse = |n: &usize| {
                let (boxes, [a, b]) = row.laid(p, p.mm(PLACES[*n]));
                let mut line = Taken::default();
                line.line(a, b);
                let theirs: usize = others.iter().map(|(b, _)| line.covered(b)).sum();
                worth(&all, &boxes) + theirs
            };
            at[i] = (0..PLACES.len()).min_by_key(worse).unwrap_or(0);
        }
        if at == was {
            break;
        }
    }
    for (row, n) in rows.iter().zip(at) {
        let off = p.mm(PLACES[n]);
        let (boxes, [a, b]) = row.laid(p, off);
        for b in boxes {
            taken.take([b[0], b[1]], [b[2], b[3]]);
        }
        taken.line(a, b);
        p.chain(&row.points(), row.way(), row.at(0.0, off));
    }
}

/// The plan of the plates, the posts, the studs and the plates cast into the concrete.
pub fn plates(h: &House, refs: &Refs) -> Result<Page, String> {
    let w = words();
    // The studs of the plates on the left wall and on that below, but for those of the shoes at
    // their ends.
    let along = |s: &Side| {
        const CORNER_MM: f64 = 350.0;
        let k = usize::from(!s.along_x);
        let studs = h.f.sets.iter().filter(|s| s.kind == SetKind::Stud);
        let at = studs.map(|s| flat(s.at)).filter(|q| {
            let far = (q[k] - s.lo).min(s.hi - q[k]);
            (q[1 - k] - s.pos).abs() < 90.0 && far > CORNER_MM
        });
        at.map(|q| q[k]).chain([s.lo, s.hi]).collect::<Vec<_>>()
    };
    let mut g = ground(h, &outer_rows(h, &along))?;
    let more = g.more;
    let mut taken = Taken::default();
    let marked = members(h, &|k| {
        matches!(k, PartKind::Post | PartKind::Girder | PartKind::Plate)
    });
    let tables = beside(&g, vec![marked, sets(h)], &mut taken);
    let p = &mut g.paper;
    base(h, p, more, &mut taken);
    let [x0, y0, x1, y1] = h.edge;
    let mid = [(x0 + x1) / 2.0, (y0 + y1) / 2.0];
    p.path(&h.outline, true, "ROOF", Ink::Thin);
    let own = |d: &Detail| {
        let foot = matches!(
            d.kind,
            JointKind::HipFoot | JointKind::PostFoot | JointKind::Eaves
        );
        foot || d.kind == JointKind::Beam && d.of == Some(PartKind::Girder)
    };
    for d in h.f.details.iter().filter(|d| own(d)) {
        circled(p, &mut taken, flat(d.at));
    }
    /// How far from the middle of the shoe of a post or a hip its studs stand at the most, and
    /// from the axis of a wall those of a rafter.
    const SHOE_MM: f64 = 200.0;
    const ACROSS_MM: f64 = 90.0;
    for s in &h.f.sets {
        let (at, r) = (flat(s.at), p.mm(1.6));
        taken.take(plus(at, [-r, -r], 1.0), plus(at, [r, r], 1.0));
    }
    // The posts on each beam inside, from the axes beside them; so are the beams under others,
    // where they end on those of concrete.
    let girders: Vec<(&Member, &Part)> = h
        .members()
        .filter(|(_, q)| q.kind == PartKind::Girder)
        .collect();
    let on_girder = |at: P2| {
        girders.iter().any(|(m, _)| {
            let w = Way::of(m);
            let d = [at[0] - w.a[0], at[1] - w.a[1]];
            let on = d[0] * w.along[0] + d[1] * w.along[1];
            let off = d[1] * w.along[0] - d[0] * w.along[1];
            off.abs() < 60.0 && on > 0.0 && on < w.long
        })
    };
    let posts = h.members().filter(|(_, q)| q.kind == PartKind::Post);
    let posts = posts.map(|(m, _)| flat(m.a));
    let (borne, posts): (Vec<P2>, Vec<P2>) = posts.partition(|at| on_girder(*at));
    let ends: Vec<P2> = girders
        .iter()
        .flat_map(|(m, _)| girder_ends(h, m))
        .collect();
    let posts: Vec<P2> = posts.into_iter().chain(ends).collect();
    let mut told = vec![false; posts.len()];
    let mut lines: Vec<(usize, f64, Vec<f64>)> = Vec::new();
    for b in &h.beams {
        let k = usize::from(!b.along_x);
        let mut on = Vec::new();
        for (i, q) in posts.iter().enumerate() {
            let here = (q[1 - k] - b.pos).abs() < 1.0 && q[k] >= b.lo - 1.0 && q[k] <= b.hi + 1.0;
            if here && !told[i] {
                told[i] = true;
                on.push(q[k]);
            }
        }
        match lines
            .iter_mut()
            .find(|l| l.0 == k && (l.1 - b.pos).abs() < 1.0)
        {
            Some(l) => l.2.extend(on),
            None => lines.push((k, b.pos, on)),
        }
    }
    let rows = lines.into_iter().filter(|l| !l.2.is_empty());
    let rows = rows.map(|(k, pos, mut on)| {
        on.sort_by(f64::total_cmp);
        let (first, last) = (on[0], on[on.len() - 1]);
        let axes: Vec<f64> = h.axes[k].iter().map(|a| a.0).collect();
        let before = axes.iter().copied().filter(|a| *a < first + 1.0);
        let before = before.fold(f64::MIN, f64::max);
        let after = axes.iter().copied().filter(|a| *a > last - 1.0);
        let after = after.fold(f64::MAX, f64::min);
        on.extend(axes.into_iter().filter(|a| *a >= before && *a <= after));
        on.sort_by(f64::total_cmp);
        Along { k, pos, on }
    });
    let rows: Vec<Along> = rows.collect();
    let foot = |kind: JointKind, of: Option<PartKind>| {
        let own = h.f.joints.iter();
        let own = own.filter(move |j| j.kind == kind && j.of == of);
        own.flat_map(|j| &j.held).find_map(|f| match f {
            Fix::Shoe {
                long_mm, wide_mm, ..
            }
            | Fix::Embedded {
                long_mm, wide_mm, ..
            } => Some([*long_mm, *wide_mm]),
            _ => None,
        })
    };
    let studs = h.f.sets.iter().filter(|s| s.kind == SetKind::Stud);
    let studs: Vec<P2> = studs.map(|s| flat(s.at)).collect();
    // The plates about the studs of the hips and of the valleys.
    let mut feet = Vec::new();
    if let Some(size) = foot(JointKind::HipFoot, None) {
        feet = hip_feet(h, &studs, size);
    }
    feet.extend(valley_feet(h));
    let mut shoes = posts;
    shoes.extend(feet.iter().map(|f| f.0));
    // Where the studs stand along each wall, from its axes.
    let rows_of = |s: &Side| -> Vec<f64> {
        let k = usize::from(!s.along_x);
        // Two of a steel rafter stand across the wall.
        let own = studs.iter().filter(|q| {
            let here = (q[1 - k] - s.pos).abs() < ACROSS_MM;
            let here = here && (h.whole() || q[k] > s.lo - 1.0 && q[k] < s.hi + 1.0);
            here && !shoes.iter().any(|c| far(*c, **q) < SHOE_MM)
        });
        let mut at: Vec<f64> = own.map(|q| q[k]).collect();
        if !at.is_empty() {
            at.extend([s.lo, s.hi]);
        }
        at
    };
    in_corners(h, &rows_of, &[], p, &mut taken);
    along_beams(&rows, p, &mut taken);
    for (m, part) in h.members() {
        match part.kind {
            PartKind::Plate => {
                p.path(&outline(m, &part.made), true, layer(part), Ink::Seen);
                mark(p, &mut taken, (m, part), 14.0, mid);
            }
            PartKind::Girder => {
                p.path(&outline(m, &part.made), true, layer(part), Ink::Seen);
                mark(p, &mut taken, (m, part), 14.0, mid);
                let of = Some(PartKind::Girder);
                if let Some([long, wide]) = foot(JointKind::Beam, of) {
                    let way = Way::of(m).along;
                    for at in girder_ends(h, m) {
                        let ring = boxed(at, [wide, long], way);
                        p.path(&ring, true, "STEEL", Ink::Seen);
                    }
                }
            }
            PartKind::Post => {
                p.path(&outline(m, &part.made), true, layer(part), Ink::Seen);
                let at = flat(m.a);
                let long = p.mm(wide(&m.mark) * MARK);
                let places = [[1.8, 2.2], [3.4, 0.0], [1.8, 5.2], [5.6, 2.2]].map(|d| {
                    let [a, b] = d.map(|v| p.mm(v));
                    [
                        [a, b],
                        [-a - long, b],
                        [a, -b - p.mm(MARK)],
                        [-a - long, -b - p.mm(MARK)],
                    ]
                });
                let places = places.concat();
                let places: Vec<(P2, P2)> = places
                    .into_iter()
                    .map(|d| (plus(at, d, 1.0), [1.0, 0.0]))
                    .collect();
                if let Some((q, _)) = taken.first(&places, long, p.mm(MARK)) {
                    p.text(&m.mark, q, MARK, Stand::Left, "TEXT");
                }
                if borne.contains(&at) {
                    continue;
                }
                // Under a hip it stands askew, on a shoe of its own.
                let askew = m.turn_deg.is_some_and(|t| t % 90 != 0);
                let of = askew.then_some(PartKind::Hip);
                if let Some([long, wide]) = foot(JointKind::PostFoot, of) {
                    let along = h.beams.iter().find(|b| {
                        let (off, on) = if b.along_x {
                            (at[1], at[0])
                        } else {
                            (at[0], at[1])
                        };
                        (off - b.pos).abs() < 1.0 && on >= b.lo - 1.0 && on <= b.hi + 1.0
                    });
                    let x = along.is_none_or(|b| b.along_x);
                    let [a, b] = if x { [long, wide] } else { [wide, long] };
                    p.path(&boxed(at, [a, b], [1.0, 0.0]), true, "STEEL", Ink::Seen);
                }
            }
            _ => {}
        }
    }
    for (_, ring) in &feet {
        p.path(ring, true, "STEEL", Ink::Seen);
    }
    for s in &h.f.sets {
        let at = flat(s.at);
        match s.kind {
            // Those of a shoe are inside its plate.
            SetKind::Stud if shoes.iter().any(|q| far(*q, at) < SHOE_MM) => p.dot(at),
            SetKind::Stud => {
                p.circle(at, p.mm(0.8), "BOLT", Ink::Seen);
                for d in [[1.0, 0.0], [0.0, 1.0]] {
                    p.line(
                        plus(at, d, -p.mm(1.6)),
                        plus(at, d, p.mm(1.6)),
                        "BOLT",
                        Ink::Thin,
                    );
                }
            }
            SetKind::Plate => {
                let q = h.members().find(|(_, q)| q.kind == PartKind::Hip);
                let way = q.map_or([1.0, 0.0], |(m, _)| Way::of(m).along);
                p.path(&boxed(at, [s.size_mm; 2], way), true, "STEEL", Ink::Seen);
            }
        }
    }
    outside(h, &rows_of, p, &mut taken);
    let joints = h.f.details.iter().enumerate().filter(|(_, d)| own(d));
    let joints = joints.map(|(i, d)| Call {
        at: flat(d.at),
        out: [1.0, 1.0],
        number: &refs.numbers[i],
        sheet: &refs.sheets[i],
    });
    calls(p, &mut taken, &joints.collect::<Vec<_>>());
    for (t, at) in tables {
        t.draw(p, at);
    }
    Ok(Page {
        name: "plates".into(),
        title: w.head("plates"),
        paper: g.paper,
        format: g.format,
        corner: g.corner,
        aslant: false,
    })
}

/// Where a beam under posts ends: over the axes of the concrete beams its shoes stand on.
fn girder_ends(h: &House, m: &Member) -> [P2; 2] {
    const NEAR_MM: f64 = 200.0;
    let k = usize::from(Way::of(m).along[0].abs() < 0.5);
    [m.a, m.b].map(|p| {
        let p = flat(p);
        let own = h.beams.iter().filter(|b| {
            let across = b.along_x == (k == 1);
            across && b.lo - 1.0 <= p[1 - k] && p[1 - k] <= b.hi + 1.0
        });
        let far = own.map(|b| b.pos).filter(|v| (v - p[k]).abs() < NEAR_MM);
        let near = far.min_by(|a, b| (a - p[k]).abs().total_cmp(&(b - p[k]).abs()));
        let mut at = p;
        at[k] = near.unwrap_or(p[k]);
        at
    })
}

/// The plates under the feet of the hips, each about its studs: their middle, and its corners.
fn hip_feet(h: &House, studs: &[P2], size: P2) -> Vec<(P2, Vec<P2>)> {
    const CORNER_MM: f64 = 300.0;
    let hips = h.members().filter(|(m, q)| {
        // One that goes up from the top of a valley has none.
        let near = |c: &P2| far(*c, flat(m.a)) < CORNER_MM;
        let down = h.whole() || h.outline.iter().any(near);
        q.kind == PartKind::Hip && down && !h.f.members.iter().any(|o| o.b == m.a)
    });
    let of = |(m, _): (&Member, &Part)| {
        let way = Way::of(m).along;
        // Its middle is that of the studs on its line.
        let a = flat(m.a);
        let near = studs.iter().filter(|s| {
            let d = [s[0] - a[0], s[1] - a[1]];
            let (on, off) = (d[0] * way[0] + d[1] * way[1], d[1] * way[0] - d[0] * way[1]);
            on > 0.0 && on < 1_500.0 && off.abs() < size[1] / 2.0
        });
        let near: Vec<&P2> = near.collect();
        let n = near.len() as f64;
        let mid = near
            .iter()
            .fold([0.0; 2], |c, s| [c[0] + s[0] / n, c[1] + s[1] / n]);
        (n > 1.0).then(|| (mid, boxed(mid, size, way).to_vec()))
    };
    hips.filter_map(of).collect()
}

/// The plates under the feet of the valleys as one of them is drawn, each about the corner of
/// the walls it stands on.
fn valley_feet(h: &House) -> Vec<(P2, Vec<P2>)> {
    let of = |d: &&Detail| d.kind == JointKind::HipFoot && d.of == Some(PartKind::Valley);
    let Some(d) = h.f.details.iter().find(of) else {
        return Vec::new();
    };
    let Some(base) = d.things.iter().find(|t| t.what == What::Base) else {
        return Vec::new();
    };
    let feet = h
        .members()
        .filter(|(m, q)| q.kind == PartKind::Valley && !h.f.members.iter().any(|o| o.b == m.a));
    let feet: Vec<&Member> = feet.map(|x| x.0).collect();
    // From its lower end to the corner, along it.
    let far = feet.iter().map(|m| {
        let (w, at) = (Way::of(m), flat(d.at));
        let e = [at[0] - w.a[0], at[1] - w.a[1]];
        let (on, off) = (
            e[0] * w.along[0] + e[1] * w.along[1],
            e[1] * w.along[0] - e[0] * w.along[1],
        );
        (off.abs() < 5.0 && on > 0.0 && on < w.long).then_some(on)
    });
    let Some(far) = far.flatten().next() else {
        return Vec::new();
    };
    let one = |m: &&Member| {
        let w = Way::of(m);
        let at = [w.a[0] + w.along[0] * far, w.a[1] + w.along[1] * far];
        let aside = [-w.along[1], w.along[0]];
        let on = |p: &[f64; 3]| plus(plus(at, w.along, p[0]), aside, p[1]);
        (at, base.face.iter().map(on).collect())
    };
    feet.iter().map(one).collect()
}

/// A rectangle about its middle, its longer side along `way`.
fn boxed(at: P2, [long, wide]: P2, way: P2) -> [P2; 4] {
    let up = [-way[1], way[0]];
    let on = |x: f64, y: f64| plus(plus(at, way, x * long / 2.0), up, y * wide / 2.0);
    [on(-1.0, -1.0), on(1.0, -1.0), on(1.0, 1.0), on(-1.0, 1.0)]
}

/// All that stands in the concrete before it is poured.
fn sets(h: &House) -> Table {
    let w = words();
    let heads = [
        (w.column("thing"), 78.0, false),
        (w.column("count"), 14.0, true),
    ];
    let mut t = Table::new(w.head("sets"), &heads);
    t.rows = super::buy::sets(h.f);
    t.fitted()
}
