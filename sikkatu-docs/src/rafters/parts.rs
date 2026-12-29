// SPDX-License-Identifier: AGPL-3.0-or-later
//! The members of a roof as they are cut: each kind of them flat on the bench with its length,
//! the angles of its ends and the places of its level cuts; and a table with the same of every
//! mark.

use core::f64::consts::PI;

use sikkatu_model::lang::num;
use sikkatu_model::rafters::{bodies, End, JointKind, Made, Member, Part, PartKind, Way};
use sikkatu_model::solid::{Solid, P3};

use super::house::{side, House};
use super::table::Table;
use super::words::{mm, words};
use super::{lowered, Page};
use crate::paper::{sheets, wide, Ink, Paper, Stand, P2};
use crate::view::{look, Eye};

/// The members on the bench are so many times as small as they are.
const SCALES: [f64; 2] = [25.0, 50.0];

/// How a member is cut: the angles of its ends from square, degrees; how far from its lower
/// end along its underside each level cut begins, how long and how deep it is; of a hip cut up
/// from below beyond the wall, how far from its lower end along it that part of it begins, and
/// how deep it stays there.
pub struct Shape {
    slope: f64,
    ends: [f64; 2],
    pub seats: Vec<[f64; 3]>,
    tail: Option<[f64; 2]>,
}

fn degrees(v: f64) -> f64 {
    v * 180.0 / PI
}

impl Shape {
    /// Where the lower corner of its lower end is.
    fn low(&self) -> f64 {
        self.tail.map_or(0.0, |t| t[0])
    }

    /// Where the cut of a seat begins on the lower edge: that of the first one of a hip cut up
    /// from below beyond the wall higher up, and so farther along, on the edge that is left.
    fn begins(&self, seat: usize) -> f64 {
        let at = self.seats[seat][0];
        if seat == 0 {
            at + self.low()
        } else {
            at
        }
    }

    /// Where it comes back to the underside: so much farther along the slope as it is long.
    fn back(&self, seat: usize) -> f64 {
        let [at, long, _] = self.seats[seat];
        at + long / libm::cos(self.slope * PI / 180.0)
    }
}

pub fn shape(m: &Member, made: &Made) -> Shape {
    let w = Way::of(m);
    let steep = w.steep();
    let slope = degrees(libm::atan2(w.tan, 1.0));
    if w.long < 1.0 {
        // A post under a hip has a slanted head.
        let lean = m.lean_mm.map_or(0.0, |l| l[1] as f64);
        let head = degrees(libm::atan2(lean, made.h_mm));
        return Shape {
            slope: 90.0,
            ends: [0.0, head],
            seats: Vec::new(),
            tail: None,
        };
    }
    let lean = m.lean_mm.unwrap_or_default().map(|v| v as f64);
    let high = made.h_mm * steep;
    // From the lower corner of an end to its upper one, against square to the member.
    let of = |out: f64| {
        let (x, z) = (out, high + out * w.tan);
        let square = [-w.tan / steep, 1.0 / steep];
        let cross = square[0] * z - square[1] * x;
        degrees(libm::atan2(cross, square[0] * x + square[1] * z)).abs()
    };
    let seats = m.seats.iter().map(|s| {
        let x = s.at_mm as f64;
        let up = s.z_mm as f64 - w.a[2] - x * w.tan;
        let long = if w.tan > 0.0 {
            (s.long_mm as f64).min(up / w.tan)
        } else {
            s.long_mm as f64
        };
        [x * steep, long.max(0.0), up / steep]
    });
    Shape {
        slope,
        ends: [of(-lean[0]), of(lean[1])],
        seats: seats.filter(|s| s[1] > 1.0).collect(),
        // Its end is upright: higher up it begins farther along.
        tail: m.tail_mm.map(|[_, up]| {
            let up = up as f64 / steep;
            [up * w.tan, made.h_mm - up]
        }),
    }
}

