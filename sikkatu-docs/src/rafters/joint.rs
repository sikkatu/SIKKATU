// SPDX-License-Identifier: AGPL-3.0-or-later
//! A joint of the frame as a working drawing: two or three views of the same bodies, one of
//! them cut, with the sizes, the places of the bolts and what everything is, and the joint as
//! one sees it from aside.

use std::collections::BTreeMap;

use sikkatu_model::rafters::{
    batten_places, between, bodies, outlines, turned, Detail, End, Fix, Joint, JointKind, Made,
    Member, Part, PartKind, Pin, PinKind, RoofFrame, Thing, Way, What,
};
use sikkatu_model::solid::{dot, sub, Solid, P3};

use super::cuts::metres;
use super::notes::{clear, Aimed};
use super::parts::shape;
use super::words::{mm, words, Words};
use crate::paper::{
    beyond_ends, cut_box, far, lines, note_places, note_reach, number_boxes, over, plus, raised,
    raised_numbers, style, wide, Fill, Ink, Note, Paper, Taken, P2, TITLE_ROW,
};
use crate::view::{look, Eye, Seen, Stroke};

/// Between a view and the first row of its sizes, and from row to row; between two views; from
/// a view to its notes. Millimetres of paper.
const FIRST: f64 = 9.0;
const ROW: f64 = 7.5;
const APART: f64 = 14.0;
const UNDER: f64 = 5.0;
const TO_NOTES: f64 = 10.0;
/// So much higher than a number at its usual place the first row of those stands that have no
/// room there: between a view and its sizes, or between two rows of them, there is room for it.
const ROW_MM: f64 = 3.5;
/// Over a drawing for its head.
const HEAD: f64 = 12.0;
/// The letters of the names of the views.
const NAME_MM: f64 = 2.5;

/// How many times as small as it is a joint is drawn: one of the first two of these, or the first
/// other one at which it has room on a sheet. One of small parts welded together is drawn larger,
/// however many sheets that takes.
const SCALES: [f64; 4] = [10.0, 15.0, 20.0, 25.0];
const LARGE: [f64; 4] = [5.0, 5.0, 10.0, 15.0];

const X: P3 = [1.0, 0.0, 0.0];
const Y: P3 = [0.0, 1.0, 0.0];
const Z: P3 = [0.0, 0.0, 1.0];

/// What a body is.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Of {
    Member(PartKind, usize),
    Thing(What, usize),
    Batten,
}

struct Body {
    solid: Solid,
    of: Of,
    /// Where it is broken off: a point of the plane, and the way out of the body.
    ends: Vec<[P3; 2]>,
}

/// Where a row of sizes stands by the view.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Side {
    Below,
    Left,
    Above,
    Right,
}

/// Sizes in a row: at a side of the view, or along a way beside a point of the drawing, that
/// the third one tells, on the side of it the fourth one looks to.
enum Sizes {
    Row(Side, usize, Vec<P3>),
    Along(Vec<P3>, P3, P3, P3),
}

struct View {
    eye: Eye,
    /// As the eye reckons: how near to it the plane is.
    cut: Option<f64>,
    sizes: Vec<Sizes>,
    /// Which of the views before it has the line of this cut.
    marked: Option<usize>,
    /// Without the members: what stands on the concrete.
    bare: bool,
    /// With what lies on the rafters.
    laid: bool,
    /// What it is called where it is not a cut, and the mark of what it is of.
    name: &'static str,
    of: String,
    /// A picture has no sizes: it is smaller than the drawings beside it.
    small: f64,
    /// The axis of a wall, or that of the member.
    axes: Vec<[P3; 2]>,
    /// An edge that others hide and that sizes go from.
    hidden: Vec<[P3; 2]>,
}

impl View {
    fn new(eye: Eye, cut: Option<f64>) -> View {
        View {
            eye,
            cut,
            sizes: Vec::new(),
            marked: None,
            bare: false,
            laid: false,
            name: "",
            of: String::new(),
            small: 1.0,
            axes: Vec::new(),
            hidden: Vec::new(),
        }
    }

    /// From the side of small Y: along X to the right, up.
    fn side(cut: Option<f64>) -> View {
        View::new(Eye::new([0.0; 3], X, Z), cut.map(|y| -y))
    }

    /// The same from the side of large Y: along X to the left, the plane at `y`.
    fn far_side(y: f64) -> View {
        View::new(Eye::new([0.0; 3], [-1.0, 0.0, 0.0], Z), Some(y))
    }

    /// Along X from its beginning, the plane at `x`.
    fn along(x: f64) -> View {
        let mut v = View::new(Eye::new([0.0; 3], [0.0, -1.0, 0.0], Z), Some(-x));
        v.marked = Some(0);
        v
    }

    /// Back along X, the plane at `x`.
    fn back(x: f64) -> View {
        let mut v = View::new(Eye::new([0.0; 3], Y, Z), Some(x));
        v.marked = Some(0);
        v
    }

    /// From above, the plane at the height `z`.
    fn top(z: Option<f64>) -> View {
        View::new(Eye::new([0.0; 3], X, Y), z)
    }

    fn row(mut self, side: Side, n: usize, points: Vec<P3>) -> View {
        self.sizes.push(Sizes::Row(side, n, points));
        self
    }

    fn sized(mut self, points: Vec<P3>, way: P3, from: P3, out: P3) -> View {
        self.sizes.push(Sizes::Along(points, way, from, out));
        self
    }

    fn marks(mut self, on: usize) -> View {
        self.marked = Some(on);
        self
    }

    fn axis(mut self, a: P3, b: P3) -> View {
        self.axes.push([a, b]);
        self
    }

    fn title(&self) -> String {
        let name = words().head(self.name);
        if self.of.is_empty() {
            name
        } else {
            format!("{name}: {}", self.of)
        }
    }
}

/// A word on a view: along what it is of, or on a shelf beside that.
#[derive(Clone)]
struct Word {
    text: String,
    at: P2,
    read: P2,
    /// Of a shelf: what it points at, where it begins there, and how long it is.
    shelf: Option<(P2, P2, f64)>,
}

/// The words on a view and its notes, those that take the place of words with no room on it too.
type Told = (Vec<Word>, Vec<Note>);

/// A row of sizes on the paper: its points, its way and a point of its line.
type Row = (Vec<P2>, P2, P2);

/// A view as it is seen, with its corners and the notes beside it.
struct Shown {
    view: View,
    seen: Seen,
    lo: P2,
    hi: P2,
    /// Its notes at any scale, and those with the words at the one it is arranged for.
    aims: Vec<Aimed>,
    notes: Vec<Note>,
    words: Vec<Word>,
    /// Another view is cut through it: its marks stand between it and its sizes; at a slant they
    /// go farther over it.
    crossed: bool,
    aslant: bool,
    /// Where its zero stands from the lower left corner of the drawing.
    at: P2,
}

impl Shown {
    /// How many rows of sizes there are on a side.
    fn rows(&self, side: Side) -> usize {
        let of = |s: &Sizes| match s {
            Sizes::Row(a, n, _) if *a == side => n + 1,
            _ => 0,
        };
        self.view.sizes.iter().map(of).max().unwrap_or(0)
    }

    /// From the view to a row of sizes. Under a view and on its right the numbers over a line
    /// go towards it, on the other sides away from it: one row of them has room before the next
    /// line.
    fn row_at(&self, side: Side, n: usize, k: f64) -> f64 {
        let more = |i: usize| {
            let own = |s: &Sizes| match s {
                Sizes::Row(a, j, points) if *a == side && *j == i => {
                    self.raised(side, points, k) - ROW_MM
                }
                _ => 0.0,
            };
            self.view.sizes.iter().map(own).fold(0.0, f64::max)
        };
        let rows = match side {
            Side::Below | Side::Right => 0..n + 1,
            Side::Left | Side::Above => 0..n,
        };
        let more: f64 = rows.map(more).sum();
        FIRST + if self.crossed { 5.0 } else { 0.0 } + ROW * n as f64 + more
    }

    /// How much farther than usual the numbers of a row go.
    fn raised(&self, side: Side, points: &[P3], k: f64) -> f64 {
        let c = usize::from(matches!(side, Side::Left | Side::Right));
        let at = in_turn(points.iter().map(|p| self.view.eye.flat(*p)[c]));
        let long: Vec<f64> = at.windows(2).map(|w| w[1] - w[0]).collect();
        raised(&long, k)
    }

    fn beside(&self, side: Side, k: f64) -> f64 {
        let n = match self.rows(side) {
            0 if self.aslant && side == Side::Above => return 13.0,
            0 if self.crossed => return 8.0,
            0 => return 2.0,
            n => n,
        };
        // On the left and over a view the numbers go away from it, some of them farther.
        let away = |s: &Sizes| match s {
            Sizes::Row(a, i, points) if *a == side && i + 1 == n => self.raised(side, points, k),
            _ => 0.0,
        };
        let out = matches!(side, Side::Left | Side::Above);
        let more = self.view.sizes.iter().map(away).fold(0.0, f64::max);
        self.row_at(side, n - 1, k) + 4.0 + if out { more } else { 0.0 }
    }

    fn noted(&self) -> f64 {
        let lines = self
            .notes
            .iter()
            .flat_map(|n| n.over.lines().chain(n.under.lines()));
        match lines.map(wide).fold(0.0, f64::max) {
            w if w > 0.0 => TO_NOTES + w * 2.5 + 2.0,
            _ => 0.0,
        }
    }

    /// Where the lines over the words of its notes begin, at the scale 1:`k`.
    fn column(&self, k: f64) -> f64 {
        self.reach(k)[1][0] + (self.beside(Side::Right, k) + TO_NOTES) * k
    }

    /// The corners of all that is drawn at the scale 1:`k`: rows of sizes at a slant go beyond
    /// the view itself, and so do the numbers beside the ends of the others.
    fn reach(&self, k: f64) -> [P2; 2] {
        // The numbers over such a row, and those beside its ends.
        const OVER: f64 = 5.0;
        const ENDS: f64 = 7.0;
        let (mut lo, mut hi) = (self.lo, self.hi);
        if !self.view.name.is_empty() {
            // Its name stands over its middle.
            let half = wide(&self.view.title()) * NAME_MM / 2.0 * k;
            let mid = (self.lo[0] + self.hi[0]) / 2.0;
            (lo[0], hi[0]) = (lo[0].min(mid - half), hi[0].max(mid + half));
        }
        for s in &self.view.sizes {
            let (points, way, from, out) = match s {
                Sizes::Along(points, way, from, out) => (points, way, from, out),
                Sizes::Row(side, _, points) => {
                    let c = usize::from(matches!(side, Side::Left | Side::Right));
                    let at = in_turn(points.iter().map(|p| self.view.eye.flat(*p)[c]));
                    let long: Vec<f64> = at.windows(2).map(|w| w[1] - w[0]).collect();
                    let [before, after] = beyond_ends(&long, k);
                    if let (Some(a), Some(b)) = (at.first(), at.last()) {
                        lo[c] = lo[c].min(a - before * k);
                        hi[c] = hi[c].max(b + after * k);
                    }
                    continue;
                }
            };
            let far = OVER + self.away(points, way, out, k).max(0.0);
            let (line, way, out) = self.slant(points, from, way, out, k);
            for p in points {
                let p = self.view.eye.flat(*p);
                let on = (p[0] - line[0]) * way[0] + (p[1] - line[1]) * way[1];
                for (x, y) in [(-ENDS, -OVER), (ENDS, -OVER), (-ENDS, far), (ENDS, far)] {
                    let q = plus(plus(line, way, on + x * k), out, y * k);
                    for c in 0..2 {
                        lo[c] = lo[c].min(q[c]);
                        hi[c] = hi[c].max(q[c]);
                    }
                }
            }
        }
        [lo, hi]
    }

    /// A row of sizes at a slant on the paper: a point of its line, its way, and which way it
    /// stands off the drawing: so far that its numbers are clear of that.
    fn slant(&self, points: &[P3], from: &P3, way: &P3, out: &P3, k: f64) -> (P2, P2, P2) {
        let eye = &self.view.eye;
        let flat = |v: &P3| [dot(*v, eye.right), dot(*v, eye.up)];
        let more = (-self.away(points, way, out, k) - ROW_MM).max(0.0);
        let (way, out) = (flat(way), flat(out));
        (plus(eye.flat(*from), out, (FIRST + more) * k), way, out)
    }

    /// How much farther than usual the numbers of a row at a slant go: away from the drawing, or
    /// towards it, less than nothing then.
    fn away(&self, points: &[P3], way: &P3, out: &P3, k: f64) -> f64 {
        let eye = &self.view.eye;
        let flat = |v: &P3| [dot(*v, eye.right), dot(*v, eye.up)];
        let (way, out) = (flat(way), flat(out));
        let at = points.iter().map(|p| eye.flat(*p));
        let at = in_turn(at.map(|p| p[0] * way[0] + p[1] * way[1]));
        let long: Vec<f64> = at.windows(2).map(|w| w[1] - w[0]).collect();
        let up = over(way);
        raised(&long, k) * (up[0] * out[0] + up[1] * out[1]).signum()
    }

    /// Where the line of a cut that goes up and down at `x` begins: over the view or under it,
    /// clear of the rows of sizes at a slant that pass there. Its arrow and its letter go to
    /// `toward`.
    fn beyond(&self, x: f64, toward: f64, over: bool, k: f64) -> f64 {
        /// How far the letter goes along, and a row of sizes with its numbers up and down.
        const LONG: f64 = 10.0;
        const UNDER_IT: f64 = 2.0;
        const OVER_IT: f64 = 5.0;
        let mut y = if over { self.hi[1] } else { self.lo[1] };
        let mid = (self.lo[1] + self.hi[1]) / 2.0;
        for s in &self.view.sizes {
            let Sizes::Along(points, way, from, out) = s else {
                continue;
            };
            let more = self.away(points, way, out, k).max(0.0);
            let (line, way, _) = self.slant(points, from, way, out, k);
            if way[0].abs() < 0.3 {
                continue;
            }
            let on = points.iter().map(|q| {
                let q = self.view.eye.flat(*q);
                line[0] + ((q[0] - line[0]) * way[0] + (q[1] - line[1]) * way[1]) * way[0]
            });
            let (a, b) = on.fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(v), b.max(v)));
            // As far as its numbers go.
            let (a, b) = (a - 6.0 * k, b + 6.0 * k);
            let own = [x - toward * k, x + toward * LONG * k];
            if own[0].max(own[1]) < a || own[0].min(own[1]) > b {
                continue;
            }
            for x in own.map(|x| x.clamp(a, b)) {
                let row = line[1] + (x - line[0]) * way[1] / way[0];
                if over && row > mid {
                    y = y.max(row + (OVER_IT + more) * k);
                }
                if !over && row < mid {
                    y = y.min(row - UNDER_IT * k);
                }
            }
        }
        y
    }

    fn wide(&self, k: f64) -> f64 {
        let [lo, hi] = self.reach(k);
        (hi[0] - lo[0]) / k
            + self.beside(Side::Left, k)
            + self.beside(Side::Right, k)
            + self.noted()
    }

    /// Over its zero and under it, without its notes.
    fn drawn(&self, k: f64) -> P2 {
        // The name of a cut stands over it.
        let named = self.view.marked.is_some() || !self.view.name.is_empty();
        let name = if named { 7.0 } else { 0.0 };
        let [lo, hi] = self.reach(k);
        [
            hi[1] / k + self.beside(Side::Above, k) + name,
            -lo[1] / k + self.beside(Side::Below, k),
        ]
    }

    /// Its notes over its zero and under it.
    fn told(&self, k: f64) -> P2 {
        let [up, down] = note_reach(&self.notes, k).unwrap_or([0.0; 2]);
        [up / k, -down / k]
    }

    /// Over its zero and under it with its notes.
    fn tall(&self, k: f64) -> P2 {
        let ([up, down], [over, under]) = (self.drawn(k), self.told(k));
        [up.max(over), down.max(under)]
    }
}

/// The drawing of a joint.
pub struct Drawing<'a> {
    d: &'a Detail,
    joint: Option<&'a Joint>,
    frame: &'a RoofFrame,
    /// How high the concrete beams are, each as it is told in the house.
    tops: Vec<f64>,
    bodies: Vec<Body>,
    shown: Vec<Shown>,
    /// The marks the notes tell.
    marks: Vec<String>,
    /// What stands on each of the views, by the scale.
    words: BTreeMap<i64, Vec<Told>>,
    /// How wide and how high it is, millimetres of paper.
    pub size: P2,
    /// What of that is not empty, from the upper left corner: its name, its views and their
    /// notes.
    pub parts: Vec<[f64; 4]>,
    /// Its name in as many lines as that width needs.
    title: Vec<String>,
}

/// The places of a row of sizes one after another, each once.
fn in_turn(at: impl Iterator<Item = f64>) -> Vec<f64> {
    let mut at: Vec<f64> = at.collect();
    at.sort_by(f64::total_cmp);
    at.dedup_by(|a, b| (*a - *b).abs() < 0.5);
    at
}

fn scaled(p: P3, by: f64) -> P3 {
    p.map(|v| v * by)
}

fn point(x: f64, y: f64, z: f64) -> P3 {
    [x, y, z]
}

/// Before a mark among the keys of what is told.
const MARK: &str = "mark ";

/// A note in lines that are not too long.
fn note(at: P2, text: [String; 2]) -> Note {
    let [over, under] = text.map(|t| {
        let rows: Vec<String> = t.lines().flat_map(|l| lines(l, NOTE_WIDE)).collect();
        rows.join("\n")
    });
    Note {
        at,
        up: 0.0,
        over,
        under,
    }
}

/// A note that points at the first of these places and may point at the others.
fn aimed(mut at: Vec<P2>, text: [String; 2]) -> Option<Aimed> {
    if at.is_empty() {
        return None;
    }
    let first = at.remove(0);
    Some(Aimed {
        note: note(first, text),
        others: at,
    })
}

/// Places on the paper from the right one on.
fn from_right(mut at: Vec<P2>) -> Vec<P2> {
    at.sort_by(|a, b| b[0].total_cmp(&a[0]).then(b[1].total_cmp(&a[1])));
    at
}

/// The words of the angles that hold these two on each other, so many of them.
fn angles_told(w: &Words, held: &[Fix], two: [String; 2], count: usize) -> [String; 2] {
    let [one, two] = two.map(|t| t.to_lowercase());
    let of = held.iter().find_map(|f| match *f {
        Fix::Angles {
            n,
            leg_mm,
            wide_mm,
            t_mm,
            nails,
            d_mm,
            l_mm,
            deg,
        } => Some(w.told(
            if deg == 90 { "angle" } else { "angle_wide" },
            &[
                ("one", one.clone()),
                ("two", two.clone()),
                ("n", count.max(n as usize).to_string()),
                ("leg", mm(leg_mm)),
                ("wide", mm(wide_mm)),
                ("t", sikkatu_model::lang::num(t_mm)),
                ("a", nails[0].to_string()),
                ("b", nails[1].to_string()),
                ("d", mm(d_mm)),
                ("l", mm(l_mm)),
            ],
        )),
        _ => None,
    });
    of.unwrap_or_default()
}

/// The timbers a high plate on the concrete is laid of, one on another.
fn timbers(all: Vec<Solid>, kind: PartKind, made: &Made) -> Vec<Solid> {
    let stock = words().stock(kind, made);
    if stock.len() < 2 {
        return all;
    }
    let mut out = Vec::new();
    for b in &all {
        let [low, top] = span(b.faces.iter().flatten().copied(), 2);
        let mut from = low;
        for part in &stock {
            let to = (from + part.h_mm).min(top);
            let upper = b.inside([0.0, 0.0, from], [0.0, 0.0, -1.0]);
            out.push(upper.inside([0.0, 0.0, to], [0.0, 0.0, 1.0]));
            from = to;
        }
    }
    out
}

/// The two larger sizes of a plate, the longer one last; its corners may be cut off.
pub fn plate_size(t: &Thing) -> [f64; 2] {
    let along = |i: usize, j: usize| {
        let d = sub(t.face[j], t.face[i]);
        dot(d, d).sqrt()
    };
    if t.what == What::Cover && t.face.len() == 6 {
        // Cut to the bend of the member: across it, and along both halves of it.
        [along(0, 5), along(0, 1) + along(1, 2)]
    } else {
        let [a, b] = extent(&t.face);
        let mut all = vec![a, b, dot(t.by, t.by).sqrt()];
        all.sort_by(f64::total_cmp);
        // Without how thick it is: some are told by their end and how far they go from it.
        let thick = t.t_mm.unwrap_or(all[0]);
        let off = |v: &f64| (v - thick).abs();
        let own = (0..3).min_by(|i, k| off(&all[*i]).total_cmp(&off(&all[*k])));
        all.remove(own.unwrap_or(0));
        [all[0], all[1]]
    }
}

/// A short angle by its upright leg: how wide its legs are, and how long it is.
pub fn cleat_size(t: &Thing) -> [f64; 2] {
    [dot(t.by, t.by).sqrt(), extent(&t.face)[1]]
}

/// How many plates of each size there are among these: how thick, how wide and how long.
pub fn by_size<'t>(all: impl Iterator<Item = &'t Thing>) -> BTreeMap<[i64; 3], u32> {
    let mut by = BTreeMap::new();
    for t in all {
        let [wide, long] = plate_size(t).map(|v| v.round() as i64);
        let thick = t.t_mm.unwrap_or(0.0).round() as i64;
        *by.entry([thick, wide, long]).or_default() += 1;
    }
    by
}

/// How wide and how long a plate is: across its longest edge, and along it.
fn extent(face: &[P3]) -> [f64; 2] {
    let next = |i: usize| face[(i + 1) % face.len()];
    let long = |d: P3| dot(d, d).sqrt();
    let edges = (0..face.len()).map(|i| sub(next(i), face[i]));
    let Some(edge) = edges.max_by(|a, b| long(*a).total_cmp(&long(*b))) else {
        return [0.0; 2];
    };
    let way = edge.map(|v| v / long(edge).max(1e-9));
    let along = face.iter().map(|p| dot(sub(*p, face[0]), way));
    // Out of the line through the first corner: all on one plane.
    let out = face.iter().zip(along.clone()).map(|(p, s)| {
        let d = sub(*p, face[0]);
        [0, 1, 2].map(|k| d[k] - way[k] * s)
    });
    let most = out.clone().max_by(|a, b| long(*a).total_cmp(&long(*b)));
    let across = most.unwrap_or([0.0; 3]);
    let side = across.map(|v| v / long(across).max(1e-9));
    let wide = |all: &mut dyn Iterator<Item = f64>| {
        let [lo, hi] = all.fold([0.0f64; 2], |[a, b], v| [a.min(v), b.max(v)]);
        hi - lo
    };
    let mut both = [
        wide(&mut along.into_iter()),
        wide(&mut out.map(|d| dot(d, side))),
    ];
    both.sort_by(f64::total_cmp);
    both
}

/// How far a set of points reaches along one of the axes.
fn span(points: impl Iterator<Item = P3>, k: usize) -> [f64; 2] {
    points.fold([f64::MAX, f64::MIN], |[a, b], p| [a.min(p[k]), b.max(p[k])])
}