/// How many members of a mark go on farther at their upper end on the left, and on the right.
fn hands(h: &House, mark: &str) -> [usize; 2] {
    let of = |e: End| {
        let own = h.f.members.iter().filter(|m| m.mark == mark);
        own.filter(|m| m.ends.contains(&e)).count()
    };
    [of(End::Left), of(End::Right)]
}

/// One of the mark, with the angles of its cuts in words.
fn first<'a>(h: &House<'a>, part: &Part) -> Option<&'a Member> {
    h.f.members.iter().find(|m| m.mark == part.mark)
}

/// The table of all marks.
fn table(h: &House) -> Table {
    let w = words();
    let deg = |v: f64| if v < 0.05 { "0".into() } else { num(v) };
    let mut rows = Vec::new();
    for part in h.f.parts.iter().filter(|p| p.kind != PartKind::Batten) {
        let Some(m) = first(h, part) else { continue };
        let s = shape(m, &part.made);
        // From the corner of the lower end there is; three numbers stay in one line.
        let row = |all: &[f64]| {
            let all: Vec<String> = all.iter().map(|v| v.round().to_string()).collect();
            all.join("\u{a0}/\u{a0}")
        };
        let seats = s.seats.iter().enumerate();
        let seats = seats.map(|(i, [_, long, deep])| row(&[s.begins(i) - s.low(), *long, *deep]));
        let seats: Vec<String> = seats.collect();
        let [left, right] = hands(h, &part.mark);
        let cheek = if m.ends.contains(&End::Point) {
            w.head("point")
        } else {
            let cut = (left + right > 0).then(|| format!("{left} / {right}"));
            let tip = m.tip_mm.map(|n| w.cut("tip", &[("n", n.to_string())]));
            cut.into_iter().chain(tip).collect::<Vec<_>>().join("; ")
        };
        let sloped = part.kind != PartKind::Post && s.slope > 0.05;
        // The upper corners of a beam under the battens over a wall.
        let over = m
            .over_mm
            .unwrap_or_default()
            .into_iter()
            .filter(|o| o[0] > 0);
        let over = over.map(|[long, deep]| {
            let sizes = [("long", long.to_string()), ("deep", deep.to_string())];
            w.cut("over", &sizes)
        });
        let mut over: Vec<String> = over.collect();
        over.dedup();
        // What is cut square at both ends stands in the schedule alone.
        if !sloped && s.ends[1] < 0.05 && over.is_empty() {
            continue;
        }
        rows.push(vec![
            part.mark.clone(),
            w.made(&part.made),
            part.length_mm.to_string(),
            part.count.to_string(),
            if sloped { deg(s.slope) } else { String::new() },
            deg(s.ends[0]),
            deg(s.ends[1]),
            seats.into_iter().chain(over).collect::<Vec<_>>().join("; "),
            match s.tail {
                Some([from, deep]) if !s.seats.is_empty() => row(&[s.begins(0) - from, deep]),
                _ => String::new(),
            },
            cheek,
            part.splices_mm
                .iter()
                .map(i64::to_string)
                .collect::<Vec<_>>()
                .join(" / "),
        ]);
    }
    let columns = [
        ("mark", 14.0, false),
        ("section", 42.0, false),
        ("length", 16.0, true),
        ("count", 11.0, true),
        ("slope", 16.0, true),
        ("low", 16.0, true),
        ("up", 16.0, true),
        ("seats", 62.0, false),
        ("tail", 44.0, false),
        ("cheek", 62.0, false),
        ("splice", 26.0, false),
    ];
    let columns = columns.map(|(k, wide, number)| (w.column(k), wide, number));
    let mut t = Table::new(w.head("parts"), &columns);
    t.rows = rows;
    t.trimmed()
}

/// A member on the bench: its body with the underside level, its lower end at nought.
struct Bench {
    solids: Vec<Solid>,
    made: Made,
    shape: Shape,
    /// Where its pieces meet, from its lower end.
    splices: Vec<f64>,
    /// The two views and their corners.
    title: String,
    reach: [f64; 4],
    ends: [End; 2],
    /// How long and how deep the upper corner is cut off at each end.
    over: [[f64; 2]; 2],
}