impl<'a> Drawing<'a> {
    pub fn new(frame: &'a RoofFrame, d: &'a Detail, tops: Vec<f64>) -> Drawing<'a> {
        let mut of = Drawing {
            d,
            joint: frame.joints.iter().find(|j| d.is_of(j)),
            frame,
            tops,
            bodies: Vec::new(),
            shown: Vec::new(),
            marks: Vec::new(),
            words: BTreeMap::new(),
            size: [0.0; 2],
            parts: Vec::new(),
            title: Vec::new(),
        };
        of.bodies = of.bodies();
        let mut told: Vec<String> = Vec::new();
        let views = of.views();
        let last = views.len();
        for (i, view) in views.into_iter().enumerate() {
            let slanted = i + 1 == last;
            let s = of.show(view, if slanted { None } else { Some(&mut told) });
            of.shown.push(s);
        }
        for i in 0..last {
            if let Some(m) = of.shown[i].view.marked {
                let n = of.shown[m].view.eye.across(of.shown[i].view.eye.toward());
                of.shown[m].crossed = true;
                of.shown[m].aslant |= n.iter().all(|v| v.abs() > 0.1);
            }
        }
        let marks = told.iter().filter_map(|k| k.strip_prefix(MARK));
        of.marks = marks.map(String::from).collect();
        of
    }

    pub fn scales(&self) -> &'static [f64; 4] {
        if self.d.things.iter().any(|t| t.what == What::Back) {
            &LARGE
        } else {
            &SCALES
        }
    }

    pub fn name(&self) -> String {
        self.named(self.d)
    }

    /// Without the marks it is of.
    pub fn brief(&self) -> String {
        self.named(&Detail {
            marks: Vec::new(),
            ..self.d.clone()
        })
    }

    fn named(&self, d: &Detail) -> String {
        let post = d.members.iter().any(|i| {
            let of = self.made(&self.frame.members[*i].mark);
            of.is_some_and(|(_, k)| k == PartKind::Post)
        });
        words().joint_name(d, self.frame.material, post)
    }

    /// Puts the views beside and under each other at the scale 1:`k`, no wider than `room`
    /// millimetres of paper: the second one on the level of the first where there is room for
    /// it, each other one where the drawing grows the least by it.
    pub fn arrange(&mut self, k: f64, room: f64) {
        let key = k as i64;
        if !self.words.contains_key(&key) {
            let words = self.words_at(k);
            self.words.insert(key, words);
        }
        for (s, (words, notes)) in self.shown.iter_mut().zip(&self.words[&key]) {
            s.words.clone_from(words);
            s.notes.clone_from(notes);
        }
        // From the upper left corner down: the box of each view, and where its zero is.
        let mut boxes: Vec<[f64; 4]> = Vec::new();
        let mut zeros: Vec<P2> = Vec::new();
        for s in &self.shown {
            let (w, [up, down]) = (s.wide(k), s.tall(k));
            let left = s.beside(Side::Left, k) - s.reach(k)[0][0] / k;
            let first = boxes.first().zip(zeros.first());
            let level = first.filter(|(b, _)| boxes.len() == 1 && b[2] + APART + w <= room);
            let (x, y) = match level {
                Some((b, zero)) => (b[2] + APART, zero[1] - up),
                None => {
                    let low = boxes.iter().map(|b| b[3] + UNDER).fold(0.0, f64::max);
                    let on = |lo: P2, hi: P2| (lo[0] == 0.0 || hi[0] <= room).then_some(());
                    free(&boxes, [w, up + down], [APART, UNDER], on).unwrap_or((0.0, low))
                }
            };
            boxes.push([x, y, x + w, y + up + down]);
            zeros.push([x + left, y + up]);
        }
        let of =
            |i: usize, f: fn(f64, f64) -> f64, from: f64| boxes.iter().map(|b| b[i]).fold(from, f);
        // The second one may stand higher than the first.
        let (top, low) = (of(1, f64::min, f64::MAX), of(3, f64::max, 0.0));
        // Beside the number in its circle.
        const NUMBER: f64 = 12.0;
        let letters = style().letters_mm.head;
        self.title = lines(&self.name(), (room - NUMBER) / letters);
        let head = self.title.iter().map(|t| wide(t)).fold(0.0, f64::max) * letters + NUMBER;
        let more = (self.title.len() - 1) as f64 * TITLE_ROW * letters;
        self.size = [of(2, f64::max, head), HEAD + more + low - top];
        let under = HEAD + more - top;
        self.parts = vec![[0.0, 0.0, head, HEAD + more]];
        for ((s, b), zero) in self.shown.iter().zip(&boxes).zip(&zeros) {
            let on = b[2] - s.noted();
            for (a, z, [up, down]) in [(b[0], on, s.drawn(k)), (on, b[2], s.told(k))] {
                if up + down > 0.0 {
                    let y = zero[1] + under;
                    self.parts.push([a, y - up, z, y + down]);
                }
            }
        }
        for (s, zero) in self.shown.iter_mut().zip(zeros) {
            s.at = [zero[0] * k, (low - zero[1]) * k];
        }
    }

    /// A point of the house in the axes of the joint.
    fn local(&self, p: P3) -> P3 {
        let [u, v] = turned(self.d.turn_deg);
        let d = sub(p, self.d.at.map(|v| v as f64));
        [d[0] * u + d[1] * v, d[1] * u - d[0] * v, d[2]]
    }

    fn made(&self, mark: &str) -> Option<(&'a Made, PartKind)> {
        let of = self.frame.parts.iter().find(|p| p.mark == mark)?;
        Some((&of.made, of.kind))
    }

    /// Everything there is, broken off where the joint ends.
    fn bodies(&self) -> Vec<Body> {
        let mut out = Vec::new();
        // A hip that ends a rafter beside its covers would hide them, and so would the end of a
        // rafter those of a hip.
        let covered = matches!(self.d.kind, JointKind::Break | JointKind::Splice);
        let of_hip = self.d.of == Some(PartKind::Hip);
        let aside = |k: PartKind| {
            if of_hip {
                k == PartKind::Jack
            } else {
                k == PartKind::Hip
            }
        };
        let beyond = self.beyond_battens();
        for i in &self.d.members {
            let m = &self.frame.members[*i];
            let Some((made, kind)) = self.made(&m.mark) else {
                continue;
            };
            if covered && aside(kind) || self.apart(m, kind) {
                continue;
            }
            let w = Way::of(m);
            let [u, v] = turned(self.d.turn_deg);
            let way = [
                w.along[0] * u + w.along[1] * v,
                w.along[1] * u - w.along[0] * v,
            ];
            let way = if w.long > 0.0 { Some(way) } else { None };
            let from = self.local(w.a);
            for b in timbers(bodies(m, made), kind, made) {
                let (b, of) = (b.moved(|p| self.local(p)), Of::Member(kind, *i));
                if let Some(ends) = beyond {
                    out.extend(self.within(b, of, &ends));
                } else {
                    out.extend(self.broken(b, of, from, way));
                }
            }
            let own = matches!(kind, PartKind::Rafter | PartKind::Jack);
            if own && matches!(self.d.kind, JointKind::Eaves | JointKind::Ridge) {
                out.extend(self.battens(m, made));
            }
        }
        for (i, t) in self.d.things.iter().enumerate() {
            let body = self.body_of(t);
            if t.what == What::Board && t.t_mm.is_none() {
                // A piece of a member that goes on.
                let from = t.face[0];
                out.extend(self.broken(body, Of::Thing(t.what, i), from, Some([1.0, 0.0])));
                continue;
            }
            if t.what == What::Batten {
                // They go on over the rafters, and the board on their ends along the roof.
                out.extend(self.broken(body, Of::Batten, t.face[0], Some([1.0, 0.0])));
                continue;
            }
            if let (What::Barge, Some(ends)) = (t.what, beyond) {
                out.extend(self.within(body, Of::Thing(t.what, i), &ends));
                continue;
            }
            if t.what == What::Bent {
                // Those on a short ridge go on to the hips at its other end.
                let ahead = self.d.reach_mm[1] as f64;
                let plane = [[ahead, 0.0, 0.0], [1.0, 0.0, 0.0]];
                out.extend(self.within(body, Of::Thing(t.what, i), &[plane]));
                continue;
            }
            if t.what != What::Concrete {
                out.push(Body {
                    solid: body,
                    of: Of::Thing(t.what, i),
                    ends: Vec::new(),
                });
                continue;
            }
            out.extend(self.broken_concrete(body, Of::Thing(t.what, i)));
        }
        out
    }

    /// Where the rafters of a gable and the board along its edge are broken off: square to the
    /// slope, a little beyond the battens there are.
    fn beyond_battens(&self) -> Option<[[P3; 2]; 2]> {
        const BEYOND_MM: f64 = 90.0;
        if self.d.kind != JointKind::Batten {
            return None;
        }
        let (rises, tan) = self.slope();
        let steep = (1.0 + tan * tan).sqrt();
        let along = [0.0, rises / steep, tan / steep];
        let rows = self
            .things(What::Batten)
            .chain(self.things(What::Lookout))
            .flat_map(|t| t.1);
        let [lo, hi] = rows.fold([f64::MAX, f64::MIN], |[a, b], p| {
            let s = dot(p, along);
            [a.min(s), b.max(s)]
        });
        let end = |s: f64, k: f64| [along.map(|c| c * (s + k * BEYOND_MM)), along.map(|c| c * k)];
        (lo < hi).then(|| [end(lo, -1.0), end(hi, 1.0)])
    }

    /// Whether a member near the joint is no part of what is drawn: the next rafter would hide
    /// the covers of this one, and of a rafter that comes to a hip far from its post one would
    /// see but a piece in the air.
    fn apart(&self, m: &Member, kind: PartKind) -> bool {
        let rafter = matches!(kind, PartKind::Rafter | PartKind::Jack | PartKind::Edge);
        let [a, b] = [m.a, m.b].map(|p| self.local(p.map(|v| v as f64)));
        match self.d.kind {
            JointKind::Break | JointKind::Splice => {
                let along = (a[1] - b[1]).abs() < 2.0;
                rafter && along && a[1].abs() > 2.0
            }
            JointKind::PostTop if kind == PartKind::Jack => {
                const WHOLE_MM: f64 = 150.0;
                let [back, ahead, ..] = self.d.reach_mm.map(|v| v as f64);
                let on = |p: P3| p[0] > WHOLE_MM - back && p[0] < ahead - WHOLE_MM;
                !on(a) && !on(b)
            }
            _ => false,
        }
    }

    /// The body of a thing; the two halves of a tube are one.
    fn body_of(&self, t: &Thing) -> Solid {
        let kind = match t.what {
            What::Batten => PartKind::Batten,
            What::Lookout => PartKind::Lookout,
            What::Barge => PartKind::Barge,
            _ => return t.body(),
        };
        match self.frame.parts.iter().find(|p| p.kind == kind) {
            Some(p) if p.made.tube => {
                let far: Vec<P3> = t
                    .face
                    .iter()
                    .map(|p| [0, 1, 2].map(|k| p[k] + t.by[k]))
                    .collect();
                between(&p.made, &t.face, &far)
            }
            _ => t.body(),
        }
    }

    /// The battens over a rafter of the joint, from its lower end up.
    fn battens(&self, m: &Member, made: &Made) -> Vec<Body> {
        let Some(b) = self.frame.parts.iter().find(|p| p.kind == PartKind::Batten) else {
            return Vec::new();
        };
        let (wide, high) = (b.made.b_mm, b.made.h_mm);
        let w = Way::of(m);
        let steep = w.steep();
        let side = self.d.reach_mm[2] as f64;
        let [u, v] = turned(self.d.turn_deg);
        let forward = w.along[0] * u + w.along[1] * v;
        if forward.abs() < 0.99 || high < 1.0 {
            return Vec::new();
        }
        let long = w.long * steep;
        let step = self.frame.batten_step_mm as f64;
        let at = batten_places(long, step, wide);
        let from = self.local(w.a);
        let one = |(s, ring): (f64, Vec<[f64; 2]>)| {
            // Along the rafter and across it, from its lower end.
            let on = |x: f64, z: f64, y: f64| {
                let flat = (x - z * w.tan) / steep;
                let up = (x * w.tan + z) / steep;
                point(from[0] + forward * flat, y, from[2] + up)
            };
            let top = made.h_mm;
            let mid = s + top * w.tan + wide / 2.0;
            let end = |y: f64| -> Vec<P3> {
                ring.iter()
                    .map(|[u, z]| on(mid + forward * u, top + z, y))
                    .collect()
            };
            let solid = between(&b.made, &end(-side), &end(side));
            let [back, ahead, ..] = self.d.reach_mm.map(|v| v as f64);
            let x = span(solid.faces.iter().flatten().copied(), 0);
            (x[0] > -back - 1.0 && x[1] < ahead).then_some(Body {
                solid,
                of: Of::Batten,
                ends: vec![[[0.0, side, 0.0], Y], [[0.0, -side, 0.0], [0.0, -1.0, 0.0]]],
            })
        };
        let rings = outlines(&b.made);
        let all = at
            .into_iter()
            .flat_map(|s| rings.iter().map(move |r| (s, r.clone())));
        all.filter_map(one).collect()
    }

    /// A body without what lies outside the room of the joint: cut upright, across its own way
    /// in plan, where its axis leaves it.
    fn broken(&self, solid: Solid, of: Of, from: P3, way: Option<P2>) -> Option<Body> {
        let [back, ahead, side, down] = self.d.reach_mm.map(|v| v as f64);
        let mut planes: Vec<[P3; 2]> = Vec::new();
        if let Some([u, v]) = way {
            // How far along its axis the room begins and ends.
            let (mut lo, mut hi) = (f64::MIN, f64::MAX);
            for (at, along, a, b) in [(from[0], u, -back, ahead), (from[1], v, -side, side)] {
                if along.abs() > 1e-9 {
                    let (p, q) = ((a - at) / along, (b - at) / along);
                    lo = lo.max(p.min(q));
                    hi = hi.min(p.max(q));
                }
            }
            if lo >= hi {
                return None;
            }
            for (s, k) in [(lo, -1.0), (hi, 1.0)] {
                let at = [from[0] + u * s, from[1] + v * s, 0.0];
                planes.push([at, [u, v, 0.0].map(|c| k * c)]);
            }
        }
        planes.push([[0.0, 0.0, -down], [0.0, 0.0, -1.0]]);
        if way.is_none() {
            // A post goes on upwards.
            planes.push([[0.0, 0.0, ahead], [0.0, 0.0, 1.0]]);
        }
        self.within(solid, of, &planes)
    }

    /// The plane through the middle of a tube, or of the middle board of a member that ends in a
    /// point: a point on it and its way out. The two halves such a body is told in are one, and
    /// the line between them is not drawn.
    fn middle(&self, i: usize) -> Option<[P3; 2]> {
        let m = &self.frame.members[i];
        let w = Way::of(m);
        let halves = |of: &Made| of.tube || m.ends.contains(&End::Point);
        let made = self.made(&m.mark);
        let whole = made.is_some_and(|(of, _)| of.n % 2 == 1 && halves(of));
        let (a, b) = (self.local(w.a), self.local(w.at(w.long, 0.0, 0.0)));
        let long = far([a[0], a[1]], [b[0], b[1]]);
        (whole && long > 1.0).then(|| [a, [(a[1] - b[1]) / long, (b[0] - a[0]) / long, 0.0]])
    }

    fn within(&self, mut solid: Solid, of: Of, planes: &[[P3; 2]]) -> Option<Body> {
        let mut ends = Vec::new();
        let middle = match of {
            Of::Member(_, i) => self.middle(i),
            _ => None,
        };
        for [at, out] in planes {
            let reach = solid.faces.iter().flatten();
            let most = reach
                .map(|p| dot(sub(*p, *at), *out))
                .fold(f64::MIN, f64::max);
            // The lower side of a concrete beam is broken off where the joint ends too.
            let own = matches!(of, Of::Thing(What::Concrete, _)) && out[2] < 0.0;
            if most > 0.5 || own && most > -0.5 {
                solid = solid.inside(*at, *out);
                ends.push([*at, *out]);
                if let Some([a, side]) = middle {
                    let on = |p: P3| {
                        dot(sub(p, a), side).abs() < 0.01 && dot(sub(p, *at), *out).abs() < 0.01
                    };
                    solid = solid.joined(on);
                }
            }
        }
        (!solid.faces.is_empty()).then_some(Body { solid, of, ends })
    }

    /// The concrete goes on along the axes of the house.
    fn broken_concrete(&self, solid: Solid, of: Of) -> Option<Body> {
        self.within(solid, of, &self.ends_of_concrete())
    }

    /// The planes it is broken off at, each with the way out.
    fn ends_of_concrete(&self) -> Vec<[P3; 2]> {
        let [_, _, side, down] = self.d.reach_mm.map(|v| v as f64);
        // A member may be drawn lower than the concrete goes.
        let deep = self.things(What::Concrete).map(|(t, _)| -t.by[2]);
        let down = deep.fold(0.0, f64::max).min(down);
        let [u, v] = turned(self.d.turn_deg);
        let mut planes = vec![[[0.0, 0.0, -down], [0.0, 0.0, -1.0]]];
        for out in [[u, -v, 0.0], [v, u, 0.0]] {
            for k in [1.0, -1.0] {
                planes.push([out.map(|c| c * k * side), out.map(|c| c * k)]);
            }
        }
        planes
    }

    /// The part of a bar in the concrete that is shown.
    fn broken_bar(&self, p: &Pin) -> Option<Pin> {
        let (mut from, mut to) = (0.0f64, 1.0f64);
        for [at, out] in self.ends_of_concrete() {
            let (a, b) = (dot(sub(p.a, at), out), dot(sub(p.b, at), out));
            if a > 0.0 && b > 0.0 {
                return None;
            } else if b > 0.0 {
                to = to.min(a / (a - b));
            } else if a > 0.0 {
                from = from.max(a / (a - b));
            }
        }
        let on = |t: f64| [0, 1, 2].map(|i| p.a[i] + (p.b[i] - p.a[i]) * t);
        (from < to).then(|| Pin {
            a: on(from),
            b: on(to),
            ..*p
        })
    }

    fn points(&self, pick: impl Fn(Of) -> bool) -> Vec<P3> {
        let own = self.bodies.iter().filter(|b| pick(b.of));
        own.flat_map(|b| b.solid.faces.iter().flatten().copied())
            .collect()
    }

    /// The things of a kind, each by its own points.
    fn things(&self, what: What) -> impl Iterator<Item = (&'a Thing, Vec<P3>)> + '_ {
        let all = self.d.things.iter().filter(move |t| t.what == what);
        all.map(|t| (t, t.body().faces.into_iter().flatten().collect()))
    }

    fn pins(&self, what: PinKind) -> impl Iterator<Item = &'a Pin> + '_ {
        self.d.pins.iter().filter(move |p| p.what == what)
    }

    /// Half of the width of the member along X.
    fn half(&self) -> f64 {
        let main = |i: &usize| {
            let m = &self.frame.members[*i];
            let (made, _) = self.made(&m.mark)?;
            let [u, v] = turned(self.d.turn_deg);
            let a = Way::of(m).along;
            let on = (a[0] * u + a[1] * v).abs() > 0.99 && m.turn_deg.is_none();
            on.then_some(made.b_mm * f64::from(made.n) / 2.0)
        };
        let half = self.d.members.iter().filter_map(main).fold(0.0, f64::max);
        // Of what is told as pieces: of its own section, whatever else is beside it.
        let pieces = matches!(self.d.kind, JointKind::Splice | JointKind::Break);
        match &self.d.made {
            Some(m) if pieces || half <= 0.0 => m.b_mm * f64::from(m.n) / 2.0,
            _ => half,
        }
    }

    fn high(&self, k: PartKind) -> f64 {
        let of = self.frame.parts.iter().find(|p| p.kind == k);
        of.map_or(0.0, |p| p.made.h_mm)
    }

    fn kinds(&self, kinds: &'static [PartKind]) -> impl Fn(Of) -> bool {
        move |o| matches!(o, Of::Member(k, _) if kinds.contains(&k))
    }

    fn is(&self, what: What) -> impl Fn(Of) -> bool {
        move |o| matches!(o, Of::Thing(w, _) if w == what)
    }

    /// From where the joint is seen at a slant: from outside, a little from the right.
    fn slanted(&self, side: P2) -> View {
        let mut v = View::new(Eye::aslant([0.0; 3], side), None);
        v.small = SMALL;
        v
    }

    fn views(&self) -> Vec<View> {
        let mut out = match self.d.kind {
            JointKind::Beam if self.d.of == Some(PartKind::Girder) => self.at_foot(),
            JointKind::Eaves | JointKind::Beam => self.at_plate(),
            JointKind::HipFoot => self.at_corner(),
            // On a beam of the frame it is held as its head is.
            JointKind::PostFoot if self.d.of == Some(PartKind::Girder) => self.at_head(),
            JointKind::PostFoot => self.at_foot(),
            JointKind::Middle => self.at_purlin(),
            JointKind::PostTop => self.at_head(),
            // Two pieces of a beam that meet on a post.
            JointKind::Splice if self.d.made.is_none() => self.at_head(),
            JointKind::Ridge => self.at_ridge(),
            JointKind::HipTop if self.d.of == Some(PartKind::Valley) => self.at_star(),
            JointKind::HipTop => self.at_top(),
            JointKind::Jack => self.at_hip(),
            JointKind::Batten => self.at_gable(),
            _ => self.at_covers(),
        };
        let side = match self.d.kind {
            JointKind::Jack => {
                let [way, open] = self.jack_way();
                [0.75 * way, 0.45 * open]
            }
            // From the inner corner, where the valley comes from.
            JointKind::HipTop => self
                .valley_way()
                .map_or([-1.0, -0.55], |v| [0.35 * v[0].signum(), v[1].signum()]),
            JointKind::Middle | JointKind::PostTop => [0.75, -1.0],
            JointKind::Batten => [0.8, -self.slope().0],
            JointKind::Eaves | JointKind::Beam if self.on_far_side() => [-0.8, 1.0],
            _ => [-0.8, -1.0],
        };
        out.push(self.slanted(side));
        out
    }

    /// Which way the leg of a valley goes down from here.
    fn valley_way(&self) -> Option<P2> {
        let own = |i: &usize| {
            let m = &self.frame.members[*i];
            let valley = self.made(&m.mark)?.1 == PartKind::Valley;
            let [a, b] = [m.a, m.b].map(|p| self.local(p.map(|v| v as f64)));
            valley.then(|| [a[0] - b[0], a[1] - b[1]])
        };
        let of = self.d.of == Some(PartKind::Valley);
        self.d.members.iter().filter(|_| of).find_map(own)
    }

    /// From where to where the concrete beam is that goes across the paper: one that goes on
    /// along it ends where the drawing does.
    fn across_beam(&self, axis: usize) -> Option<[f64; 2]> {
        let end = self.d.reach_mm[2] as f64 - 1.0;
        let whole = self
            .bodies
            .iter()
            .filter(|b| matches!(b.of, Of::Thing(What::Concrete, _)));
        let whole = whole.map(|b| span(b.solid.faces.iter().flatten().copied(), axis));
        let whole = whole.filter(|[a, b]| a.abs() < end && b.abs() < end);
        whole.reduce(|a, b| [a[0].min(b[0]), a[1].max(b[1])])
    }

    /// Whether the studs of a rafter on a shoe are all on the side of large Y: that is where one
    /// looks from.
    fn on_far_side(&self) -> bool {
        let half = self.half();
        let on = |y: f64| self.pins(PinKind::Stud).any(|p| p.a[1] * y > half);
        on(1.0) && !on(-1.0)
    }

    fn at_plate(&self) -> Vec<View> {
        let half = self.half();
        let side = if self.on_far_side() { 1.0 } else { -1.0 };
        let stud = self.pins(PinKind::Stud).find(|p| p.a[1] * side > half);
        let angles = self.points(self.is(What::Angle));
        let plate = self.points(self.kinds(&[PartKind::Plate]));
        let concrete = self.points(self.is(What::Concrete));
        let all = self.points(self.kinds(&[PartKind::Rafter, PartKind::Jack, PartKind::Edge]));
        let base: Vec<P3> = self.points(self.is(What::Base));
        let near = stud.map_or(half + 60.0, |s| s.a[1] * side);
        let mut v = if side > 0.0 {
            View::far_side(near)
        } else {
            View::side(Some(-near))
        };
        v.laid = true;
        let beam = self.across_beam(0);
        let tail = span(all.iter().copied(), 0)[0];
        let on = if plate.is_empty() { &base } else { &plate };
        let [p0, p1] = span(on.iter().copied(), 0);
        let top = span(on.iter().copied(), 2)[1];
        let at = |x: f64| point(x, 0.0, 0.0);
        let up = |z: f64| point(0.0, 0.0, z);
        let deep = self.pins(PinKind::Stud).next().map_or(0.0, |s| s.b[2]);
        let low = span(concrete.iter().copied(), 2)[0];
        v = v
            .axis(up(low), up(top))
            .row(Side::Below, 0, vec![at(p0), at(p1)])
            .row(Side::Left, 0, vec![up(deep), up(0.0), up(top)]);
        if let Some([b0, b1]) = beam {
            v = v.row(Side::Below, 1, vec![at(b0), at(0.0), at(b1)]);
        }
        let b0 = beam.map_or(p0, |b| b[0]);
        if tail < b0 - 20.0 && self.d.kind == JointKind::Eaves {
            v = v.row(Side::Below, 2, vec![at(tail), at(0.0)]);
        }
        let seat = if angles.is_empty() {
            span(base.iter().copied(), 0)
        } else {
            span(angles.into_iter(), 0)
        };
        let mid = (seat[0] + seat[1]) / 2.0;
        let across = |y: f64| point(0.0, y, 0.0);
        let mut ys = vec![across(-half), across(half)];
        let [near, wide] = [0.0, self.d.reach_mm[2] as f64];
        let studs = self
            .pins(PinKind::Stud)
            .filter(|p| p.a[1].abs() > near && p.a[1].abs() < wide);
        let mut others: Vec<P3> = studs.map(|p| across(p.a[1])).collect();
        others.push(across(0.0));
        let mut second = View::along(mid);
        if others.len() > 1 {
            second = second.row(Side::Below, 1, others);
        }
        ys.sort_by(|a, b| a[1].total_cmp(&b[1]));
        second = second.row(Side::Below, 0, ys);
        vec![v, second]
    }

    fn at_corner(&self) -> Vec<View> {
        let half = self.half();
        let base = self.points(self.is(What::Base));
        let side = self.points(self.is(What::Side));
        let (bx, by) = (span(base.iter().copied(), 0), span(base.iter().copied(), 1));
        let [z0, z1] = span(side.iter().copied(), 2);
        let up = |z: f64| point(0.0, 0.0, z);
        let at = |x: f64| point(x, 0.0, 0.0);
        // The heights on the outer side; the rows of the bolts go along the hip from there.
        let outer = |points: &[P3]| {
            let first = span(points.iter().copied(), 0)[0];
            let on = points.iter().copied().filter(|p| p[0] < first + 1.0);
            on.collect::<Vec<P3>>()
        };
        let top = span(outer(&side).into_iter(), 2)[1];
        let mut heights = vec![up(0.0), up(z0), up(if side.is_empty() { z1 } else { top })];
        let bolts: Vec<&Pin> = self.pins(PinKind::Bolt).collect();
        let first: Vec<P3> = bolts.iter().map(|b| b.a).collect();
        heights.extend(outer(&first).iter().map(|b| up(b[2])));
        let deep = self.pins(PinKind::Stud).next().map_or(0.0, |s| s.b[2]);
        let legs = self.points(self.kinds(&[PartKind::Hip, PartKind::Valley]));
        let tail = span(legs.into_iter(), 0)[0];
        let studs: Vec<&Pin> = self.pins(PinKind::Stud).collect();
        // A plate that lies askew under it is told from above alone.
        let turned = self.things(What::Base).any(|(t, _)| {
            let d = sub(t.face[1], t.face[0]);
            d[0].abs() > 1.0 && d[1].abs() > 1.0
        });
        // Before the plates upright on both sides.
        let [x0, x1] = if turned {
            span(side.iter().copied(), 0)
        } else {
            bx
        };
        let mut xs = vec![at(x0), at(x1)];
        xs.extend(bolts.iter().map(|b| at(b.a[0])));
        let low = span(self.points(self.is(What::Concrete)).into_iter(), 2)[0];
        let main = View::side(Some(-half - 14.0))
            .axis(up(low), up(z0))
            .row(Side::Below, 0, xs)
            .row(
                Side::Below,
                1,
                vec![at(tail), at(0.0), at((bx[0] + bx[1]) / 2.0)],
            )
            .row(Side::Left, 0, heights)
            .row(Side::Left, 1, vec![up(deep), up(0.0)]);
        let y = |v: f64| point(0.0, v, 0.0);
        let mut ys = vec![y(by[0]), y(by[1])];
        ys.extend(studs.iter().map(|s| y(s.a[1])));
        let mut along = vec![at(bx[0]), at(0.0), at(bx[1])];
        along.extend(studs.iter().map(|s| at(s.a[0])));
        let mut above = View::top(Some(z0 + 28.0))
            .row(Side::Left, 0, ys.clone())
            .row(Side::Below, 0, along)
            .marks(0);
        above.bare = true;
        // The axes of the two walls: from where they cross to where the beams are broken off.
        let walls = |b: &&Body| matches!(b.of, Of::Thing(What::Concrete, _));
        for [p, way] in self.bodies.iter().filter(walls).flat_map(|b| &b.ends) {
            if way[2].abs() < 0.5 {
                let far = dot(*p, *way);
                above = above.axis([0.0; 3], way.map(|v| v * far));
            }
        }
        let mut front = View::along(bolts.first().map_or((bx[0] + bx[1]) / 2.0, |b| b.a[0]));
        if turned {
            front = front.row(Side::Below, 0, vec![y(-half), y(half)]);
        } else {
            front = front.row(Side::Below, 0, ys);
            if !studs.is_empty() {
                front = front.row(Side::Below, 1, vec![y(by[0]), y(by[1])]);
            }
        }
        vec![main, front, above]
    }

    /// Which way the post looks whose foot this is, where that is askew to its beam.
    fn askew(&self) -> Option<P2> {
        let of = |i: &usize| {
            let m = &self.frame.members[*i];
            let turn = m.turn_deg? - self.d.turn_deg;
            (turn % 90 != 0).then(|| turned(turn))
        };
        self.d.members.iter().find_map(of)
    }

    /// The shoe of a post that stands askew on its beam: along the beam through its studs, from
    /// above through the post, and square to the plates on the sides of that.
    fn at_askew_foot(&self, way: P2) -> Vec<View> {
        // One looks along the beam rather than back, whichever way it is turned.
        let [u, v] = if way[0] < 0.0 { way.map(|c| -c) } else { way };
        let base = self.points(self.is(What::Base));
        let bolts: Vec<&Pin> = self.pins(PinKind::Bolt).collect();
        let studs: Vec<&Pin> = self.pins(PinKind::Stud).collect();
        let at = |x: f64| point(x, 0.0, 0.0);
        let up = |z: f64| point(0.0, 0.0, z);
        let y = |v: f64| point(0.0, v, 0.0);
        let [bx, by] = [0, 1].map(|c| span(base.iter().copied(), c));
        let top = span(base.iter().copied(), 2)[1];
        let deep = studs.first().map_or(0.0, |s| s.b[2]);
        let mut xs = vec![at(bx[0]), at(bx[1])];
        xs.extend(studs.iter().map(|s| at(s.a[0])));
        let main = View::side(Some(0.0)).row(Side::Below, 0, xs.clone()).row(
            Side::Left,
            0,
            vec![up(deep), up(0.0), up(top)],
        );
        // Over the nuts on the studs, under the lowest bolt.
        let nuts = studs.iter().map(|s| s.a[2]).fold(top, f64::max);
        let mut ys = vec![y(by[0]), y(by[1])];
        ys.extend(studs.iter().map(|s| y(s.a[1])));
        let mut above = View::top(Some(nuts + 5.0))
            .row(Side::Left, 0, ys)
            .row(Side::Below, 0, xs);
        if let Some(c) = self.across_beam(1) {
            above = above.row(Side::Left, 1, c.map(y).to_vec());
        }
        above = above.marks(0);
        let side = self.points(self.is(What::Side));
        if side.is_empty() {
            // Welded to it.
            return vec![main, above];
        }
        // Square to the plates on its sides.
        let ahead = point(u, v, 0.0);
        let post = self.points(self.kinds(&[PartKind::Post]));
        let on = post.iter().map(|p| dot(*p, ahead));
        let wide = on.fold([f64::MAX, f64::MIN], |[a, b], s| [a.min(s), b.max(s)]);
        let wide = wide.map(|s| ahead.map(|c| c * s)).to_vec();
        let mut zs = vec![up(0.0), up(top), up(span(side.iter().copied(), 2)[1])];
        zs.extend(bolts.iter().map(|b| up(b.a[2])));
        let mut across = View::new(Eye::new([0.0; 3], ahead, Z), Some(0.0))
            .row(Side::Below, 0, wide)
            .row(Side::Left, 0, zs);
        across = across.marks(1);
        vec![main, above, across]
    }

    /// The foot of a post, or the end of a beam that lies across the concrete under it.
    fn at_foot(&self) -> Vec<View> {
        if let Some(way) = self.askew() {
            return self.at_askew_foot(way);
        }
        let base = self.points(self.is(What::Base));
        let post = self.points(self.kinds(&[PartKind::Post, PartKind::Girder]));
        let bolts: Vec<&Pin> = self.pins(PinKind::Bolt).collect();
        let studs: Vec<&Pin> = self.pins(PinKind::Stud).collect();
        let at = |x: f64| point(x, 0.0, 0.0);
        let up = |z: f64| point(0.0, 0.0, z);
        let y = |v: f64| point(0.0, v, 0.0);
        let bx = span(base.iter().copied(), 0);
        let by = span(base.iter().copied(), 1);
        let px = span(post.iter().copied(), 0);
        let mut xs = vec![at(bx[0]), at(bx[1])];
        xs.extend(studs.iter().map(|s| at(s.a[0])));
        let deep = studs.first().map_or(0.0, |s| s.b[2]);
        let top = span(base.iter().copied(), 2)[1];
        let side = self.points(self.is(What::Side));
        let mut zs = vec![up(0.0), up(top)];
        zs.extend(bolts.iter().map(|b| up(b.a[2])));
        if !side.is_empty() {
            zs.push(up(span(side.iter().copied(), 2)[1]));
        }
        let main = View::side(Some(0.0))
            .row(Side::Below, 0, xs)
            .row(Side::Below, 1, vec![at(px[0]), at(px[1])])
            .row(Side::Left, 0, zs)
            .row(Side::Left, 1, vec![up(deep), up(0.0)]);
        let mut ys = vec![y(by[0]), y(by[1])];
        ys.extend(
            bolts
                .iter()
                .filter(|b| (b.a[0] - b.b[0]).abs() > 1.0)
                .map(|b| y(b.a[1])),
        );
        let out = px[1].max(span(side.iter().copied(), 0)[1]) + 30.0;
        let mut second = View::back(out).row(Side::Below, 0, ys);
        if let Some(c) = self.across_beam(1) {
            second = second.row(Side::Below, 1, c.map(y).to_vec());
        }
        vec![main, second]
    }

    fn at_purlin(&self) -> Vec<View> {
        let half = self.half();
        let purlin = self.points(self.kinds(&[PartKind::Purlin]));
        let px = span(purlin.iter().copied(), 0);
        let pz = span(purlin.iter().copied(), 2);
        let cap = self.points(self.is(What::Cap));
        let side = self.points(self.is(What::Side));
        let at = |x: f64| point(x, 0.0, 0.0);
        let up = |z: f64| point(0.0, 0.0, z);
        let y = |v: f64| point(0.0, v, 0.0);
        let bolts: Vec<&Pin> = self.pins(PinKind::Bolt).collect();
        let mut zs = vec![up(pz[1]), up(pz[0])];
        let mut main =
            View::side(Some(-half - 40.0)).row(Side::Below, 0, vec![at(px[0]), at(px[1])]);
        let mut second = View::back(px[1] + 45.0);
        if !cap.is_empty() {
            let cx = span(cap.iter().copied(), 0);
            zs.push(up(span(cap.iter().copied(), 2)[0]));
            main = main.row(Side::Below, 1, vec![at(cx[0]), at(cx[1])]);
        }
        if !side.is_empty() {
            let sz = span(side.iter().copied(), 2);
            let mut bz = vec![up(sz[0]), up(sz[1]), up(pz[0])];
            bz.extend(bolts.iter().map(|b| up(b.a[2])));
            second = second.row(Side::Left, 0, bz);
            let upper: Vec<&&Pin> = bolts.iter().filter(|b| b.a[2] > pz[0]).collect();
            let sy = span(side.iter().copied(), 1);
            let mut ys = vec![y(sy[0]), y(sy[1])];
            ys.extend(upper.iter().map(|b| y(b.a[1])));
            second = second.row(Side::Below, 0, ys);
        }
        main = main.row(Side::Left, 0, zs);
        second = second.row(Side::Above, 0, vec![y(-half), y(half)]);
        vec![main, second]
    }

    fn at_head(&self) -> Vec<View> {
        let half = self.half();
        let side = self.points(self.is(What::Side));
        let cap = self.points(self.is(What::Cap));
        let post = self.points(self.kinds(&[PartKind::Post]));
        let bolts: Vec<&Pin> = self.pins(PinKind::Bolt).collect();
        let at = |x: f64| point(x, 0.0, 0.0);
        let up = |z: f64| point(0.0, 0.0, z);
        let y = |v: f64| point(0.0, v, 0.0);
        let px = span(post.iter().copied(), 0);
        let py = span(post.iter().copied(), 1);
        // Right before the nuts: a short rafter that comes to the member there hides none.
        let nuts = bolts
            .iter()
            .map(|b| b.a[1].abs().max(b.b[1].abs()) + 1.3 * b.d_mm + 2.0);
        let out = nuts.reduce(f64::max).unwrap_or(half.max(py[1]) + 40.0);
        let mut main = View::side(Some(-out)).row(Side::Below, 0, vec![at(px[0]), at(px[1])]);
        if !side.is_empty() {
            let sx = span(side.iter().copied(), 0);
            let sz = span(side.iter().copied(), 2);
            let mut zs = vec![up(sz[0]), up(sz[1]), up(0.0)];
            zs.extend(bolts.iter().map(|b| up(b.a[2])));
            let upper = bolts.iter().filter(|b| b.a[2] > 0.0 || b.a[0].abs() > 30.0);
            let mut xs = vec![at(sx[0]), at(sx[1])];
            xs.extend(upper.map(|b| at(b.a[0])));
            main = main.row(Side::Left, 0, zs).row(Side::Below, 1, xs);
        }
        let x = bolts.iter().map(|b| b.a[0]).fold(0.0, f64::min);
        let mut second = View::along(x).row(Side::Below, 0, vec![y(py[0]), y(py[1])]);
        if !cap.is_empty() {
            let cy = span(cap.iter().copied(), 1);
            second = second.row(Side::Below, 1, vec![y(cy[0]), y(cy[1])]);
        }
        vec![main, second.row(Side::Above, 0, vec![y(-half), y(half)])]
    }

    fn at_ridge(&self) -> Vec<View> {
        let half = self.half();
        let boards = self.points(self.is(What::Board));
        let bolts: Vec<&Pin> = self.pins(PinKind::Bolt).collect();
        let mut ridge = self.points(self.kinds(&[PartKind::Ridge]));
        if ridge.is_empty() {
            // On a plate over a concrete beam.
            ridge = self.points(self.kinds(&[PartKind::Plate]));
        }
        let concrete = self.points(self.is(What::Concrete));
        let at = |x: f64| point(x, 0.0, 0.0);
        let up = |z: f64| point(0.0, 0.0, z);
        let y = |v: f64| point(0.0, v, 0.0);
        let rz = span(ridge.iter().copied(), 2);
        let rx = span(ridge.iter().copied(), 0);
        if boards.is_empty() {
            // Angles or welds at the sides of the ridge.
            let angles = self.points(self.is(What::Angle));
            let az = span(angles.iter().copied(), 2);
            let mid = if angles.is_empty() {
                (rz[0] + rz[1]) / 2.0
            } else {
                (az[0] * 3.0 + az[1]) / 4.0
            };
            let mut main = View::side(Some(-half - 60.0))
                .row(Side::Left, 0, vec![up(rz[0]), up(rz[1])])
                .row(Side::Below, 0, vec![at(rx[0]), at(rx[1])]);
            main.laid = true;
            let above = View::top(Some(mid))
                .row(Side::Left, 0, vec![y(-half), y(half)])
                .marks(0);
            return vec![main, above];
        }
        let bz = span(boards.iter().copied(), 2);
        let bx = span(boards.iter().copied(), 0);
        let mut xs = vec![at(bx[0]), at(bx[1]), at(0.0)];
        xs.extend(bolts.iter().map(|b| at(b.a[0])));
        let mut zs = vec![up(bz[0]), up(bz[1])];
        zs.extend(bolts.iter().map(|b| up(b.a[2])));
        let mut main =
            View::side(Some(-half - 100.0))
                .row(Side::Below, 0, xs)
                .row(Side::Left, 0, zs);
        let mut heights = vec![up(rz[0]), up(rz[1])];
        if !concrete.is_empty() {
            let cz = span(concrete.iter().copied(), 2);
            heights.push(up(cz[1]));
            heights.extend(self.pins(PinKind::Stud).next().map(|s| up(s.b[2])));
            main = main.axis(up(cz[0]), up(cz[1]));
            if let Some([a, b]) = self.across_beam(0) {
                main = main.row(Side::Below, 1, vec![at(a), at(0.0), at(b)]);
            }
        }
        main = main.row(Side::Left, 1, heights);
        main.laid = true;
        let x = bolts
            .iter()
            .map(|b| b.a[0])
            .fold(f64::MIN, |m, x| if x < 0.0 { m.max(x) } else { m });
        let by = span(boards.iter().copied(), 1);
        let second =
            View::along(x).row(Side::Below, 0, vec![y(by[0]), y(-half), y(half), y(by[1])]);
        vec![main, second]
    }

    fn at_top(&self) -> Vec<View> {
        let k = core::f64::consts::FRAC_1_SQRT_2;
        let bent = self.points(self.is(What::Bent));
        let bolts: Vec<&Pin> = self.pins(PinKind::Bolt).collect();
        let hips = self.points(self.kinds(&[PartKind::Hip]));
        let hz = span(hips.iter().copied(), 2);
        let held = self.held().iter().find_map(|f| match *f {
            Fix::Bent { hip, ridge, .. } => Some((hip, ridge)),
            _ => None,
        });
        let Some((hip, ridge)) = held else {
            // Of steel: welded along its upright edges.
            let mut main = View::top(None);
            main.name = "view_top";
            let mut side = View::side(None);
            side.name = "view_side";
            return vec![main, side];
        };
        // The hip that goes down to the lower left corner: its axis at the top, and the way
        // down along it.
        let own: Vec<&&Pin> = bolts
            .iter()
            .filter(|b| b.a[0].max(b.b[0]) < 0.0 && b.a[1].max(b.b[1]) < 0.0)
            .collect();
        let mids: Vec<P3> = own
            .iter()
            .map(|b| [0, 1, 2].map(|i| (b.a[i] + b.b[i]) / 2.0))
            .collect();
        let Some(one) = mids.first().copied() else {
            return vec![View::top(None)];
        };
        let down = self
            .frame
            .members
            .get(self.d.members[0])
            .map_or(0.0, |m| Way::of(m).tan);
        let steep = (1.0 + down * down).sqrt();
        let way = [-k / steep, -k / steep, -down / steep];
        let low = [down / steep * k, down / steep * k, -steep.recip()];
        // Of more rows the middle one is on the axis.
        let mid_low = {
            let of = |p: &P3| dot(sub(*p, one), low);
            let [a, b] = mids
                .iter()
                .map(of)
                .fold([0.0f64; 2], |[a, b], v| [a.min(v), b.max(v)]);
            (a + b) / 2.0
        };
        // On its axis: so far along it from the first bolt, so far under it.
        let at = |s: f64, under: f64| {
            [0, 1, 2].map(|i| one[i] + way[i] * s + low[i] * (mid_low + under))
        };
        // Where that crosses what is upright: the tip of the hip, and the end of its plates.
        let out = |p: P3| -(p[0] + p[1]) * k;
        let upright = |far: f64| (far - out(at(0.0, 0.0))) * steep;
        let tips = self.d.members.iter().filter_map(|i| {
            let m = &self.frame.members[*i];
            let [a, b] = [m.a, m.b].map(|p| self.local(p.map(|v| v as f64)));
            let own = self.made(&m.mark)?.1 == PartKind::Hip && a[0] < 0.0 && a[1] < 0.0;
            own.then(|| out(b))
        });
        let tip = upright(tips.fold(f64::MIN, f64::max));
        let end = upright(bent.iter().map(|p| out(*p)).fold(f64::MIN, f64::max));
        let columns = hip.n / hip.rows.max(1);
        let first = mids.iter().map(|p| dot(sub(*p, one), way));
        let first = first.fold(f64::MAX, f64::min);
        let mut on = vec![at(tip, 0.0), at(end, 0.0)];
        on.extend((0..columns).map(|i| at(first + hip.apart_mm * f64::from(i), 0.0)));
        // Under the hip itself.
        let deep = (hz[1] - hz[0]).min(self.high(PartKind::Hip)) / 2.0;
        let mut main = View::top(None);
        main.name = "view_top";
        let mut side = View::new(Eye::new([0.0; 3], [k, k, 0.0], Z), None);
        side.name = "view_hip";
        side = side
            .sized(on, way.map(|c| -c), at(tip, deep), low)
            .axis(at(tip, 0.0), at(end, 0.0));
        // The end of the hip under the plates.
        let [x, y, _] = at(tip, 0.0);
        let under = hz[1] - self.high(PartKind::Hip) * steep;
        side.hidden.push([point(x, y, under), point(x, y, hz[1])]);
        let mut out = vec![main, side];
        if let Some(r) = ridge {
            // The side of the ridge, with its plate.
            let mut v = View::side(None);
            v.name = "view_ridge";
            let x = |x: f64| point(x, 0.0, 0.0);
            let z = |z: f64| point(0.0, 0.0, z);
            let on: Vec<&&Pin> = bolts
                .iter()
                .filter(|b| (b.a[0] - b.b[0]).abs() < 1.0)
                .collect();
            let mut xs = vec![x(0.0), x(r.long_mm.min(self.d.reach_mm[1] as f64))];
            xs.extend(on.iter().map(|b| x(b.a[0])));
            let plates = bent.iter().filter(|p| p[0] > 1.0).copied();
            let mut zs: Vec<P3> = span(plates, 2).map(z).to_vec();
            zs.extend(on.iter().map(|b| z(b.a[2])));
            v = v.row(Side::Below, 0, xs).row(Side::Right, 0, zs);
            out.push(v);
        }
        out
    }

    /// What ends where a valley does, and at the other end of a short hip there: the bolts and the
    /// plates from the side of each member.
    fn at_star(&self) -> Vec<View> {
        const NEAR_MM: f64 = 260.0;
        let mut main = View::top(None);
        main.name = "view_top";
        let held = self.held().iter().find_map(|f| match f {
            Fix::Bent { short, .. } => Some(*short),
            _ => None,
        });
        let Some(short) = held else {
            // Of steel: welded along its upright edges.
            let mut side = View::side(None);
            side.name = "view_side";
            return vec![main, side];
        };
        struct Leg<'a> {
            kind: PartKind,
            made: &'a Made,
            mark: &'a str,
            ends: [P3; 2],
            whole: bool,
        }
        let flat = |p: P3, q: P3| far([p[0], p[1]], [q[0], q[1]]);
        let of = |i: &usize| {
            let m = &self.frame.members[*i];
            let (made, kind) = self.made(&m.mark)?;
            let ends = [m.a, m.b].map(|p| self.local(p.map(|v| v as f64)));
            // The short one is drawn from end to end.
            let long = flat(ends[0], ends[1]);
            let whole = kind == PartKind::Hip && short.is_some_and(|h| long < h.long_mm + 200.0);
            Some(Leg {
                kind,
                made,
                mark: &m.mark,
                ends,
                whole,
            })
        };
        let mut legs: Vec<Leg> = self.d.members.iter().filter_map(of).collect();
        // The places the members come from, and each of them from the nearer one of its ends.
        let mut places = vec![[0.0; 3]];
        let drawn = |d: &&Detail| d.kind == JointKind::HipTop && d.of.is_none();
        let beyond = legs.iter().find(|l| l.whole).map(|l| l.ends[1]);
        // The other one is like those that are drawn alone.
        let alone = self.frame.details.iter().any(|d| drawn(&d));
        places.extend(beyond.filter(|_| !alone));
        let near = |p: P3| places.iter().map(|q| flat(p, *q)).fold(f64::MAX, f64::min);
        for l in &mut legs {
            if near(l.ends[1]) < near(l.ends[0]) && !l.whole {
                l.ends.reverse();
            }
        }
        legs.retain(|l| near(l.ends[0]) < NEAR_MM);
        let rank = |l: &Leg| {
            let kinds = [PartKind::Valley, PartKind::Ridge, PartKind::Hip];
            let first = kinds
                .iter()
                .position(|k| *k == l.kind)
                .unwrap_or(kinds.len());
            (l.whole, first)
        };
        legs.sort_by_key(rank);
        let way = |l: &Leg| {
            let ([a, b], long) = (l.ends, flat(l.ends[0], l.ends[1]));
            [(b[0] - a[0]) / long, (b[1] - a[1]) / long]
        };
        let mut out = vec![main];
        for (i, l) in legs.iter().enumerate() {
            let u = way(l);
            // The nearest of the others on its left and on its right: one looks from the side
            // where that is farther.
            let others = legs.iter().enumerate().filter(|(k, _)| *k != i);
            let turns = others.map(|(_, o)| {
                let v = way(o);
                libm::atan2(u[0] * v[1] - u[1] * v[0], u[0] * v[0] + u[1] * v[1])
            });
            let (mut left, mut right) = (4.0f64, 4.0f64);
            for t in turns {
                if t > 0.0 {
                    left = left.min(t);
                } else {
                    right = right.min(-t);
                }
            }
            out.extend(self.beside_leg(l.made, l.mark, l.ends, l.whole, left >= right));
        }
        out
    }

    /// The side of a member with the plates and the bolts at its first end: how far those are from
    /// its cut along it, and across it; before the plates all is cut away.
    fn beside_leg(
        &self,
        made: &Made,
        mark: &str,
        [from, to]: [P3; 2],
        whole: bool,
        left: bool,
    ) -> Option<View> {
        /// The plates and the heads of the bolts before the side one looks at.
        const BEFORE_MM: f64 = 40.0;
        const PLATE_MM: f64 = 14.0;
        let long = far([from[0], from[1]], [to[0], to[1]]);
        let u = [(to[0] - from[0]) / long, (to[1] - from[1]) / long];
        let rise = (to[2] - from[2]) / long;
        let steep = (1.0 + rise * rise).sqrt();
        let way = [u[0] / steep, u[1] / steep, rise / steep];
        // Down out of its underside.
        let low = [u[0] * rise / steep, u[1] * rise / steep, -steep.recip()];
        let half = made.b_mm * f64::from(made.n) / 2.0;
        let (side, right) = if left {
            (1.0, [-u[0], -u[1], 0.0])
        } else {
            (-1.0, [u[0], u[1], 0.0])
        };
        // So far out along it, seen from above, and so far to its left.
        let on = |p: P3| {
            let d = sub(p, from);
            (d[0] * u[0] + d[1] * u[1], d[1] * u[0] - d[0] * u[1])
        };
        // On its axis: so far out, so far under that.
        let axis = [from[0], from[1], from[2] + made.h_mm / 2.0 * steep];
        let at =
            |s: f64, under: f64| [0, 1, 2].map(|i| axis[i] + way[i] * s * steep + low[i] * under);
        let own = self.pins(PinKind::Bolt).filter_map(|b| {
            let across = sub(b.b, b.a);
            let mid = [0, 1, 2].map(|i| (b.a[i] + b.b[i]) / 2.0);
            let (s, off) = on(mid);
            let square = (across[0] * u[0] + across[1] * u[1]).abs() < 1.0;
            let here = square && s > 0.0 && s < long && off.abs() < half;
            here.then(|| (s, dot(sub(mid, axis), low)))
        });
        let bolts: Vec<(f64, f64)> = own.collect();
        // The plates on the side one looks at, and the end of the wood there.
        let beside = |p: &P3, room: f64| {
            let (s, off) = on(*p);
            (off * side - half).abs() < room && s < long + half
        };
        let plates = self.things(What::Bent).flat_map(|(_, all)| all);
        let plates = plates.filter(|p| beside(p, PLATE_MM)).map(|p| on(p).0);
        let end = plates.fold(f64::MIN, f64::max).min(long);
        if bolts.is_empty() && !whole || end <= 0.0 {
            return None;
        }
        let wood = self
            .bodies
            .iter()
            .filter(|b| matches!(b.of, Of::Member(_, i) if self.frame.members[i].mark == mark));
        let wood = wood.flat_map(|b| b.solid.faces.iter().flatten());
        let wood = wood.filter(|p| beside(p, 1.0)).map(|p| on(*p).0);
        let tip = wood.fold(f64::MAX, f64::min);
        let tip = if tip.abs() < 2.0 * made.h_mm {
            tip
        } else {
            0.0
        };
        let once = |mut all: Vec<f64>| {
            all.sort_by(f64::total_cmp);
            all.dedup_by(|a, b| (*a - *b).abs() < 1.0);
            all
        };
        let columns = once(bolts.iter().map(|b| b.0).collect());
        let rows = once(bolts.iter().map(|b| b.1).collect());
        let eye = Eye::new([0.0; 3], right, Z);
        let near = dot(from, eye.toward()) + half + BEFORE_MM;
        let mut v = View::new(eye, Some(near));
        v.name = "view_side";
        v.of = mark.into();
        let last = if whole { long } else { end };
        let mut along = vec![at(tip, 0.0), at(last, 0.0)];
        along.extend(columns.iter().map(|s| at(*s, 0.0)));
        let under = made.h_mm / 2.0;
        v = v.sized(along, way.map(|c| -c), at(tip, under), low);
        if rows.len() > 1 {
            // The rows, from the edges of the wood.
            let mut across: Vec<P3> = rows.iter().map(|r| at(last, *r)).collect();
            across.extend([at(last, -under), at(last, under)]);
            v = v.sized(across, low.map(|c| -c), at(last, 0.0), way);
        }
        // The end of the wood under the plates.
        let ends = [-1.0, 1.0].map(|k| {
            let [x, y, z] = at(tip, 0.0);
            [x, y, z + k * under * steep]
        });
        v.hidden.push(ends);
        Some(v.axis(at(tip, 0.0), at(last, 0.0)))
    }

    /// Which way a short rafter goes along X from the leg it hangs on, and on which side of it
    /// the wider corner between the two is.
    fn jack_way(&self) -> P2 {
        let own = self.d.members.iter().map(|i| &self.frame.members[*i]);
        let own = own.filter(|m| self.made(&m.mark).is_some_and(|x| x.1 == PartKind::Jack));
        let mut own = own.filter_map(|m| {
            let k = [m.a, m.b].iter().position(|p| *p == self.d.at)?;
            let side = if m.ends[k] == End::Left { 1.0 } else { -1.0 };
            Some([if k == 0 { 1.0 } else { -1.0 }, side])
        });
        own.next().unwrap_or([-1.0, -1.0])
    }

    /// The hanger of a short rafter: from above through its bolt, from the side of the wider
    /// corner, and its back plate as it stands on the leg, with the rest of it cut off before
    /// that.
    fn at_hanger(&self) -> Vec<View> {
        let half = self.half();
        let [way, open] = self.jack_way();
        let of = |what: What| -> Vec<P3> { self.things(what).flat_map(|t| t.1).collect() };
        let own = self.d.members.iter().map(|i| &self.frame.members[*i]);
        let own = own.filter(|m| self.made(&m.mark).is_some_and(|x| x.1 == PartKind::Jack));
        let tan = own.map(|m| Way::of(m).tan).next().unwrap_or(0.0);
        let steep = (1.0 + tan * tan).sqrt();
        let least = |all: &[P3], by: P3| {
            let on = all.iter().copied().map(|p| (dot(p, by), p));
            on.min_by(|a, b| a.0.total_cmp(&b.0)).map(|x| x.1)
        };
        let bolts: Vec<P3> = self.pins(PinKind::Bolt).map(|b| b.a).collect();
        // Along the rafter, and square to that.
        let right = scaled(X, -open);
        let along = [1.0 / steep, 0.0, tan / steep];
        let over = [-tan / steep, 0.0, 1.0 / steep];
        // Square to the slope: all that lies along it is seen whole, as far as the leg.
        let level = bolts.first().map(|b| dot(*b, over));
        let y = |v: f64| point(0.0, v, 0.0);
        let out = if way > 0.0 { Side::Right } else { Side::Left };
        let main = View::new(Eye::new([0.0; 3], along, Y), level);
        let main = main.row(out, 0, vec![y(-half), y(half)]);
        let mut side = View::new(Eye::new([0.0; 3], right, Z), Some(half + 75.0)).marks(0);
        let all: Vec<P3> = of(What::Side);
        let cheek: Vec<P3> = all.into_iter().filter(|p| p[1] * open > 0.0).collect();
        // The corners of its lower edge, and the end away from the leg.
        let low = least(&cheek, over).map_or(0.0, |p| dot(p, over));
        let edge: Vec<P3> = cheek
            .iter()
            .copied()
            .filter(|p| dot(*p, over) < low + 1.0)
            .collect();
        let away = scaled(along, way);
        let far = least(&edge, scaled(away, -1.0)).unwrap_or_default();
        let near = least(&edge, away).unwrap_or_default();
        // The shelf lies between the cheeks.
        let all = of(What::Shelf);
        let shelf = least(&all, scaled(away, -1.0)).unwrap_or(far);
        let deep = span(all.iter().map(|p| [dot(*p, over), 0.0, 0.0]), 0);
        let on = dot(near, along);
        let [low, high] = deep.map(|z| {
            [on, dot(shelf, along)].map(|x| [0, 1, 2].map(|i| along[i] * x + over[i] * z))
        });
        side.hidden.extend([high, [low[1], high[1]]]);
        let top = least(&cheek, scaled(over, -1.0)).unwrap_or(far);
        let read = |v: P3, eye: &Eye| scaled(v, if dot(v, eye.right) < 0.0 { -1.0 } else { 1.0 });
        let to = read(along, &side.eye);
        let mut row = vec![far, shelf, near];
        row.extend(&bolts);
        side = side.sized(row, to, near, scaled(over, -1.0));
        let mut row = vec![far, top];
        row.extend(&bolts);
        side = side.sized(row, over, far, away);

        // The back plate, as one looks at the side of the leg.
        let k = core::f64::consts::FRAC_1_SQRT_2;
        let out = [way * k, open * k, 0.0];
        let right = [-open * k, way * k, 0.0];
        let slope = right[0] * tan;
        let steep = (1.0 + slope * slope).sqrt();
        let along = [right[0] / steep, right[1] / steep, slope / steep];
        let over = [
            -right[0] * slope / steep,
            -right[1] * slope / steep,
            1.0 / steep,
        ];
        let plate = of(What::Back);
        let front = least(&plate, scaled(out, -1.0)).map_or(0.0, |p| dot(p, out));
        let mut back = View::new(Eye::new([0.0; 3], right, Z), Some(front + 2.0)).marks(0);
        let screws: Vec<P3> = self.pins(PinKind::Screw).map(|p| p.a).collect();
        let first = least(&screws, over).map_or(0.0, |p| dot(p, over));
        let rows = screws.iter().map(|p| dot(*p, over) - first);
        let (mut columns, mut heights): (Vec<P3>, Vec<P3>) = (Vec::new(), Vec::new());
        for (p, up) in screws.iter().zip(rows) {
            if up < 1.0 {
                columns.push(*p);
            }
            heights.push(*p);
        }
        // Its upright edges where the axis of the first row meets them.
        if let Some(s) = columns.first().copied() {
            let ends = [-1.0, 1.0].map(|sign| {
                let edge = least(&plate, scaled(right, -sign)).unwrap_or(s);
                let on = dot(sub(edge, s), right);
                [0, 1, 2].map(|i| s[i] + along[i] * on * steep)
            });
            columns.extend(ends);
            back = back.axis(ends[0], ends[1]);
        }
        let corners = [-1.0, 1.0].map(|s| {
            let edge = least(&plate, scaled(along, 1.0)).unwrap_or_default();
            let all: Vec<P3> = plate
                .iter()
                .copied()
                .filter(|p| dot(sub(*p, edge), right).abs() < 1.0)
                .collect();
            least(&all, scaled(over, s)).unwrap_or_default()
        });
        heights.extend(corners);
        // The upper edge of the leg there.
        let leg = self.points(self.kinds(&[PartKind::Hip, PartKind::Valley]));
        let on = least(&leg, scaled(out, -1.0)).map_or(0.0, |p| dot(p, out));
        let face: Vec<P3> = leg
            .into_iter()
            .filter(|p| dot(*p, out) > on - 1.0)
            .collect();
        heights.extend(least(&face, scaled(over, -1.0)));
        let low = least(&plate, over).unwrap_or_default();
        back = back.sized(columns, along, low, scaled(over, -1.0)).sized(
            heights,
            over,
            least(&plate, along).unwrap_or_default(),
            scaled(along, -1.0),
        );
        vec![main, side, back]
    }

    fn at_hip(&self) -> Vec<View> {
        if self.things(What::Back).next().is_some() {
            return self.at_hanger();
        }
        let half = self.half();
        let all = self.points(self.is(What::Angle));
        let jacks = self.points(self.kinds(&[PartKind::Jack]));
        let level = if all.is_empty() {
            span(jacks.into_iter(), 2)[1] - 60.0
        } else {
            span(all.into_iter(), 2)[1] - 20.0
        };
        // After its own angles there are those of the one that comes to the hip from its other
        // side.
        let own = self.things(What::Angle).take(self.legs());
        let angles: Vec<P3> = own.flat_map(|t| t.1).collect();
        let zs = span(angles.iter().copied(), 2);
        let y = |v: f64| point(0.0, v, 0.0);
        let up = |z: f64| point(0.0, 0.0, z);
        let main = View::top(Some(level)).row(Side::Left, 0, vec![y(-half), y(half)]);
        // From the side of the wider corner between the two: the angles are there, and the weld
        // is seen from there.
        let mut side = if self.jack_way()[1] > 0.0 {
            View::new(Eye::new([0.0; 3], [-1.0, 0.0, 0.0], Z), Some(half + 75.0))
        } else {
            View::side(Some(-half - 75.0))
        };
        side = side.marks(0);
        if !angles.is_empty() {
            side = side.row(Side::Left, 0, vec![up(zs[0]), up(zs[1])]);
        }
        vec![main, side]
    }

    /// The way of the rafters of a gable: to which side they rise, and how steep.
    fn slope(&self) -> (f64, f64) {
        let of = self
            .d
            .members
            .first()
            .map(|i| Way::of(&self.frame.members[*i]));
        let [u, v] = turned(self.d.turn_deg);
        of.map_or((1.0, 0.0), |w| {
            let side = w.along[1] * u - w.along[0] * v;
            (if side < 0.0 { -1.0 } else { 1.0 }, w.tan)
        })
    }

    /// The eaves of a gable: along the slope, and from over it.
    fn at_gable(&self) -> Vec<View> {
        let (rises, tan) = self.slope();
        let steep = (1.0 + tan * tan).sqrt();
        // Up the slope, and out of it.
        let along = [0.0, rises / steep, tan / steep];
        let up = [0.0, -rises * tan / steep, 1.0 / steep];
        let on_paper = [0.0, 1.0 / steep, rises * tan / steep];
        let own = |what: What| -> Vec<Vec<P3>> { self.things(what).map(|t| t.1).collect() };
        let mut rows = own(What::Lookout);
        if rows.is_empty() {
            rows = own(What::Batten);
        }
        let mid = |r: &Vec<P3>| {
            let n = r.len().max(1) as f64;
            r.iter().map(|p| dot(*p, along)).sum::<f64>() / n
        };
        rows.sort_by(|a, b| mid(a).abs().total_cmp(&mid(b).abs()));
        let Some(first) = rows.first() else {
            return vec![View::side(None)];
        };
        let at = |x: f64| point(x, 0.0, 0.0);
        let ends = span(first.iter().copied(), 0);
        let mut xs: Vec<P3> = Vec::new();
        for i in &self.d.members {
            let x = self.local(Way::of(&self.frame.members[*i]).a)[0];
            if x > ends[0] - 1.0 {
                xs.push(at(x));
            }
        }
        let whole = own(What::Lookout).is_empty();
        if !whole {
            xs.push(at(ends[0]));
        }
        xs.push(at(ends[1]));
        let high = |r: &Vec<P3>, k: P3| {
            let of = r.iter().map(|p| dot(*p, k));
            of.fold([f64::MAX, f64::MIN], |[a, b], v| [a.min(v), b.max(v)])
        };
        let [low, top] = high(first, up);
        let over = |v: f64| up.map(|c| c * v);
        let eye = Eye::new([0.0; 3], X, up);
        let depth = mid(first) * dot(along, eye.toward());
        let mut main = View::new(eye, Some(depth)).row(Side::Below, 0, xs).row(
            Side::Left,
            0,
            vec![over(0.0), over(low), over(top)],
        );
        if !whole {
            main = main.row(Side::Below, 1, ends.map(at).to_vec());
        }
        let mut above = View::new(Eye::new([0.0; 3], X, on_paper), None);
        above.name = "view_top";
        (main.laid, above.laid) = (true, true);
        // The halves of a tube, and tubes side by side, are one.
        let mut each: Vec<[f64; 2]> = rows.iter().map(|r| high(r, along)).collect();
        each.sort_by(|a, b| a[0].total_cmp(&b[0]));
        each.dedup_by(|next, last| {
            let one = next[0] <= last[1] + 1.0;
            if one {
                last[1] = last[1].max(next[1]);
            }
            one
        });
        let ys = each.iter().flatten().map(|v| along.map(|c| c * v));
        above = above.row(Side::Left, 0, ys.collect());
        vec![main, above]
    }

    /// Where a member bends, or two pieces of one meet.
    fn at_covers(&self) -> Vec<View> {
        let half = self.half();
        let bolts: Vec<&Pin> = self.pins(PinKind::Bolt).collect();
        let covers = self.d.things.iter().filter(|t| t.t_mm.is_some());
        let Some(c) = covers
            .clone()
            .find(|t| t.by[1] < 0.0)
            .or(covers.clone().next())
        else {
            return vec![View::side(None)];
        };
        if c.face.len() == 6 {
            return self.at_bent_covers(c);
        }
        // Along the cover and across it.
        let d = sub(c.face[1], c.face[0]);
        let long = dot(d, d).sqrt();
        let way = d.map(|v| v / long);
        let up = [-way[2], 0.0, way[0]];
        let start = c.face[0];
        let near = |p: P3| {
            let d = sub(p, start);
            [dot(d, way), dot(d, up)]
        };
        let high = near(c.face[2])[1];
        let on = |s: f64, h: f64| [0, 1, 2].map(|k| start[k] + way[k] * s + up[k] * h);
        let own: Vec<P2> = bolts.iter().map(|b| near(b.a)).collect();
        let mut along: Vec<P3> = own.iter().map(|p| on(p[0], 0.0)).collect();
        along.extend([on(0.0, 0.0), on(long / 2.0, 0.0), on(long, 0.0)]);
        let mut across: Vec<P3> = own.iter().map(|p| on(0.0, p[1])).collect();
        across.extend([on(0.0, 0.0), on(0.0, high)]);
        // Beside all of the member itself, as far as it is drawn.
        let own = |b: &&Body| match b.of {
            Of::Member(k, _) => {
                let rafters = [PartKind::Edge, PartKind::Jack];
                Some(k) == self.d.of || self.d.of == Some(PartKind::Rafter) && rafters.contains(&k)
            }
            Of::Thing(What::Board | What::Cover, _) => true,
            _ => false,
        };
        let all = self
            .bodies
            .iter()
            .filter(own)
            .flat_map(|b| b.solid.faces.iter().flatten());
        let [left, low] = all.fold([0.0f64; 2], |a, p| {
            let q = near(*p);
            [a[0].min(q[0]), a[1].min(q[1])]
        });
        let mut main = View::side(self.before_covers())
            .sized(along, way, on(0.0, low), up.map(|c| -c))
            .sized(across, up, on(left, 0.0), way.map(|c| -c));
        // The two pieces meet behind what goes by before the middle.
        let goes_by = |b: &Body| {
            let of = |k: usize| span(b.solid.faces.iter().flatten().copied(), k);
            let other = matches!(b.of, Of::Member(k, _) if Some(k) != self.d.of);
            other && of(0)[0] < 0.0 && of(0)[1] > 0.0 && of(1)[0] < -half
        };
        if self.bodies.iter().any(goes_by) {
            let mid = long / 2.0;
            main.hidden.push([on(mid, 0.0), on(mid, high)]);
        }
        let x = bolts
            .iter()
            .map(|b| b.a[0])
            .fold(f64::MIN, |m, x| if x < 0.0 { m.max(x) } else { m });
        let x = if x > f64::MIN { x } else { -long / 4.0 };
        let y = |v: f64| point(0.0, v, 0.0);
        let sides = self.points(|o| matches!(o, Of::Thing(..)));
        let sy = span(sides.into_iter(), 1);
        let second =
            View::along(x).row(Side::Below, 0, vec![y(sy[0]), y(-half), y(half), y(sy[1])]);
        vec![main, second]
    }

    /// The plane right before the covers of a hip or of a valley: the short rafters that end at
    /// them are cut there, they would hide the bolts.
    fn before_covers(&self) -> Option<f64> {
        const BEFORE_MM: f64 = 5.0;
        let short = self
            .bodies
            .iter()
            .any(|b| matches!(b.of, Of::Member(PartKind::Jack, _)));
        let leg = matches!(self.d.of, Some(PartKind::Hip | PartKind::Valley));
        let sides = self.points(|o| matches!(o, Of::Thing(..)));
        (leg && short).then(|| span(sides.into_iter(), 1)[0] - BEFORE_MM)
    }

    /// The same where steel plates are cut to the bend: each half along its own edge.
    fn at_bent_covers(&self, c: &Thing) -> Vec<View> {
        let own = self.bodies.iter().filter(|b| {
            matches!(b.of, Of::Thing(What::Cover, _))
                || matches!(b.of, Of::Member(k, _) if k != PartKind::Purlin)
        });
        let all: Vec<P3> = own
            .flat_map(|b| b.solid.faces.iter().flatten())
            .copied()
            .collect();
        let mut main = View::side(self.before_covers());
        let mut long = 0.0;
        for (i, k) in [(0usize, 1usize), (1, 2)] {
            let (a, b) = (c.face[i], c.face[k]);
            let d = sub(b, a);
            long = dot(d, d).sqrt();
            let way = d.map(|v| v / long);
            let up = [-way[2], 0.0, way[0]];
            let on = |s: f64, h: f64| [0, 1, 2].map(|k| a[k] + way[k] * s + up[k] * h);
            let near = |v: P3| all.iter().map(|p| dot(sub(*p, a), v)).fold(0.0, f64::min);
            main = main.sized(vec![a, b], way, on(0.0, near(up)), up.map(|c| -c));
            if i == 0 {
                // Along its end, that is square to neither of its halves.
                let end = sub(c.face[5], a);
                let up = end.map(|v| v / dot(end, end).sqrt());
                let way = [up[2], 0.0, -up[0]];
                let from = [0, 1, 2].map(|k| a[k] + way[k] * near(way));
                main = main.sized(vec![a, c.face[5]], up, from, way.map(|c| -c));
            }
        }
        let half = self.half();
        let y = |v: f64| point(0.0, v, 0.0);
        let sy = span(self.points(|o| matches!(o, Of::Thing(..))).into_iter(), 1);
        let second = View::along(-long / 2.0).row(
            Side::Below,
            0,
            vec![y(sy[0]), y(-half), y(half), y(sy[1])],
        );
        vec![main, second]
    }

    fn show(&self, view: View, told: Option<&mut Vec<String>>) -> Shown {
        let of = |b: &Body| match b.of {
            Of::Member(..) if view.bare => Solid::default(),
            Of::Batten if !view.laid && self.d.kind != JointKind::Batten => Solid::default(),
            _ => b.solid.clone(),
        };
        let solids: Vec<Solid> = self.bodies.iter().map(of).collect();
        let mut seen = look(&solids, &view.eye, view.cut, 1e6);
        self.join_halves(&view, &mut seen);
        let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
        for p in seen.strokes.iter().flat_map(|s| [s.a, s.b]) {
            for k in 0..2 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        let (lo, hi) = (lo.map(|v| v * view.small), hi.map(|v| v * view.small));
        let aims = match told {
            Some(told) => self.notes(&view, &seen, [lo, hi], told),
            None => Vec::new(),
        };
        Shown {
            view,
            seen,
            lo,
            hi,
            aims,
            notes: Vec::new(),
            words: Vec::new(),
            crossed: false,
            aslant: false,
            at: [0.0; 2],
        }
    }

    /// The two halves of one board that ends in a point are cut as one.
    fn join_halves(&self, view: &View, seen: &mut Seen) {
        let Some(cut) = view.cut else { return };
        let member = |n: usize| match self.bodies[n].of {
            Of::Member(_, i) => Some(i),
            _ => None,
        };
        let eye = &view.eye;
        let on = |p: P2, [a, side]: [P3; 2]| {
            let q = [0, 1, 2].map(|k| {
                eye.from[k] + eye.right[k] * p[0] + eye.up[k] * p[1] + eye.toward()[k] * cut
            });
            dot(sub(q, a), side).abs() < 0.1
        };
        let same = |a: P2, b: P2| far(a, b) < 0.1;
        let all = seen.strokes.clone();
        seen.strokes.retain(|s| {
            let Some(own) = member(s.of).filter(|_| s.cut) else {
                return true;
            };
            let Some(middle) = self.middle(own) else {
                return true;
            };
            let between = on(s.a, middle) && on(s.b, middle);
            !between
                || !all.iter().any(|o| {
                    let turned =
                        same(o.a, s.b) && same(o.b, s.a) || same(o.a, s.a) && same(o.b, s.b);
                    o.cut && o.of != s.of && member(o.of) == Some(own) && turned
                })
        });
    }

    /// The places on the paper a note about these bodies may point at, the best first: where they
    /// are seen, near to the right, and others apart from it.
    fn aim(&self, seen: &Seen, frame: [P2; 2], pick: &dyn Fn(Of) -> bool) -> Vec<P2> {
        let all = self.aimed(seen, frame, pick);
        all.into_iter().map(|a| a.0).collect()
    }

    /// The same with the bodies that are there.
    fn aimed(&self, seen: &Seen, [lo, hi]: [P2; 2], pick: &dyn Fn(Of) -> bool) -> Vec<(P2, usize)> {
        const STEPS: i32 = 90;
        /// So many steps between two of them, and no more than so many: first far apart, then
        /// between those.
        const APART: [(i32, usize); 2] = [(6, 20), (2, 60)];
        let mut all: Vec<(f64, [i32; 2], P2)> = Vec::new();
        let step = [0, 1].map(|k| (hi[k] - lo[k]) / f64::from(STEPS));
        for i in 0..STEPS {
            for j in 0..STEPS {
                let p = [
                    lo[0] + step[0] * (f64::from(i) + 0.5),
                    lo[1] + step[1] * (f64::from(j) + 0.5),
                ];
                let own = |p: P2| seen.front(p).is_some_and(|(n, _)| pick(self.bodies[n].of));
                if !own(p) {
                    continue;
                }
                // Well inside it, as far to the right as it is seen.
                let d = [step[0] * 1.5, step[1] * 1.5];
                let around = [[d[0], 0.0], [-d[0], 0.0], [0.0, d[1]], [0.0, -d[1]]];
                let deep = around.iter().filter(|o| own(plus(p, **o, 1.0))).count();
                let right = (p[0] - lo[0]) / (hi[0] - lo[0]).max(1.0);
                all.push((deep as f64 + right * 1.5, [i, j], p));
            }
        }
        if all.is_empty() {
            // A thin one: the middle of its longest line.
            let own = seen.strokes.iter().filter(|s| pick(self.bodies[s.of].of));
            let long = own.max_by(|a, b| far(a.a, a.b).total_cmp(&far(b.a, b.b)));
            let on = |s: &Stroke, k: f64| [0, 1].map(|c| s.a[c] * (1.0 - k) + s.b[c] * k);
            let along = [0.5, 0.3, 0.7, 0.15, 0.85];
            return long.map_or(Vec::new(), |s| along.map(|k| (on(s, k), s.of)).to_vec());
        }
        all.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut out: Vec<([i32; 2], P2)> = Vec::new();
        for (apart, most) in APART {
            for (_, on, p) in &all {
                let near = |o: &[i32; 2]| (0..2).all(|c| (o[c] - on[c]).abs() < apart);
                if out.len() < most && !out.iter().any(|(o, _)| near(o)) {
                    out.push((*on, *p));
                }
            }
        }
        let body = |p: P2| seen.front(p).map(|(n, _)| (p, n));
        out.into_iter().filter_map(|(_, p)| body(p)).collect()
    }

    /// What everything is, each told once, in the first view it is seen in.
    fn notes(
        &self,
        view: &View,
        seen: &Seen,
        frame: [P2; 2],
        told: &mut Vec<String>,
    ) -> Vec<Aimed> {
        let w = words();
        let mut out: Vec<Aimed> = Vec::new();
        // Members by their mark, for each kind the one the note points at; both of those that
        // come to a hip.
        let mut kinds: BTreeMap<(PartKind, &str), usize> = BTreeMap::new();
        for i in &self.d.members {
            let m = &self.frame.members[*i];
            if let Some((_, kind)) = self.made(&m.mark) {
                let each = self.d.kind == JointKind::Jack && kind == PartKind::Jack;
                let mark = if each { m.mark.as_str() } else { "" };
                kinds.entry((kind, mark)).or_insert(*i);
            }
        }
        let mut marks: Vec<String> = Vec::new();
        for ((kind, one), i) in kinds {
            let key = format!("{kind:?}{one}");
            if told.contains(&key) {
                continue;
            }
            let pick = move |o: Of| matches!(o, Of::Member(k, n) if k == kind && (one.is_empty() || n == i));
            let mut all = self.aimed(seen, frame, &pick);
            let Some(Of::Member(_, n)) = all.first().map(|a| self.bodies[a.1].of) else {
                continue;
            };
            // Only at the one whose mark it tells.
            all.retain(|a| matches!(self.bodies[a.1].of, Of::Member(_, i) if i == n));
            told.push(key);
            marks.push(format!("{MARK}{}", self.frame.members[n].mark));
            let at = all.into_iter().map(|a| a.0).collect();
            out.extend(self.member_told(kind, n).and_then(|text| aimed(at, text)));
        }
        told.extend(marks);
        let mut put = |key: String, at: Vec<P2>, text: [String; 2]| {
            if text[0].is_empty() || at.is_empty() || told.contains(&key) {
                return;
            }
            told.push(key);
            out.extend(aimed(at, text));
        };
        // A member that is told as its pieces.
        if let (Some(made), Some(kind)) = (&self.d.made, self.d.of) {
            let own =
                |i: usize| self.d.things[i].what == What::Board && self.d.things[i].t_mm.is_none();
            let pick = move |o: Of| matches!(o, Of::Thing(_, i) if own(i));
            if self.bodies.iter().any(|b| pick(b.of)) {
                let spliced =
                    |p: &&Part| p.kind == kind && p.made == *made && !p.splices_mm.is_empty();
                let mark = self
                    .frame
                    .parts
                    .iter()
                    .find(spliced)
                    .map_or("", |p| &p.mark);
                let text = [
                    format!("{} {mark}", w.part(kind, self.frame.material)),
                    w.made(made),
                ];
                put("pieces".into(), self.aim(seen, frame, &pick), text);
            }
        }
        if let Some(b) = self.frame.parts.iter().find(|p| p.kind == PartKind::Batten) {
            let step = ("step", self.frame.batten_step_mm.to_string());
            let text = w.told("batten", &[("made", w.made(&b.made)), step]);
            put(
                "batten".into(),
                self.aim(seen, frame, &|o| o == Of::Batten),
                text,
            );
        }
        for what in [
            What::Concrete,
            What::Angle,
            What::Board,
            What::Cover,
            What::Base,
            What::Back,
            What::Side,
            What::Seat,
            What::Cap,
            What::Bent,
            What::Shelf,
            What::Gusset,
            What::Rib,
            What::Cleat,
            What::Lookout,
            What::Barge,
        ] {
            let covers = matches!(what, What::Board | What::Cover);
            let last = match (what, self.d.kind) {
                (What::Angle, JointKind::Middle) => self.legs(),
                _ => usize::MAX,
            };
            let pick = move |o: Of| {
                let nth = |i: usize| {
                    let before = &self.d.things[..i];
                    before.iter().filter(|t| t.what == what).count()
                };
                let whole = |t: &Thing| t.t_mm.is_some() && t.next.is_none();
                let own = |i: usize| (!covers || whole(&self.d.things[i])) && nth(i) < last;
                matches!(o, Of::Thing(w, i) if w == what && own(i))
            };
            if !self.bodies.iter().any(|b| pick(b.of)) {
                continue;
            }
            put(
                format!("{what:?}"),
                self.aim(seen, frame, &pick),
                self.told(w, what),
            );
        }
        // The covers of the leg a short rafter comes to.
        let beside = |t: &Thing| t.what == What::Board && t.next.is_some();
        if let Some(t) = self.d.things.iter().find(|t| beside(t)) {
            let pick = |o: Of| matches!(o, Of::Thing(_, i) if beside(&self.d.things[i]));
            let sizes = [
                ("t", mm(t.t_mm.unwrap_or(0.0))),
                ("high", mm(plate_size(t)[0])),
            ];
            let text = w.told("board_beside", &sizes);
            put("beside".into(), self.aim(seen, frame, &pick), text);
        }
        if self.d.kind == JointKind::Middle {
            // Those of the post under the purlin.
            let next = |i: &usize| {
                let t = &self.d.things[*i];
                t.what == What::Angle && t.next.is_some()
            };
            let rest: Vec<usize> = (0..self.d.things.len()).filter(next).collect();
            let on = Some(PartKind::Purlin);
            let head = self
                .frame
                .joints
                .iter()
                .find(|j| j.kind == JointKind::PostTop && j.of == on);
            if let (Some(j), false) = (head, rest.is_empty()) {
                let two = [PartKind::Post, PartKind::Purlin];
                let two = two.map(|k| w.part(k, self.frame.material));
                put(
                    "post".into(),
                    self.aim(
                        seen,
                        frame,
                        &|o| matches!(o, Of::Thing(_, i) if rest.contains(&i)),
                    ),
                    angles_told(w, &j.held, two, rest.len() / 2),
                );
            }
        }
        for what in [PinKind::Bolt, PinKind::Stud, PinKind::Bar] {
            let at = self.pins(what).filter_map(|p| self.pin_at(view, seen, p));
            // The one farthest to the right first.
            let at = from_right(at.collect());
            let mut text = self.pin_told(w, what);
            let sunk = |b: &Pin| self.sunk(view, seen, b);
            if what == PinKind::Bolt && self.pins(what).any(sunk) {
                let [sunk, _] = w.told("sunk", &[]);
                text[1] = format!("{}\n{sunk}", text[1]);
            }
            put(format!("{what:?}"), at, text);
        }
        if let Some(s) = self.d.seams.first() {
            // The middle of one, or where the plane goes through it; then along them.
            let on = |along: f64| {
                let all = self
                    .d
                    .seams
                    .iter()
                    .map(|s| [s.a, s.b].map(|p| view.eye.see(p)));
                let at = all.filter_map(|[a, b]| {
                    let cut = view.cut.filter(|c| (a[2] - c) * (b[2] - c) < 0.0);
                    let k = cut.map_or(along, |c| (c - a[2]) / (b[2] - a[2]));
                    let at = [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * k);
                    let before = view.cut.is_some_and(|c| at[2] > c + NEAR_CUT_MM);
                    let drawn = cut.is_some() || !before && seen.shows(at);
                    drawn.then_some([at[0], at[1]])
                });
                from_right(at.collect())
            };
            let at = [0.5, 0.3, 0.7, 0.15, 0.85].map(on).concat();
            let text = w.told("weld", &[("leg", mm(s.leg_mm))]);
            put("weld".into(), at, text);
        }
        out
    }

    /// Whether a bolt through the covers of a leg has its washer under a short rafter that ends at
    /// them, and is cut right before them.
    fn sunk(&self, view: &View, seen: &Seen, b: &Pin) -> bool {
        if !matches!(self.d.kind, JointKind::Break | JointKind::Splice) || view.cut.is_none() {
            return false;
        }
        let short = |n: usize| matches!(self.bodies[n].of, Of::Member(PartKind::Jack, _));
        let rings = seen.cuts.iter().filter(|c| short(c.0)).map(|c| &c.1);
        let (at, room) = (view.eye.flat(b.a), 1.3 * b.d_mm);
        rings.into_iter().any(|ring| {
            let next = ring.iter().cycle().skip(1);
            let off = ring.iter().zip(next).map(|(p, q)| {
                let (d, long) = ([q[0] - p[0], q[1] - p[1]], far(*p, *q).max(1e-6));
                ((at[0] - p[0]) * d[1] - (at[1] - p[1]) * d[0]) / long
            });
            // To the left of all its sides, or to the right, it is inside of it.
            let [lo, hi] = off.fold([f64::MAX, f64::MIN], |[lo, hi], v| [lo.min(v), hi.max(v)]);
            hi < room || lo > -room
        })
    }

    /// The words of a member: what it is with its mark, and its section.
    fn member_told(&self, kind: PartKind, n: usize) -> Option<[String; 2]> {
        let w = words();
        let m = &self.frame.members[n];
        let (made, _) = self.made(&m.mark)?;
        let mut under = w.of_stock(kind, made);
        if let Some(notch) = self.notch(m, made) {
            under = format!("{under}\n{notch}");
        }
        if self.d.kind == JointKind::PostFoot && self.askew().is_some() {
            under = format!("{under}\n{}", w.cut("askew", &[]));
        }
        // Wood on concrete, told where a joint shows both.
        let on = self.d.things.iter().any(|t| t.what == What::Concrete);
        if kind == PartKind::Plate && on {
            under = format!("{under}\n{}", w.cut("damp", &[]));
        }
        let over = format!("{} {}", w.part(kind, self.frame.material), m.mark);
        Some([over, under])
    }

    /// How long and how deep a rafter is cut where it lies on what this joint is of.
    fn notch(&self, m: &Member, made: &Made) -> Option<String> {
        if !matches!(
            self.d.kind,
            JointKind::Eaves | JointKind::Beam | JointKind::Middle
        ) {
            return None;
        }
        let w = Way::of(m);
        let d = sub(self.d.at.map(|v| v as f64), w.a);
        let at = (d[0] * w.along[0] + d[1] * w.along[1]) * w.steep();
        let all = shape(m, made).seats.into_iter();
        let off = |s: &[f64; 3]| (s[0] + s[1] / 2.0 - at).abs();
        let own = all.min_by(|a, b| off(a).total_cmp(&off(b)))?;
        let sizes = [("long", mm(own[1])), ("deep", mm(own[2]))];
        (off(&own) < 300.0).then(|| words().cut("notch", &sizes))
    }

    /// Where a pin is on the paper, when it is drawn in this view.
    fn pin_at(&self, view: &View, seen: &Seen, p: &Pin) -> Option<P2> {
        let (a, b) = (view.eye.see(p.a), view.eye.see(p.b));
        let flat = [b[0] - a[0], b[1] - a[1]];
        if (flat[0] * flat[0] + flat[1] * flat[1]).sqrt() < 1.0 {
            let near = if a[2] > b[2] { a } else { b };
            return seen.shows(near).then_some([a[0], a[1]]);
        }
        // One that goes into the paper at a slant is not drawn.
        let slanted = (a[2] - b[2]).abs() > 1.0;
        let on = [(a[0] * 3.0 + b[0]) / 4.0, (a[1] * 3.0 + b[1]) / 4.0];
        let drawn = view.cut.is_some_and(|c| (c - a[2]).abs() < NEAR_CUT_MM);
        (drawn && !slanted).then_some(on)
    }

    fn held(&self) -> &'a [Fix] {
        self.joint.map_or(&[], |j| &j.held)
    }

    /// How many legs of angles are those of this joint: they are told before all others.
    fn legs(&self) -> usize {
        let own = |t: &&Thing| t.what == What::Angle && t.next.is_none();
        self.d.things.iter().filter(own).count()
    }

    /// The words of a thing: what it is and its sizes.
    fn told(&self, w: &Words, what: What) -> [String; 2] {
        let mut all = self.things(what);
        let Some((t, points)) = all.next() else {
            return Default::default();
        };
        let count = 1 + all.count();
        let n = count;
        let mut size = [0, 1, 2].map(|k| {
            let [a, b] = span(points.iter().copied(), k);
            b - a
        });
        let thick = t.t_mm.unwrap_or(0.0);
        let flat = plate_size(t);
        size.sort_by(f64::total_cmp);
        let n_ = |v: usize| ("n", v.to_string());
        match what {
            What::Concrete => {
                // As high over the zero of the house as all of them are.
                let top = span(points.iter().copied(), 2)[1] + self.d.at[2] as f64;
                match self.tops.iter().find(|l| (*l - top).abs() < 1.0) {
                    Some(l) => w.told("concrete_at", &[("level", metres(*l))]),
                    None => w.told("concrete", &[]),
                }
            }
            What::Angle => {
                let part = |k: PartKind| w.part(k, self.frame.material);
                let rafter = match self.d.of {
                    Some(PartKind::Edge) => part(PartKind::Edge),
                    _ => part(PartKind::Rafter),
                };
                let [one, two] = match self.d.kind {
                    JointKind::Ridge if self.things(What::Board).next().is_some() => {
                        [w.head("cover"), part(PartKind::Ridge)]
                    }
                    JointKind::Ridge => [rafter, part(PartKind::Ridge)],
                    JointKind::Jack => {
                        [PartKind::Jack, self.d.of.unwrap_or(PartKind::Hip)].map(part)
                    }
                    JointKind::Middle => [rafter, part(PartKind::Purlin)],
                    JointKind::PostTop | JointKind::PostFoot => {
                        [PartKind::Post, self.d.of.unwrap_or(PartKind::Purlin)].map(part)
                    }
                    _ => [rafter, part(PartKind::Plate)],
                };
                // Under a purlin on a post are those of the post too.
                let count = if self.d.kind == JointKind::Middle {
                    self.legs()
                } else {
                    count
                };
                angles_told(w, self.held(), [one, two], count / 2)
            }
            What::Board | What::Cover => {
                let butt = |f: &Fix| matches!(f, Fix::WeldPlates { butt: true, .. });
                let fitted = |f: &Fix| matches!(f, Fix::Covers { fitted: true, .. });
                let k = match what {
                    What::Board if self.d.kind == JointKind::Jack => "offcut",
                    What::Board => "boards",
                    _ if self.held().iter().any(butt) => "covers_butt",
                    _ if self.held().iter().any(fitted) => "covers_fitted",
                    _ => "covers",
                };
                let n = self
                    .d
                    .things
                    .iter()
                    .filter(|o| o.what == what && o.t_mm.is_some())
                    .count();
                if thick == 0.0 {
                    return Default::default();
                }
                let sizes = [
                    n_(n),
                    ("t", mm(thick)),
                    ("high", mm(flat[0])),
                    ("long", mm(flat[1])),
                ];
                w.told(k, &sizes)
            }
            What::Lookout | What::Barge => {
                let kind = if what == What::Lookout {
                    PartKind::Lookout
                } else {
                    PartKind::Barge
                };
                let Some(p) = self.frame.parts.iter().find(|p| p.kind == kind) else {
                    return Default::default();
                };
                let name = format!("{} {}", w.part(kind, self.frame.material), p.mark);
                let held = self
                    .held()
                    .iter()
                    .map(|f| w.fix(f))
                    .collect::<Vec<_>>()
                    .join("; ");
                let step = ("step", self.frame.batten_step_mm.to_string());
                let k = if what == What::Lookout {
                    "lookout"
                } else {
                    "barge"
                };
                w.told(
                    k,
                    &[
                        ("name", name),
                        ("made", w.made(&p.made)),
                        step,
                        ("held", held),
                    ],
                )
            }
            What::Side | What::Bent | What::Shelf => {
                let k = match what {
                    What::Side => "side",
                    What::Bent => "bent",
                    // Of a hanger.
                    _ if self.d.kind == JointKind::Jack => "shelf_alone",
                    _ => "shelf",
                };
                // By their sizes: those at the hips, and those at the ridge.
                let by = by_size(self.things(what).map(|t| t.0));
                let each = by.iter().map(|([t, wide, long], n)| {
                    let sizes = [("t", t), ("wide", wide), ("long", long)];
                    let [t, wide, long] = sizes.map(|(k, v)| (k, v.to_string()));
                    w.told(k, &[n_(*n as usize), t, wide, long])
                });
                let each: Vec<[String; 2]> = each.collect();
                let over: Vec<&str> = each.iter().map(|t| t[0].as_str()).collect();
                [
                    over.join("\n"),
                    each.first().map(|t| t[1].clone()).unwrap_or_default(),
                ]
            }
            _ => {
                let k = match what {
                    What::Base => "base",
                    What::Back => "back",
                    What::Seat => "seat",
                    What::Cap => "cap",
                    What::Gusset => "gusset",
                    What::Rib => "rib",
                    What::Cleat => "cleat",
                    _ => "cast",
                };
                // Those of a plate on wood, all alike.
                let mut screws = self.pins(PinKind::Screw).peekable();
                let one = screws.peek().map_or([0.0; 2], |p| [p.d_mm, p.long()]);
                let count = match what {
                    What::Back => screws.count() / n.max(1),
                    _ => n,
                };
                let sizes = [
                    n_(count),
                    ("t", mm(thick)),
                    ("wide", mm(flat[0])),
                    ("long", mm(flat[1])),
                    ("leg", mm(cleat_size(t)[0])),
                    ("d", mm(one[0])),
                    ("l", mm(one[1])),
                ];
                w.told(k, &sizes)
            }
        }
    }

    fn pin_told(&self, w: &Words, what: PinKind) -> [String; 2] {
        let all: Vec<&Pin> = self.pins(what).collect();
        let Some(p) = all.first() else {
            return Default::default();
        };
        let n = ("n", all.len().to_string());
        let d = ("d", mm(p.d_mm));
        match what {
            PinKind::Bolt => {
                // By their lengths: two washers, the nut and its thread over what they join.
                let mut by: BTreeMap<[i64; 2], usize> = BTreeMap::new();
                for p in &all {
                    let key = [p.d_mm as i64, bolt_length(p.long(), p.d_mm)];
                    *by.entry(key).or_default() += 1;
                }
                let each = by.iter().map(|([d, l], n)| {
                    let sizes = [
                        ("d", d.to_string()),
                        ("l", l.to_string()),
                        ("n", n.to_string()),
                    ];
                    w.told("bolt", &sizes)
                });
                let lines: Vec<String> = each.map(|t| t[0].clone()).collect();
                [lines.join("\n"), w.told("bolt", &[n, d])[1].clone()]
            }
            PinKind::Stud => {
                let step = self
                    .frame
                    .joints
                    .iter()
                    .flat_map(|j| &j.held)
                    .find_map(|f| match f {
                        Fix::Studs { step_mm, .. } => Some(*step_mm),
                        _ => None,
                    });
                let k = match (self.d.kind, step) {
                    (JointKind::Eaves | JointKind::Beam, Some(_))
                        if self.d.of != Some(PartKind::Girder) =>
                    {
                        "stud_row"
                    }
                    _ => "stud",
                };
                let step = ("step", step.unwrap_or(0).to_string());
                w.told(k, &[n, d, ("deep", mm(-p.b[2])), step])
            }
            _ => {
                let bars = Pin::bars(&self.d.pins);
                let parts = bars[0].iter().map(|p| mm(p.long()));
                let l = parts.collect::<Vec<_>>().join("+");
                w.told("bar", &[("n", bars.len().to_string()), d, ("l", l)])
            }
        }
    }

    /// Draws it with its number, its lower left corner at `at`.
    pub fn draw(&self, p: &mut Paper, at: P2, number: &str) {
        let k = p.scale;
        let more = (self.title.len() - 1) as f64 * TITLE_ROW * style().letters_mm.head;
        let head = [at[0] + 1.0 * k, at[1] + (self.size[1] - 7.0 - more) * k];
        p.head(head, number, &self.title, &format!("1:{}", k as i64));
        let mut letter = b'A';
        for s in &self.shown {
            let zero = plus(at, s.at, 1.0);
            let small = s.view.small;
            let on = |q: P2| plus(zero, q, small);
            self.strokes(p, s, &on);
            for pin in &self.d.pins {
                if pin.what == PinKind::Bar {
                    if let (true, Some(pin)) = (small == 1.0, self.broken_bar(pin)) {
                        self.bar(p, s, &on, &pin);
                    }
                } else if small == 1.0 {
                    self.pin(p, s, &on, pin);
                } else {
                    self.head_of(p, s, &on, pin);
                }
            }
            self.seams(p, s, &on);
            self.sizes(p, s, &on);
            for word in &s.words {
                let high = style().letters_mm.usual;
                let stand = crate::paper::Stand::Left;
                if let Some((to, from, long)) = word.shelf {
                    let end = [word.at[0] + long, word.at[1]];
                    p.line(on(to), on(from), "TEXT", Ink::Thin);
                    p.line(on(word.at), on(end), "TEXT", Ink::Thin);
                    p.dot(on(to));
                    let over = plus(word.at, [0.4, 0.7], k);
                    p.text(&word.text, on(over), high, stand, "TEXT");
                } else {
                    p.text_along(&word.text, on(word.at), high, word.read, stand);
                }
            }
            for ends in &s.view.hidden {
                let [a, b] = ends.map(|q| on(s.view.eye.flat(q)));
                p.line(a, b, "HIDDEN", Ink::Thin);
            }
            for ends in &s.view.axes {
                let [a, b] = ends.map(|q| on(s.view.eye.flat(q)));
                let long = far(a, b).max(1.0);
                let over = [0, 1].map(|c| (b[c] - a[c]) / long * 2.0 * k);
                p.axis(plus(a, over, -1.0), plus(b, over, 1.0));
            }
            let notes = s.notes.iter().map(|n| Note {
                at: on(n.at),
                ..n.clone()
            });
            let notes: Vec<Note> = notes.collect();
            p.notes(&notes, zero[0] + s.column(k), true);
            if let (Some(m), Some(c)) = (s.view.marked, s.view.cut) {
                let name = char::from(letter).to_string();
                letter += 1;
                self.cut_marks(p, m, plus(at, self.shown[m].at, 1.0), s, c, &name);
                let text = format!("{name}\u{2013}{name}");
                let mid = plus(zero, self.over(s, &text, 3.5, k), 1.0);
                p.text(&text, mid, 3.5, crate::paper::Stand::Middle, "TEXT");
            } else if !s.view.name.is_empty() {
                let text = s.view.title();
                let mid = plus(zero, self.over(s, &text, NAME_MM, k), 1.0);
                p.text(&text, mid, NAME_MM, crate::paper::Stand::Middle, "TEXT");
            }
        }
    }

    /// The middle of the foot of the name of a view, with letters so high, over that: over the
    /// middle of the view, or as near to that as the numbers of its sizes leave it room.
    fn over(&self, s: &Shown, name: &str, high: f64, k: f64) -> P2 {
        const STEP_MM: f64 = 0.5;
        const STEPS: i32 = 24;
        let foot = s.hi[1] + (s.beside(Side::Above, k) + 2.0) * k;
        let mid = (s.lo[0] + s.hi[0]) / 2.0;
        let mut taken = Taken::default();
        for (points, way, on) in self.rows(s, k) {
            for b in number_boxes(&points, way, on, k, (false, &[])) {
                taken.take([b[0], b[1]], [b[2], b[3]]);
            }
        }
        let half = wide(name) * high * k / 2.0;
        let free = |x: &f64| {
            let own = [x - half, foot, x + half, foot + high * k];
            taken.covered(&[own]) == 0
        };
        let places = (0..=STEPS).flat_map(|i| [-i, i]);
        let mut places = places.map(|i| mid + f64::from(i) * STEP_MM * k);
        [places.find(free).unwrap_or(mid), foot]
    }

    /// Whether a body is broken off along a line of a view: the point of the line of the break
    /// nearest to the middle of the paper, one for all bodies, and the way out.
    fn broken_off(&self, s: &Shown, t: &Stroke) -> Option<(P2, P2)> {
        let e = &s.view.eye;
        self.bodies[t.of].ends.iter().find_map(|[at, out]| {
            let n = e.across(*out);
            let edge = dot(*out, e.toward()).abs() < 1e-6;
            let level = dot(*at, *out);
            let c = n.map(|v| v * level);
            let off = |q: P2| ((q[0] - c[0]) * n[0] + (q[1] - c[1]) * n[1]).abs();
            (edge && off(t.a) < 0.6 && off(t.b) < 0.6).then_some((c, n))
        })
    }

    /// The lines of a view, the hatches of what is cut and the breaks.
    fn strokes(&self, p: &mut Paper, s: &Shown, on: &dyn Fn(P2) -> P2) {
        for (n, ring) in &s.seen.cuts {
            let ring: Vec<P2> = ring.iter().map(|q| on(*q)).collect();
            let steel = self.frame.parts[0].made.t_mm.is_some();
            let fill = match self.bodies[*n].of {
                Of::Thing(What::Concrete, _) => Fill::Concrete,
                Of::Thing(What::Board, _) => Fill::Wood,
                Of::Thing(What::Lookout | What::Barge, _) | Of::Batten if !steel => Fill::Wood,
                Of::Thing(..) | Of::Batten => Fill::Solid,
                Of::Member(kind, _) => match self.frame.parts.iter().find(|x| x.kind == kind) {
                    Some(part) if part.made.t_mm.is_some() => Fill::Solid,
                    _ => Fill::Wood,
                },
            };
            p.fill(&ring, fill);
        }
        // Where the bodies are broken off, by the line of the break on the paper: a point of it,
        // its way, and from where to where each of them reaches along that.
        type Break = ([i64; 4], P2, P2, Vec<[f64; 2]>);
        let mut breaks: Vec<Break> = Vec::new();
        for t in &s.seen.strokes {
            let Some((c, n)) = self.broken_off(s, t) else {
                let (layer, ink) = self.pen(self.bodies[t.of].of, t.cut);
                p.line(on(t.a), on(t.b), layer, ink);
                continue;
            };
            let way = [-n[1], n[0]];
            let along = |q: P2| (q[0] - c[0]) * way[0] + (q[1] - c[1]) * way[1];
            let ends = [along(t.a).min(along(t.b)), along(t.a).max(along(t.b))];
            let level = c[0] * n[0] + c[1] * n[1];
            let key = [n[0], n[1], level, 0.0].map(|v| (v * 100.0).round() as i64);
            match breaks.iter_mut().find(|b| b.0 == key) {
                Some(b) => b.3.push(ends),
                None => breaks.push((key, c, way, vec![ends])),
            }
        }
        for (_, c, way, mut ends) in breaks {
            ends.sort_by(|a, b| a[0].total_cmp(&b[0]));
            let mut joined: Vec<[f64; 2]> = Vec::new();
            for e in ends {
                match joined.last_mut() {
                    Some(l) if e[0] <= l[1] + 2.0 => l[1] = l[1].max(e[1]),
                    _ => joined.push(e),
                }
            }
            for [a, b] in joined {
                p.broken(on(plus(c, way, a)), on(plus(c, way, b)));
            }
        }
    }

    fn pen(&self, of: Of, cut: bool) -> (&'static str, Ink) {
        let layer = match of {
            Of::Member(PartKind::Post, _) | Of::Member(..)
                if self.frame.parts[0].made.t_mm.is_some() =>
            {
                "STEEL"
            }
            Of::Batten => "BATTEN",
            Of::Member(..) | Of::Thing(What::Board | What::Lookout | What::Barge, _) => "TIMBER",
            Of::Thing(What::Concrete, _) => "CONC",
            Of::Thing(..) => "STEEL",
        };
        (layer, if cut { Ink::Cut } else { Ink::Seen })
    }

    /// A bolt, a stud or a nail: from its end, or from its side where the plane of the view
    /// goes through it.
    fn pin(&self, p: &mut Paper, s: &Shown, on: &dyn Fn(P2) -> P2, pin: &Pin) {
        let eye = &s.view.eye;
        let (a, b) = (eye.see(pin.a), eye.see(pin.b));
        let flat = [b[0] - a[0], b[1] - a[1]];
        let long = (flat[0] * flat[0] + flat[1] * flat[1]).sqrt();
        let d = pin.d_mm;
        let k = p.scale;
        if long < 1.0 {
            // From its end.
            let near = if a[2] > b[2] { a } else { b };
            let far_end = a[2].min(b[2]);
            let cut = s.view.cut.is_some_and(|c| near[2] > c && far_end < c);
            let [x, y] = on([a[0], a[1]]);
            let shown = if cut {
                true
            } else {
                s.view.cut.is_none_or(|c| near[2] <= c) && s.seen.shows(near)
            };
            if !shown {
                // Under a short rafter it is in dashes: the sizes are of all of them.
                if pin.what == PinKind::Bolt && self.sunk(&s.view, &s.seen, pin) {
                    p.circle([x, y], d / 2.0, "HIDDEN", Ink::Thin);
                    let c = 1.6 * d + 1.0 * k;
                    p.axis([x - c, y], [x + c, y]);
                    p.axis([x, y - c], [x, y + c]);
                }
                return;
            }
            match pin.what {
                PinKind::Nail => p.dot([x, y]),
                PinKind::Screw => {
                    p.dot([x, y]);
                    let c = 1.2 * k;
                    p.axis([x - c, y], [x + c, y]);
                    p.axis([x, y - c], [x, y + c]);
                }
                _ => {
                    let r = 0.9 * d;
                    let hex: Vec<P2> = (0..6)
                        .map(|i| {
                            let t = f64::from(i) * core::f64::consts::FRAC_PI_3;
                            [x + r * libm::cos(t), y + r * libm::sin(t)]
                        })
                        .collect();
                    if !cut {
                        p.path(&hex, true, "BOLT", Ink::Seen);
                    }
                    p.circle([x, y], d / 2.0, "BOLT", Ink::Seen);
                    let c = 1.6 * d + 1.0 * k;
                    p.axis([x - c, y], [x + c, y]);
                    p.axis([x, y - c], [x, y + c]);
                }
            }
            return;
        }
        let slanted = (a[2] - b[2]).abs() > 1.0;
        // How far from the plane it is; nothing of it is drawn where the plane leaves it out.
        let off = s.view.cut.map(|c| c - a[2]);
        if off.is_some_and(|o| o < -NEAR_CUT_MM) && !slanted {
            return;
        }
        let way = [flat[0] / long, flat[1] / long];
        let up = [-way[1], way[0]];
        let at = |x: f64, y: f64| on(plus(plus([a[0], a[1]], way, x), up, y));
        let near = off.is_some_and(|o| o.abs() < NEAR_CUT_MM) && !slanted;
        match pin.what {
            PinKind::Nail | PinKind::Screw => {
                if near {
                    p.line(at(0.0, 0.0), at(long, 0.0), "BOLT", Ink::Seen);
                    p.line(at(0.0, -d), at(0.0, d), "BOLT", Ink::Seen);
                }
            }
            PinKind::Bolt => {
                let rect =
                    |x: [f64; 2], h: f64| [at(x[0], -h), at(x[1], -h), at(x[1], h), at(x[0], h)];
                let shows = |x: f64| {
                    let t = x / long;
                    let q = [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t);
                    near || s.seen.shows(q) && !slanted
                };
                const WASHER: f64 = 3.0;
                let nut = 0.8 * d;
                if shows(-WASHER) {
                    p.path(&rect([-WASHER, 0.0], 1.3 * d), true, "BOLT", Ink::Seen);
                    p.path(
                        &rect([-WASHER - 0.65 * d, -WASHER], 0.85 * d),
                        true,
                        "BOLT",
                        Ink::Seen,
                    );
                }
                if shows(long + WASHER) {
                    p.path(
                        &rect([long, long + WASHER], 1.3 * d),
                        true,
                        "BOLT",
                        Ink::Seen,
                    );
                    let out = long + WASHER;
                    p.path(&rect([out, out + nut], 0.85 * d), true, "BOLT", Ink::Seen);
                    p.path(
                        &rect([out + nut, out + nut + 5.0], d / 2.0),
                        true,
                        "BOLT",
                        Ink::Seen,
                    );
                }
                if near {
                    for h in [-d / 2.0, d / 2.0] {
                        p.line(at(0.0, h), at(long, h), "BOLT", Ink::Seen);
                    }
                    let over = 1.6 * d + 1.5 * k;
                    p.axis(at(-over, 0.0), at(long + over, 0.0));
                }
            }
            PinKind::Stud => {
                // The nut on its upper end is where the thread goes on over it.
                let (over, nut) = (12.0, (0.85 * d).round());
                let rect =
                    |x: [f64; 2], h: f64| [at(x[0], -h), at(x[1], -h), at(x[1], h), at(x[0], h)];
                let shown = near || s.seen.shows(a);
                if !shown {
                    return;
                }
                let ink = Ink::Seen;
                p.path(&rect([0.0, over], d / 2.0), true, "BOLT", ink);
                p.path(&rect([over, over + nut], 0.85 * d), true, "BOLT", ink);
                if !near {
                    return;
                }
                for h in [-d / 2.0, d / 2.0] {
                    p.line(at(over + nut, h), at(long, h), "BOLT", ink);
                }
                // A nut with a washer holds its lower end in the concrete.
                let end = long;
                p.path(
                    &rect([end - nut - 6.0, end - 6.0], 0.85 * d),
                    true,
                    "BOLT",
                    ink,
                );
                p.path(
                    &rect([end - nut - 12.0, end - nut - 6.0], 2.0 * d),
                    true,
                    "BOLT",
                    ink,
                );
                p.line(at(end, -d / 2.0), at(end, d / 2.0), "BOLT", ink);
                p.axis(at(-1.5 * k, 0.0), at(long + 1.5 * k, 0.0));
            }
            PinKind::Bar => {}
        }
    }

    /// A bar in the concrete: from above it is under its surface, in dashes.
    fn bar(&self, p: &mut Paper, s: &Shown, on: &dyn Fn(P2) -> P2, pin: &Pin) {
        let eye = &s.view.eye;
        let (a, b) = (eye.flat(pin.a), eye.flat(pin.b));
        let long = far(a, b);
        if long < 1.0 {
            return;
        }
        let layer = if eye.toward()[2] > 0.5 {
            "HIDDEN"
        } else {
            "BOLT"
        };
        let up = [(a[1] - b[1]) / long, (b[0] - a[0]) / long];
        for h in [-pin.d_mm / 2.0, pin.d_mm / 2.0] {
            p.line(on(plus(a, up, h)), on(plus(b, up, h)), layer, Ink::Seen);
        }
    }

    /// The head of a bolt and the nut on its other end, or on a stud, as they are seen at a
    /// slant.
    fn head_of(&self, p: &mut Paper, s: &Shown, on: &dyn Fn(P2) -> P2, pin: &Pin) {
        let d = sub(pin.b, pin.a);
        let long = dot(d, d).sqrt();
        if long < 1.0 || !matches!(pin.what, PinKind::Bolt | PinKind::Stud) {
            return;
        }
        let way = d.map(|v| v / long);
        let u = if way[2].abs() > 0.5 { X } else { Z };
        let v = sikkatu_model::solid::cross(way, u);
        let eye = &s.view.eye;
        let ends = [(pin.a, -1.0), (pin.b, 1.0)];
        let count = if pin.what == PinKind::Bolt { 2 } else { 1 };
        for (at, k) in ends.into_iter().take(count) {
            // What stands out toward the eye.
            let out = way.map(|c| c * k);
            if dot(out, eye.toward()) <= 0.0 || !s.seen.shows(eye.see(at)) {
                continue;
            }
            let ring = |r: f64, far: f64| -> Vec<P2> {
                let one = |i: i32| {
                    let t = f64::from(i) * core::f64::consts::FRAC_PI_3;
                    let (sin, cos) = (libm::sin(t) * r, libm::cos(t) * r);
                    let q = [0, 1, 2].map(|c| at[c] + out[c] * far + u[c] * cos + v[c] * sin);
                    on(eye.flat(q))
                };
                (0..6).map(one).collect()
            };
            p.path(&ring(1.4 * pin.d_mm, 1.0), true, "BOLT", Ink::Thin);
            p.path(
                &ring(0.9 * pin.d_mm, 0.7 * pin.d_mm),
                true,
                "BOLT",
                Ink::Seen,
            );
        }
    }

    /// Welds as rows of short lines along the edges.
    fn seams(&self, p: &mut Paper, s: &Shown, on: &dyn Fn(P2) -> P2) {
        for m in &self.d.seams {
            let (a, b) = (s.view.eye.see(m.a), s.view.eye.see(m.b));
            let d = [b[0] - a[0], b[1] - a[1]];
            let long = (d[0] * d[0] + d[1] * d[1]).sqrt();
            if long < 1.0 {
                continue;
            }
            let way = [d[0] / long, d[1] / long];
            let up = [-way[1], way[0]];
            let step = p.mm(0.9);
            let half = p.mm(0.6);
            let n = (long / step).floor() as i64;
            for i in 0..=n {
                let c = plus([a[0], a[1]], way, i as f64 * step);
                // Neither before the plane nor behind another part.
                let near = a[2] + (b[2] - a[2]) * i as f64 * step / long;
                let gone = s.view.cut.is_some_and(|c| near > c + 0.5);
                if gone || !s.seen.shows([c[0], c[1], near + 1.0]) {
                    continue;
                }
                p.line(
                    on(plus(c, up, -half)),
                    on(plus(c, up, half)),
                    "BOLT",
                    Ink::Seen,
                );
            }
        }
    }

    /// What the words on a view keep off at the scale 1:`k`: its lines, its bolts and nails, and
    /// the rows of sizes at a slant.
    fn taken(&self, s: &Shown, notes: &[Aimed], k: f64) -> Taken {
        let eye = &s.view.eye;
        let mut taken = Taken::default();
        for l in &s.seen.strokes {
            taken.line(l.a, l.b);
            if self.broken_off(s, l).is_some() {
                // The sign of a break goes aside from its line.
                let r = [2.2 * k; 2];
                let steps = (far(l.a, l.b) / r[0]).ceil().max(1.0) as i64;
                for i in 0..=steps {
                    let t = i as f64 / steps as f64;
                    let mid = [0, 1].map(|c| l.a[c] + (l.b[c] - l.a[c]) * t);
                    taken.take(plus(mid, r, -1.0), plus(mid, r, 1.0));
                }
            }
        }
        for z in &s.view.sizes {
            // The rows of sizes at a slant with the numbers over them.
            let Sizes::Along(points, way, from, out) = z else {
                continue;
            };
            let (line, way, _) = s.slant(points, from, way, out, k);
            let on: Vec<f64> = points
                .iter()
                .map(|q| {
                    let q = eye.flat(*q);
                    let on = (q[0] - line[0]) * way[0] + (q[1] - line[1]) * way[1];
                    // The line that goes out from it.
                    taken.line(q, plus(line, way, on));
                    on
                })
                .collect();
            let a = on.iter().copied().fold(f64::MAX, f64::min);
            let b = on.iter().copied().fold(f64::MIN, f64::max);
            // A number stands on either side of its line.
            const STEP: f64 = 3.0;
            let steps = ((b - a) / k / STEP).ceil() as i64;
            for i in -2..=steps + 2 {
                let mid = plus(line, way, a + i as f64 * STEP * k);
                let r = [4.0 * k; 2];
                taken.take(plus(mid, r, -1.0), plus(mid, r, 1.0));
            }
            // Those of short ones stand higher.
            let flat: Vec<P2> = points.iter().map(|q| eye.flat(*q)).collect();
            for mid in raised_numbers(&flat, way, line, k) {
                let r = [3.0 * k; 2];
                taken.take(plus(mid, r, -1.0), plus(mid, r, 1.0));
            }
        }
        for pin in &self.d.pins {
            let (a, b) = (eye.flat(pin.a), eye.flat(pin.b));
            let r = pin.d_mm + 2.0 * k;
            let lo = [0, 1].map(|c| a[c].min(b[c]) - r);
            taken.take(lo, [0, 1].map(|c| a[c].max(b[c]) + r));
        }
        let notes: Vec<Note> = notes.iter().map(|n| n.note.clone()).collect();
        for (n, y) in note_places(&notes, k) {
            taken.line(n.at, [s.column(k), y]);
        }
        taken
    }

    /// Those places along a member where all of a word so long and so high is on it, the middle
    /// one first.
    fn along(&self, s: &Shown, n: usize, long: f64, high: f64) -> Vec<(P2, P2)> {
        let m = &self.frame.members[n];
        let Some((made, _)) = self.made(&m.mark) else {
            return Vec::new();
        };
        let w = Way::of(m);
        let mid = |x: f64| w.at(x, 0.0, x * w.tan + made.h_mm / 2.0 * w.steep());
        let [a, b] = [0.0, w.long].map(|x| s.view.eye.flat(self.local(mid(x))));
        let whole = far(a, b);
        if w.long < 1.0 || whole < long {
            return Vec::new();
        }
        let way = [0, 1].map(|c| (b[c] - a[c]) / whole);
        let back = way[0] < -1e-6 || way[0].abs() <= 1e-6 && way[1] < 0.0;
        let read = if back { way.map(|v| -v) } else { way };
        let up = [-read[1], read[0]];
        let own = |q: P2| {
            let seen = s.seen.front(q).map(|(b, _)| self.bodies[b].of);
            matches!(seen, Some(Of::Member(_, own)) if own == n)
        };
        let step = high * 1.6;
        let mut places: Vec<(P2, P2)> = Vec::new();
        for i in 0..(whole / step) as i64 {
            let mid = plus(a, way, i as f64 * step);
            let from = plus(plus(mid, read, -long / 2.0), up, -high / 2.0);
            let mut all = (0..=6).flat_map(|x| [-0.3, 0.5, 1.3].map(|y| (x, y)));
            if all.all(|(x, y)| {
                let along = plus(from, read, long * (f64::from(x) / 5.0 - 0.1));
                own(plus(along, up, high * y))
            }) {
                places.push((from, read));
            }
        }
        let n = places.len();
        let order = (0..n).map(|i| {
            if i % 2 == 0 {
                n / 2 + i / 2
            } else {
                n / 2 - i / 2 - 1
            }
        });
        order.filter_map(|i| places.get(i).copied()).collect()
    }

    /// Places beside a member for a word so long and so high: over its upper edge or under its
    /// lower one, where the member itself is seen and nothing is drawn outside of it, the middle
    /// ones first.
    fn beside(&self, s: &Shown, n: usize, long: f64, high: f64) -> Vec<(P2, P2)> {
        let m = &self.frame.members[n];
        let Some((made, _)) = self.made(&m.mark) else {
            return Vec::new();
        };
        let w = Way::of(m);
        let deep = made.h_mm * w.steep();
        let own = |q: P2| {
            let seen = s.seen.front(q).map(|(b, _)| self.bodies[b].of);
            matches!(seen, Some(Of::Member(_, own)) if own == n)
        };
        let within = |q: P2| (0..2).all(|c| s.lo[c] <= q[c] && q[c] <= s.hi[c]);
        let mut places: Vec<(f64, P2, P2)> = Vec::new();
        for over in [true, false] {
            let edge = |x: f64| w.at(x, 0.0, x * w.tan + if over { deep } else { 0.0 });
            let [a, b] = [0.0, w.long].map(|x| s.view.eye.flat(self.local(edge(x))));
            let whole = far(a, b);
            if w.long < 1.0 || whole < long {
                continue;
            }
            let way = [0, 1].map(|c| (b[c] - a[c]) / whole);
            let read = if way[0] < -1e-6 { way.map(|v| -v) } else { way };
            let up = [-read[1], read[0]];
            // From the edge to the word, and to its line.
            const GAP: f64 = 0.45;
            let foot = if over { GAP } else { -GAP - 1.0 } * high;
            // A cover leaves a narrow strip of it.
            let into = if over { -0.08 } else { 0.08 } * high;
            let step = high * 0.8;
            let mut here: Vec<P2> = Vec::new();
            for i in 0..(whole / step) as i64 {
                let on = plus(plus(a, way, i as f64 * step), read, -long / 2.0);
                let from = plus(on, up, foot);
                let clear = |x: i32| {
                    let along = f64::from(x) / 5.0 * long;
                    let outside =
                        [-0.3, 0.5, 1.3].map(|y| plus(plus(from, read, along), up, high * y));
                    own(plus(plus(on, read, along), up, into))
                        && outside
                            .iter()
                            .all(|q| within(*q) && s.seen.front(*q).is_none())
                };
                if (0..=5).all(clear) {
                    here.push(from);
                }
            }
            let mid = here.len() as f64 / 2.0;
            let here = here.iter().enumerate();
            places.extend(here.map(|(i, q)| ((i as f64 - mid).abs(), *q, read)));
        }
        places.sort_by(|p, q| p.0.total_cmp(&q.0));
        places.into_iter().map(|p| (p.1, p.2)).collect()
    }

    /// Those of these places where the member is not cut: a hatch would go through the word.
    fn whole(&self, s: &Shown, all: &[(P2, P2)], long: f64, high: f64) -> Vec<(P2, P2)> {
        let hatched = |p: P2| {
            let Some(cut) = s.view.cut else { return false };
            let near = s.seen.front(p).map(|f| f.1);
            near.is_some_and(|z| (z - cut).abs() < 0.5)
        };
        let clear = |(at, read): &&(P2, P2)| {
            let mid = plus(*at, *read, long / 2.0);
            !hatched(plus(mid, [-read[1], read[0]], high / 2.0))
        };
        all.iter().filter(clear).copied().collect()
    }

    /// How steep each member is that is seen from its side: along its middle where nothing is
    /// drawn on it, or along one of its edges.
    fn slopes(&self, s: &Shown, k: f64, taken: &mut Taken) -> Vec<Word> {
        let high = style().letters_mm.usual * k;
        let mut out = Vec::new();
        if s.view.eye.up[2] < 0.99 {
            return out;
        }
        let mut told: Vec<i64> = Vec::new();
        for i in &self.d.members {
            let w = Way::of(&self.frame.members[*i]);
            if w.long < 1.0 || w.tan <= 0.0 {
                continue;
            }
            // From its side: as long on the paper as it is.
            let [a, b] =
                [0.0, w.long].map(|x| s.view.eye.flat(self.local(w.at(x, 0.0, x * w.tan))));
            if (far(a, b) / (w.long * w.steep()) - 1.0).abs() > 1e-3 {
                continue;
            }
            let deg = libm::atan2(w.tan, 1.0) * 180.0 / core::f64::consts::PI;
            let key = (deg * 10.0).round() as i64 * if b[0] > a[0] { 1 } else { -1 };
            if told.contains(&key) {
                continue;
            }
            let text = format!("{}\u{b0}", sikkatu_model::lang::num(deg));
            let long = wide(&text) * high;
            let all = self.along(s, *i, long, high);
            let best = self.whole(s, &all, long, high);
            let place = taken.clear(&best, long, high);
            let place = place.or_else(|| taken.clear(&all, long, high));
            let place = place.or_else(|| taken.clear(&self.beside(s, *i, long, high), long, high));
            if let Some((at, read)) = place {
                told.push(key);
                taken.first(&[(at, read)], long, high);
                out.push(Word {
                    text,
                    at,
                    read,
                    shelf: None,
                });
            }
        }
        out
    }

    /// The mark of a member on it, or on a shelf beside it, within the view.
    fn mark_on(&self, s: &Shown, n: usize, k: f64, taken: &mut Taken) -> Option<Word> {
        let high = style().letters_mm.usual * k;
        let text = self.frame.members[n].mark.clone();
        let long = wide(&text) * high;
        let all = self.whole(s, &self.along(s, n, long, high), long, high);
        if let Some((at, read)) = taken.clear(&all, long, high) {
            taken.first(&[(at, read)], long, high);
            return Some(Word {
                text,
                at,
                read,
                shelf: None,
            });
        }
        // Where it is seen, from its middle on.
        let own = self.where_seen(s, n);
        let count = own.len().max(1) as f64;
        let mid = [0, 1].map(|c| own.iter().map(|p| p[c]).sum::<f64>() / count);
        let mut from = own;
        // Not right at its ends, where others begin.
        let w = Way::of(&self.frame.members[n]);
        let [a, b] = [0.0, w.long].map(|x| s.view.eye.flat(self.local(w.at(x, 0.0, x * w.tan))));
        let on = |p: &P2| (p[0] - a[0]) * (b[0] - a[0]) + (p[1] - a[1]) * (b[1] - a[1]);
        let lo = from.iter().map(on).fold(f64::MAX, f64::min);
        let hi = from.iter().map(on).fold(f64::MIN, f64::max);
        let rim = (hi - lo) * 0.12;
        from.retain(|p| (lo + rim..=hi - rim).contains(&on(p)));
        from.sort_by(|a, b| far(*a, mid).total_cmp(&far(*b, mid)));
        // A shelf with the word on it, a little apart from other lines.
        let (shelf, room) = (long + 0.8 * k, high + 1.2 * k);
        let within = |at: P2| {
            let [lo, hi] = [s.lo, s.hi];
            lo[0] <= at[0] && at[0] + shelf <= hi[0] && lo[1] <= at[1] && at[1] + room <= hi[1]
        };
        let bare = |at: P2| {
            let mut all = (0..=4).flat_map(|x| [0.0, 0.5, 1.0].map(|y| (x, y)));
            all.all(|(x, y)| {
                let p = [at[0] + shelf * f64::from(x) / 4.0, at[1] + room * y];
                s.seen.front(p).is_none()
            })
        };
        // Its own line too goes past other words, where it can.
        const FAR: [f64; 5] = [4.0, 6.0, 9.0, 13.0, 18.0];
        const EVEN: f64 = core::f64::consts::FRAC_1_SQRT_2;
        let ways = [[EVEN, EVEN], [0.4, 0.84_f64.sqrt()]];
        let ways = ways.map(|[x, y]| [[x, y], [-x, y], [x, -y], [-x, -y]]);
        let ways = [ways[0], ways[1]].concat();
        let past = [true, false].map(|p| FAR.map(|f| (p, f)));
        for (past, far) in past.into_iter().flatten() {
            for to in from.iter().step_by((from.len() / 40).max(1)) {
                for way in ways.iter().copied() {
                    let near = plus(*to, way, far * k);
                    let left = if way[0] < 0.0 {
                        near[0] - shelf
                    } else {
                        near[0]
                    };
                    let at = [left, near[1]];
                    let place = [(at, [1.0, 0.0])];
                    if past && !taken.is_free(&[(*to, way)], far * k, 0.3 * k) {
                        continue;
                    }
                    if within(at) && bare(at) && taken.clear(&place, shelf, room).is_some() {
                        taken.first(&place, shelf, room);
                        return Some(Word {
                            text,
                            at,
                            read: [1.0, 0.0],
                            shelf: Some((*to, near, shelf)),
                        });
                    }
                }
            }
        }
        None
    }

    /// Points all over that part of a member that is seen in a view.
    fn where_seen(&self, s: &Shown, n: usize) -> Vec<P2> {
        const STEPS: u32 = 60;
        let step = [0, 1].map(|c| (s.hi[c] - s.lo[c]) / f64::from(STEPS));
        let at = |i: u32, j: u32| {
            [
                s.lo[0] + step[0] * (f64::from(i) + 0.5),
                s.lo[1] + step[1] * (f64::from(j) + 0.5),
            ]
        };
        let all = (0..STEPS).flat_map(|i| (0..STEPS).map(move |j| at(i, j)));
        all.filter(|p| {
            let of = s.seen.front(*p).map(|(b, _)| self.bodies[b].of);
            matches!(of, Some(Of::Member(_, own)) if own == n)
        })
        .collect()
    }

    /// The slopes and the marks on each view at the scale 1:`k`. Of each kind a note tells one
    /// mark; the others stand on their members, and where there is no room, in notes too.
    fn words_at(&self, k: f64) -> Vec<Told> {
        /// Less of a member than this on the paper, square millimetres, needs no name.
        const LEAST: f64 = 12.0;
        let drawn = |s: &&Shown| s.view.small >= 1.0;
        let count = self.shown.iter().filter(drawn).count();
        let mut out: Vec<(Vec<Word>, Vec<Aimed>)> = Vec::new();
        let mut taken: Vec<Taken> = Vec::new();
        for (v, s) in self.shown.iter().enumerate() {
            let notes = self.clear(v, s.aims.clone(), &[], k);
            let mut own = self.taken(s, &notes, k);
            let words = if s.view.small < 1.0 {
                Vec::new()
            } else {
                self.slopes(s, k, &mut own)
            };
            out.push((words, notes));
            taken.push(own);
        }
        let mut told = self.marks.clone();
        for v in 0..count {
            let s = &self.shown[v];
            let share = (s.hi[0] - s.lo[0]) * (s.hi[1] - s.lo[1]) / 3600.0 / (k * k);
            for b in &self.bodies {
                let Of::Member(kind, n) = b.of else { continue };
                let mark = &self.frame.members[n].mark;
                if told.contains(mark) || self.where_seen(s, n).len() as f64 * share < LEAST {
                    continue;
                }
                told.push(mark.clone());
                if let Some(word) = self.mark_on(s, n, k, &mut taken[v]) {
                    out[v].0.push(word);
                    continue;
                }
                let own = move |o: Of| o == Of::Member(kind, n);
                let at = self.aim(&s.seen, [s.lo, s.hi], &own);
                let text = self.member_told(kind, n);
                out[v].1.extend(text.and_then(|text| aimed(at, text)));
            }
        }
        let own = |(v, (words, notes)): (usize, (Vec<Word>, Vec<Aimed>))| {
            let notes = self.clear(v, notes, &words, k).into_iter();
            (words, notes.map(|n| n.note).collect())
        };
        out.into_iter().enumerate().map(own).collect()
    }

    /// The notes of a view at the scale 1:`k`, their lines clear of the numbers of its sizes, of
    /// the marks of the cuts and of these words, as far as that may be.
    fn clear(&self, v: usize, notes: Vec<Aimed>, words: &[Word], k: f64) -> Vec<Aimed> {
        let s = &self.shown[v];
        let rows = self.rows(s, k).into_iter();
        let numbers = rows.flat_map(|(points, way, on)| {
            let none: (bool, &[f64]) = (false, &[]);
            number_boxes(&points, way, on, k, none)
        });
        let mut kept: Vec<[f64; 4]> = numbers.collect();
        for o in self.shown.iter().filter(|o| o.view.marked == Some(v)) {
            let ends = o.view.cut.map(|c| self.cut_ends(v, o, c, k));
            let ends = ends.into_iter().flatten();
            kept.extend(ends.map(|end| cut_box(k, end, "A")));
        }
        let high = style().letters_mm.usual * k;
        for w in words {
            kept.extend(Taken::along(w.at, w.read, wide(&w.text) * high, high));
        }
        clear(notes, s.column(k), &kept, k)
    }

    /// The rows of sizes of a view on the paper, at the scale 1:`k`.
    fn rows(&self, s: &Shown, k: f64) -> Vec<Row> {
        let of = |z: &Sizes| match z {
            Sizes::Row(side, n, points) => {
                let off = s.row_at(*side, *n, k) * k;
                let (way, line) = match side {
                    Side::Below => ([1.0, 0.0], [0.0, s.lo[1] - off]),
                    Side::Above => ([1.0, 0.0], [0.0, s.hi[1] + off]),
                    Side::Left => ([0.0, 1.0], [s.lo[0] - off, 0.0]),
                    Side::Right => ([0.0, 1.0], [s.hi[0] + off, 0.0]),
                };
                // The lines go out from the edge of the view.
                let points = points.iter().map(|q| {
                    let q = s.view.eye.flat(*q);
                    match side {
                        Side::Below => [q[0], s.lo[1]],
                        Side::Above => [q[0], s.hi[1]],
                        Side::Left => [s.lo[0], q[1]],
                        Side::Right => [s.hi[0], q[1]],
                    }
                });
                (points.collect(), way, line)
            }
            Sizes::Along(points, way, from, out) => {
                let flat = points.iter().map(|q| s.view.eye.flat(*q)).collect();
                let (line, way, _) = s.slant(points, from, way, out, k);
                (flat, way, line)
            }
        };
        s.view.sizes.iter().map(of).collect()
    }

    fn sizes(&self, p: &mut Paper, s: &Shown, on: &dyn Fn(P2) -> P2) {
        for (points, way, line) in self.rows(s, p.scale) {
            let points: Vec<P2> = points.into_iter().map(on).collect();
            p.chain(&points, way, on(line));
        }
    }

    /// Where the plane of the view `s` goes through the view `m`: a short thick line at each
    /// end of it, with an arrow the way one looks and its letter.
    fn cut_marks(&self, p: &mut Paper, m: usize, zero: P2, s: &Shown, c: f64, name: &str) {
        for (at, out, looks) in self.cut_ends(m, s, c, p.scale) {
            p.cut_mark(plus(zero, at, 1.0), out, looks, name);
        }
    }

    /// Where the two are at the scale, which way their lines go out, and which way they look.
    fn cut_ends(&self, m: usize, s: &Shown, c: f64, scale: f64) -> Vec<(P2, P2, P2)> {
        let main = &self.shown[m];
        let e = &main.view.eye;
        let n = e.across(s.view.eye.toward());
        let long = (n[0] * n[0] + n[1] * n[1]).sqrt();
        if long < 0.7 {
            return Vec::new();
        }
        // A point of the plane on the paper of the main view.
        let at = [n[0] / long * c, n[1] / long * c];
        let looks = [-n[0] / long, -n[1] / long];
        if n[0].abs() > 0.1 && n[1].abs() > 0.1 {
            // At a slant: as far along it as the view goes.
            let end = |k: f64| {
                let out = [-looks[1] * k, looks[0] * k];
                let room = [0, 1].map(|i| {
                    let edge = if out[i] > 0.0 { main.hi[i] } else { main.lo[i] };
                    (edge - at[i]) / out[i]
                });
                (plus(at, out, room[0].min(room[1])), out, looks)
            };
            return [-1.0, 1.0].map(end).to_vec();
        }
        let level = n[0].abs() < 0.1;
        let end = |far: bool| {
            let k = if far { 1.0 } else { -1.0 };
            if level {
                let x = if far { main.hi[0] } else { main.lo[0] };
                ([x, at[1]], [k, 0.0], looks)
            } else {
                let y = main.beyond(at[0], looks[0].signum(), far, scale);
                ([at[0], y], [0.0, k], looks)
            }
        };
        [false, true].map(end).to_vec()
    }
}