/// A member laid on the bench.
fn bench(m: &Member, made: &Made, splices: Vec<f64>, title: String) -> Bench {
    let way = Way::of(m);
    let steep = way.steep();
    // Along the member, to its left, and up from its underside.
    let flat = |p: P3| -> P3 {
        let d = [0, 1, 2].map(|k| p[k] - way.a[k]);
        let x = d[0] * way.along[0] + d[1] * way.along[1];
        let y = d[1] * way.along[0] - d[0] * way.along[1];
        [
            (x + d[2] * way.tan) / steep,
            y,
            (d[2] - x * way.tan) / steep,
        ]
    };
    let solids: Vec<Solid> = bodies(m, made).iter().map(|s| s.moved(flat)).collect();
    let all = solids.iter().flat_map(|s| s.faces.iter().flatten());
    let reach = all.fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |a, p| {
        [
            a[0].min(p[0]),
            a[1].min(p[2]),
            a[2].max(p[0]),
            a[3].max(p[2]),
        ]
    });
    Bench {
        solids,
        made: made.clone(),
        shape: shape(m, made),
        splices,
        title,
        reach,
        ends: m.ends,
        over: m.over_mm.unwrap_or_default().map(|o| o.map(|v| v as f64)),
    }
}

/// Those that differ in how they are cut, the longest of each kind.
fn kinds(h: &House) -> Vec<Bench> {
    let w = words();
    let mut told: Vec<(PartKind, [End; 2], [bool; 2], usize)> = Vec::new();
    let mut out = Vec::new();
    for part in &h.f.parts {
        let Some(m) = first(h, part) else { continue };
        let way = Way::of(m);
        if way.long < 1.0 || way.tan <= 0.0 && m.over_mm.is_none() {
            continue;
        }
        let either = |e: End| if e == End::Right { End::Left } else { e };
        let key = (
            part.kind,
            m.ends.map(either),
            m.lean_mm.unwrap_or_default().map(|l| l != 0),
            m.seats.len(),
        );
        if told.contains(&key) {
            continue;
        }
        told.push(key);
        let title = format!(
            "{} {}, {}",
            w.part(part.kind, h.f.material),
            part.mark,
            w.made(&part.made)
        );
        let splices = part.splices_mm.iter().map(|v| *v as f64).collect();
        out.push(bench(m, &part.made, splices, title));
    }
    out
}

/// Between the rows of the members on the paper: the head over one, its sizes over it and
/// under it.
const HEAD: f64 = 9.0;
const OVER: f64 = 11.0;
const UNDER: f64 = 14.0;
/// On the left of one: the angle of its end, and how wide it is.
const LEFT: f64 = 15.0;
/// From the side of a member to it seen from above.
const APART: f64 = 14.0;

impl Bench {
    /// Whether it is seen from above too: an end of it is not square there.
    fn top(&self) -> bool {
        self.ends != [End::Square; 2]
    }

    fn high(&self, k: f64) -> f64 {
        let top = if self.top() {
            APART + side(&self.made) / k + 6.0
        } else {
            0.0
        };
        HEAD + OVER + (self.reach[3] - self.reach[1]) / k + UNDER + top
    }

    fn wide(&self, k: f64) -> f64 {
        let head = wide(&self.title) * 3.5 + 2.0;
        head.max(LEFT + (self.reach[2] - self.reach[0]) / k + 14.0)
    }

    /// Draws it, its upper left corner at `at`.
    fn draw(&self, p: &mut Paper, at: P2) {
        let w = words();
        let k = p.scale;
        let [x0, z0, x1, z1] = self.reach;
        p.head(
            [at[0], at[1] - 6.0 * k],
            "",
            core::slice::from_ref(&self.title),
            "",
        );
        let zero = [at[0] - x0 + LEFT * k, at[1] - (HEAD + OVER) * k - z1];
        let on = |q: P2| [zero[0] + q[0], zero[1] + q[1]];
        // From its side.
        let eye = Eye::new([0.0; 3], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
        let layer = if self.made.t_mm.is_some() {
            "STEEL"
        } else {
            "TIMBER"
        };
        for s in &look(&self.solids, &eye, None, 0.0).strokes {
            p.line(on(s.a), on(s.b), layer, Ink::Seen);
        }
        let over = on([0.0, z1 + 6.0 * k]);
        if self.over.iter().any(|o| o[0] > 0.0) {
            // The whole of it is told under it.
            let [a, b] = self.over;
            let places = [x0, x0 + a[0], x1 - b[0], x1].map(|x| on([x, z1]));
            p.chain(&places, [1.0, 0.0], over);
            for ([long, deep], x, stand) in
                [(a, x0 + a[0], Stand::Left), (b, x1 - b[0], Stand::Right)]
            {
                if long > 0.0 {
                    let sizes = [("long", mm(long)), ("deep", mm(deep))];
                    let off = if stand == Stand::Left { k } else { -k };
                    let at = on([x + off, z1 - 3.5 * k]);
                    p.text(&w.cut("over", &sizes), at, 2.0, stand, "TEXT");
                }
            }
        } else {
            p.dim(on([x0, z1]), on([x1, z1]), [1.0, 0.0], over);
        }
        let low = on([0.0, z0 - 7.0 * k]);
        let whole = self.length_under();
        let points: Vec<P2> = self.marks().iter().map(|x| on([*x, z0])).collect();
        p.chain(&points, [1.0, 0.0], low);
        let joint = lowered(&w.joint(JointKind::Splice));
        let mut told = f64::MIN;
        for x in &self.splices {
            // The two pieces are butted there.
            let ends = [[*x, z0 - 1.5 * k], [*x, z1 + 1.5 * k]].map(on);
            p.line(ends[0], ends[1], layer, Ink::Cut);
            // Two that are near each other are told once.
            let long = (wide(&joint) * 2.0 + 1.0) * k;
            if x - told >= long {
                told = *x;
                let at = on([*x, z1 + 2.0 * k]);
                p.text(&joint, at, 2.0, Stand::Middle, "TEXT");
            }
        }
        if let (Some([from, deep]), Some(seat)) = (self.shape.tail, self.shape.seats.first()) {
            // How deep the part beyond the wall is, on it.
            let x = (from + seat[0]) / 2.0;
            p.dim(on([x, z1 - deep]), on([x, z1]), [0.0, 1.0], on([x, 0.0]));
        }
        // Over each level cut: how long and how deep it is, clear of the upper end, of the upright
        // cut where the tail of a hip begins and of the numbers there; over each other where two
        // cuts are near.
        let mut there = p.numbers(&points, [1.0, 0.0], low, false);
        let tan = libm::tan(self.shape.slope * PI / 180.0);
        for (i, [s, long, deep]) in self.shape.seats.iter().enumerate() {
            let text = format!("{}\u{d7}{}", long.round(), deep.round());
            let half = wide(&text) * k;
            let mut x = (s + long / 2.0).min(whole - half - 0.5 * k);
            if i == 0 && self.shape.tail.is_some() {
                x = x.max(s + (deep + 3.0 * k) * tan + half + 0.5 * k);
            }
            let up = |n: i32| z0 + deep + (1.0 + 0.5 * f64::from(n)) * k;
            let own = |n: i32| {
                let (a, b) = (on([x - half, up(n)]), on([x + half, up(n) + 2.0 * k]));
                [a[0], a[1], b[0], b[1]]
            };
            let apart = |n: &i32| {
                let b = own(*n);
                let off =
                    |t: &[f64; 4]| t[2] <= b[0] || b[2] <= t[0] || t[3] <= b[1] || b[3] <= t[1];
                there.iter().all(off)
            };
            let n = (0..30).find(apart).unwrap_or(0);
            there.push(own(n));
            p.text(&text, on([x, up(n)]), 2.0, Stand::Middle, "TEXT");
        }
        // The angles of the ends, and how deep the cuts are.
        let deg = |v: f64| format!("{}\u{b0}", num(v));
        let [lo, hi] = self.shape.ends;
        let mid = (z0 + z1) / 2.0;
        p.text(
            &deg(lo),
            on([x0 - 1.5 * k, mid - 1.2 * k]),
            2.5,
            Stand::Right,
            "TEXT",
        );
        p.text(
            &deg(hi),
            on([x1 + 1.5 * k, mid - 1.2 * k]),
            2.5,
            Stand::Left,
            "TEXT",
        );
        if self.top() {
            let down = zero[1] + z0 - (UNDER - 2.0 + APART) * k - side(&self.made) / 2.0;
            let on = |q: P2| [zero[0] + q[0], down + q[1]];
            let eye = Eye::new([0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
            let seen = look(&self.solids, &eye, None, 0.0);
            for s in &seen.strokes {
                p.line(on(s.a), on(s.b), layer, Ink::Seen);
            }
            let half = side(&self.made) / 2.0;
            p.dim(
                on([x0, -half]),
                on([x0, half]),
                [0.0, 1.0],
                on([x0 - 6.0 * k, 0.0]),
            );
            // Along the upright line on its side the saw is tilted; what is seen here is not that.
            let [low, up] = self.ends.map(|e| e != End::Square);
            let saw = w.head("saw");
            // Under a short one they have no room beside each other; that of the upper end stands
            // beside it where the whole is shorter than one of them.
            let long = wide(&saw) * 2.5 * k;
            let under = if low && up && x1 - x0 < 2.0 * long + k {
                3.6
            } else {
                0.0
            };
            if low {
                let at = on([x0, -half - 4.0 * k]);
                p.text(&saw, at, 2.5, Stand::Left, "TEXT");
            }
            if up && x1 - x0 < long {
                p.text(&saw, on([x1 + 1.5 * k, -1.2 * k]), 2.5, Stand::Left, "TEXT");
            } else if up {
                let at = on([x1, -half - (4.0 + under) * k]);
                p.text(&saw, at, 2.5, Stand::Right, "TEXT");
            }
        }
    }

    /// The places on its lower edge that are measured: its lower corner, where the cut of each
    /// seat begins and ends, where its pieces meet, its upper corner.
    fn marks(&self) -> Vec<f64> {
        let whole = self.length_under();
        let mut out = vec![self.shape.low()];
        for i in 0..self.shape.seats.len() {
            out.extend([self.shape.begins(i), self.shape.back(i)]);
        }
        out.extend(&self.splices);
        // One that goes on to the upper end ends there.
        out.retain(|x| *x < whole - 5.0);
        out.push(whole);
        out
    }

    /// How long its underside is from the lower end to the upper one.
    fn length_under(&self) -> f64 {
        let low = self.solids.iter().flat_map(|s| s.faces.iter().flatten());
        low.filter(|p| p[2].abs() < 1.0)
            .map(|p| p[0])
            .fold(0.0, f64::max)
    }
}

/// The members on the bench, and the table under them.
pub fn pages(h: &House) -> Result<Vec<Page>, String> {
    let w = words();
    let [w_mm, t_mm] = sheets().formats_mm["A3"];
    let [l, b, r, u] = sheets().margins_mm;
    let title = sheets().title_mm[1];
    let room = [w_mm - l - r - 8.0, t_mm - b - u - title - 4.0];
    let mut out = Vec::new();
    let page = |paper: Paper, n: usize| Page {
        name: format!("parts-{n}"),
        title: w.head("parts"),
        paper,
        format: "A3",
        corner: [0.0; 2],
        aslant: false,
    };
    let all = kinds(h);
    let longest = all
        .iter()
        .map(|b| b.reach[2] - b.reach[0])
        .fold(0.0, f64::max);
    let fits = |k: &&f64| longest / **k + 24.0 <= room[0];
    let scale = *SCALES.iter().find(fits).unwrap_or(&100.0);
    let mut paper = Paper::new(scale)?;
    let at = |x: f64, y: f64| [(l + 4.0 + x) * scale, (t_mm - u - 3.0 - y) * scale];
    let (mut x, mut y, mut row) = (0.0, 0.0, 0.0f64);
    for b in &all {
        let (wide, high) = (b.wide(scale), b.high(scale));
        if x > 0.0 && x + wide > room[0] {
            (x, y, row) = (0.0, y + row + 5.0, 0.0);
        }
        if y > 0.0 && y + high > room[1] {
            out.push(page(paper, out.len() + 1));
            paper = Paper::new(scale)?;
            (y, row) = (0.0, 0.0);
        }
        b.draw(&mut paper, at(x, y));
        x += wide + 6.0;
        row = row.max(high);
    }
    y += row + 5.0;
    let mut parts = table(h).parts(room[1]).into_iter();
    // The first part of the table under the members where there is room for it.
    let first = parts.len() == 1 && parts.as_slice()[0].high() + y <= room[1];
    if first || all.is_empty() {
        if let Some(t) = parts.next() {
            t.draw(&mut paper, at(0.0, y));
        }
    }
    out.push(page(paper, out.len() + 1));
    for t in parts {
        // A table has no scale.
        let mut paper = Paper::new(1.0)?;
        t.draw(&mut paper, at(0.0, 0.0).map(|v| v / scale));
        out.push(page(paper, out.len() + 1));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sikkatu_model::rafters::Seat;

    /// A rafter 4 m long in plan at `rise` in a thousand, with a level cut 1 m from its lower
    /// end that is `long` at the most and goes `up` into it; as far as that it may be cut up from
    /// below by `tail`.
    fn rafter(rise: i64, long: i64, up: i64, tail: Option<i64>) -> Member {
        Member {
            mark: "RA1".into(),
            a: [0, 0, 3000],
            b: [4000, 0, 3000 + 4 * rise],
            ends: [End::Square; 2],
            lean_mm: None,
            seats: vec![Seat {
                at_mm: 1000,
                long_mm: long,
                z_mm: 3000 + rise + up,
            }],
            tail_mm: tail.map(|up| [1000, up]),
            over_mm: None,
            tip_mm: None,
            turn_deg: None,
            back_left: false,
        }
    }

    /// The sizes along the lower edge end at the corners of the body, whatever its slope.
    #[test]
    fn the_sizes_are_those_of_the_body() {
        let made = Made {
            n: 1,
            b_mm: 50.0,
            h_mm: 200.0,
            t_mm: None,
            flange_mm: None,
            tube: false,
            name: None,
        };
        for rise in [176, 364, 700, 1000, 1428] {
            // Out of the underside on its own, and cut off before that.
            for (long, up, tail) in [
                (600, 50, None),
                (40, 50, None),
                (150, 30, None),
                (600, 50, Some(90)),
                (600, 50, Some(20)),
            ] {
                let what = format!("{rise} {long} {up} {tail:?}");
                let m = rafter(rise, long, up, tail);
                let b = bench(&m, &made, Vec::new(), String::new());
                let corners = b.solids.iter().flat_map(|s| s.faces.iter().flatten());
                let corners: Vec<P3> = corners.copied().collect();
                // The first two are as high as the tail is cut, the others on the underside.
                let steep = f64::from(1000 * 1000 + rise as i32 * rise as i32).sqrt() / 1000.0;
                let tail = tail.unwrap_or(0) as f64 / steep;
                let marks = b.marks();
                assert_eq!(marks.len(), 4, "{what}");
                for (x, z) in marks.iter().zip([tail, tail, 0.0, 0.0]) {
                    let on = |p: &P3| (p[0] - x).abs() < 0.01 && (p[2] - z).abs() < 0.01;
                    assert!(corners.iter().any(on), "{what}: {x} is no corner");
                }
            }
        }
    }
}