/// The place for a box of `size` beside or under the others, `gap` from them, where all of them
/// together stay the lowest and it is the highest, the leftmost; `ok` tells which corners it
/// may have.
pub fn free(
    boxes: &[[f64; 4]],
    size: P2,
    gap: P2,
    ok: impl Fn(P2, P2) -> Option<()>,
) -> Option<(f64, f64)> {
    let from = |k: usize| {
        let ends = boxes.iter().map(move |b| b[k + 2] + gap[k]);
        std::iter::once(0.0).chain(ends).collect::<Vec<f64>>()
    };
    let low = boxes.iter().map(|b| b[3]).fold(0.0, f64::max);
    let mut best: Option<[f64; 3]> = None;
    for y in from(1) {
        for x in from(0) {
            let (hi, near) = ([x + size[0], y + size[1]], |b: &[f64; 4]| {
                x < b[2] + gap[0] - 1e-6
                    && b[0] < x + size[0] + gap[0] - 1e-6
                    && y < b[3] + gap[1] - 1e-6
                    && b[1] < y + size[1] + gap[1] - 1e-6
            });
            if boxes.iter().any(near) || ok([x, y], hi).is_none() {
                continue;
            }
            let score = [hi[1].max(low), y, x];
            if best.is_none_or(|b| score < b) {
                best = Some(score);
            }
        }
    }
    best.map(|[_, y, x]| (x, y))
}

/// How wide a note is at the most, by the height of its letters.
const NOTE_WIDE: f64 = 25.0;
/// How much smaller than the drawings beside it the picture of a joint is.
const SMALL: f64 = 0.6;
/// How near to the plane of a view a bolt is that is drawn there from its side.
const NEAR_CUT_MM: f64 = 45.0;

/// The length of a bolt that joins so much: with its washers, the nut and what goes over it,
/// by tens of millimetres.
pub fn bolt_length(joins: f64, d: f64) -> i64 {
    ((joins + 6.0 + 0.8 * d + 4.0) / 10.0).ceil() as i64 * 10
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A plate as thick as `t` with these corners in the plane of X and Z.
    fn plate(what: What, face: &[[f64; 2]]) -> Thing {
        Thing {
            next: None,
            what,
            t_mm: Some(50.0),
            face: face.iter().map(|p| point(p[0], 0.0, p[1])).collect(),
            by: [0.0, 50.0, 0.0],
        }
    }

    #[test]
    fn a_plate_is_as_large_as_all_of_it() {
        let whole = [[0.0, 0.0], [340.0, 0.0], [340.0, 150.0], [0.0, 150.0]];
        assert_eq!(plate_size(&plate(What::Board, &whole)), [150.0, 340.0]);
        // With its two upper corners cut off along the slopes, one of them hardly.
        let cut = [
            [0.0, 0.0],
            [340.0, 0.0],
            [340.0, 149.0],
            [336.0, 150.0],
            [40.0, 150.0],
            [0.0, 120.0],
        ];
        assert_eq!(plate_size(&plate(What::Board, &cut)), [150.0, 340.0]);
        // A steel one cut to the bend of a rafter: across its end, and along both halves.
        let bent = [
            [-300.0, 40.0],
            [0.0, 0.0],
            [300.0, 40.0],
            [300.0, 180.0],
            [0.0, 140.0],
            [-300.0, 180.0],
        ];
        let [wide, long] = plate_size(&plate(What::Cover, &bent));
        assert_eq!(wide, 140.0);
        assert!((long - 2.0 * (300.0f64 * 300.0 + 40.0 * 40.0).sqrt()).abs() < 1e-9);
    }
}
