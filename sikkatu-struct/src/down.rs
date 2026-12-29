// SPDX-License-Identifier: AGPL-3.0-or-later
//! The way of the loads down to the ground (PR 4.3): what each part of the frame hands to
//! the parts that hold it, case by case, by the levers, before any analysis.
//!
//! * A slab hands every bit of its load to the beams round it as two crossing strips of one
//!   deflection share it (the fourth powers of their spans), along each strip by the lever.
//!   Where no beam is in reach of the strips, the nearest beam or column takes it.
//! * A beam hands its load to its two ends by the lever, to the column there or to the beam
//!   it lies on. One that hangs from a column gives it all to that column and turns the
//!   beam that goes on beyond.
//! * A column stands on the column, the cap or the raft under it. A cap shares its load
//!   evenly among its piles. A raft gives a column to the piles under it, and what lies on
//!   the raft itself goes to them as if a beam ran along every span between their groups.
//!
//! So it is reckoned by hand, to see whether an analysis tells the truth. It also shows
//! anyone how the house stands: where each ton of it goes.

use std::collections::BTreeMap;

use sikkatu_geom::{Poly, Pt};
use sikkatu_model::units::poly;
use sikkatu_model::{one_of, Load, Loads, Pile, Project};

use crate::frame::{chords, Bar, Frame, Plate, PlateKind, Post};
use crate::map::Seg;

/// What one part of the frame hands to another.
#[derive(Clone, Debug, PartialEq)]
pub struct Pass {
    /// The element that rests, the one it rests on (`bem-4` on `col-2`, `ftg-1` on `pil-3`).
    pub from: String,
    pub to: String,
    /// Where, mm: the middle of what is handed over.
    pub at: [i64; 3],
    /// By the cases of the project, kN; below zero where a beam that hangs lifts it.
    pub kn: Vec<f64>,
}

/// The way of the loads of a project down to the ground.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WayDown {
    /// From the top of the house to the ground.
    pub passes: Vec<Pass>,
    /// All that goes through an element, its own loads with it, by cases, kN; of a column
    /// at its foot.
    pub through: BTreeMap<String, Vec<f64>>,
    /// The elements with a load and nothing to rest on: none in a whole frame.
    pub loose: Vec<String>,
    /// The cases that may be there together, each with those that stand in its place.
    pub one_of: Vec<Vec<usize>>,
}

impl WayDown {
    /// All that goes through the element `id`, kN: every case, and of those in place of each
    /// other the one that brings the most.
    pub fn kn(&self, id: &str) -> f64 {
        let most = |v: &Vec<f64>| -> f64 {
            let one = |kind: &Vec<usize>| {
                let all = kind.iter().map(|c| v[*c]);
                all.reduce(f64::max).unwrap_or(0.0)
            };
            self.one_of.iter().map(one).sum()
        };
        self.through.get(id).map_or(0.0, most)
    }
}

/// The largest bit of a slab taken as one, mm.
const BIT_MM: i64 = 250;
/// How far the foot of a column and the top of what it stands on may differ, mm.
const FOOT_MM: i64 = 60;

/// Loads by cases with their moments about the axes of the plan.
#[derive(Clone, Default)]
struct Sum {
    kn: Vec<f64>,
    x: Vec<f64>,
    y: Vec<f64>,
}

impl Sum {
    fn new(cases: usize) -> Sum {
        let none = vec![0.0; cases];
        Sum {
            kn: none.clone(),
            x: none.clone(),
            y: none,
        }
    }

    fn put(&mut self, case: usize, (x, y): (f64, f64), kn: f64) {
        self.kn[case] += kn;
        self.x[case] += kn * x;
        self.y[case] += kn * y;
    }

    fn add(&mut self, o: &Sum) {
        for (a, b) in [
            (&mut self.kn, &o.kn),
            (&mut self.x, &o.x),
            (&mut self.y, &o.y),
        ] {
            a.iter_mut().zip(b).for_each(|(a, b)| *a += b);
        }
    }

    fn at(q: (i64, i64), kn: &[f64]) -> Sum {
        let mut s = Sum::new(kn.len());
        for (case, v) in kn.iter().enumerate() {
            s.put(case, (q.0 as f64, q.1 as f64), *v);
        }
        s
    }

    fn is_none(&self) -> bool {
        self.kn
            .iter()
            .chain(&self.x)
            .chain(&self.y)
            .all(|v| v.abs() < 1e-9)
    }

    /// The middle of all of it.
    fn mid(&self) -> Option<(f64, f64)> {
        let kn: f64 = self.kn.iter().map(|v| v.abs()).sum();
        let all: f64 = self.kn.iter().sum();
        // Loads that lift as much as others press have no middle.
        (kn > 0.0 && all.abs() > 0.01 * kn).then(|| {
            let mid = |v: &[f64]| v.iter().sum::<f64>() / all;
            (mid(&self.x), mid(&self.y))
        })
    }
}

/// What holds a part of the frame.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Holder {
    Bar(usize),
    Post(usize),
}

/// What holds an end of a run of beams.
#[derive(Clone, Copy, PartialEq, Eq)]
enum End {
    Post(usize),
    Run(usize),
    Free,
}

/// A bit of the load of a plate: where, of which case, how much.
struct Bit {
    at: (f64, f64),
    case: usize,
    kn: f64,
}

/// Beams that go on along one line with nothing under their joints: they carry as one.
struct Run {
    seg: Seg,
    top: i64,
    grade: bool,
    /// The beams from the lower end up.
    parts: Vec<usize>,
}

struct Down<'a> {
    f: Frame<'a>,
    cases: usize,
    runs: Vec<Run>,
    /// What has come to the bars and the posts and has not gone on yet.
    bars: Vec<Sum>,
    posts: Vec<Vec<f64>>,
    /// The columns that have come to a raft: the raft, the column, its load.
    on_raft: Vec<(usize, String, Vec<f64>)>,
    out: WayDown,
}

/// The way down of `loads` over the frame of `p`.
pub fn way_down(p: &Project, loads: &Loads) -> WayDown {
    let cases: Vec<&[Load]> = loads.cases.iter().map(|c| c.loads.as_slice()).collect();
    WayDown {
        one_of: one_of(&loads.cases),
        ..go(Frame::new(p), &cases)
    }
}

fn go(f: Frame, cases: &[&[Load]]) -> WayDown {
    let mut plates: Vec<Vec<Bit>> = f.plates.iter().map(|_| Vec::new()).collect();
    let mut d = Down::new(f, cases.len());
    for (case, loads) in cases.iter().enumerate() {
        for l in *loads {
            d.lay(case, l, &mut plates);
        }
    }
    for (i, bits) in plates.iter().enumerate() {
        if matches!(d.f.plates[i].kind, PlateKind::Floor | PlateKind::Roof) {
            d.slab(i, bits);
        }
    }
    // A column may stand on a beam: then the beams go once more.
    for _ in 0..=d.f.levels.len() {
        d.beams();
        d.columns(&mut plates);
        if d.bars.iter().all(Sum::is_none) {
            break;
        }
    }
    for (i, bits) in plates.iter().enumerate() {
        match d.f.plates[i].kind {
            PlateKind::Cap => d.cap(i, bits),
            PlateKind::Raft => d.raft(i, bits),
            PlateKind::Floor | PlateKind::Roof => {}
        }
    }
    WayDown {
        one_of: (0..cases.len()).map(|c| vec![c]).collect(),
        ..d.out
    }
}

/// The post at `q` that reaches up to a beam with its top at `top`, `h` deep.
fn post_at(f: &Frame, q: (i64, i64), top: i64, h: i64) -> Option<usize> {
    f.posts
        .iter()
        .position(|c| c.at == q && c.bottom < top && top - h <= c.top)
}

/// Whether the beam `o` may hold an end of `b`: of the same height, or one at a floor in whose side
/// a lower one ends, under the slab of a terrace on a roof (PR 5.7).
fn level(b: &Bar, o: &Bar) -> bool {
    o.grade == b.grade && ((o.top - b.top).abs() <= FOOT_MM || b.low && b.meets(o))
}

/// The beam `i` hangs with its end `q`: a column holds its other end, and a beam no shorter
/// goes on beyond that column.
fn hangs(f: &Frame, i: usize, q: (i64, i64)) -> bool {
    let b = &f.bars[i];
    let [lo, hi] = b.seg.ends();
    let held = if lo == q { hi } else { lo };
    let beyond = |o: &Bar| {
        let line = o.seg.along_x == b.seg.along_x && o.seg.pos == b.seg.pos;
        let level = o.grade == b.grade && (o.top - b.top).abs() <= FOOT_MM;
        line && level && o.seg.ends().contains(&held) && o.seg.span() >= b.seg.span()
    };
    let mut others = f.bars.iter().enumerate().filter(|(j, _)| *j != i);
    post_at(f, held, b.top, b.h).is_some() && others.any(|(_, o)| beyond(o))
}

/// The beams of the frame joined into runs: where two of one line meet and neither a
/// column nor a beam across holds the joint, one that goes on through it or hangs there.
fn runs(f: &Frame) -> Vec<Run> {
    let n = f.bars.len();
    let one_line = |a: &Bar, b: &Bar| {
        let line = a.seg.along_x == b.seg.along_x && a.seg.pos == b.seg.pos;
        line && a.grade == b.grade && (a.top - b.top).abs() <= FOOT_MM
    };
    // The beam that goes on from the upper end of `i`, when nothing holds that end.
    let next = |i: usize| {
        let b = &f.bars[i];
        let q = b.seg.at(b.seg.hi);
        let held = post_at(f, q, b.top, b.h).is_some()
            || f.bars.iter().enumerate().any(|(j, o)| {
                let across = level(b, o);
                let across = across && o.seg.along_x != b.seg.along_x && o.seg.hit(q).is_some();
                across && (o.seg.passes(q) || hangs(f, j, q))
            });
        let mut on =
            (0..n).filter(|&j| j != i && one_line(b, &f.bars[j]) && f.bars[j].seg.lo == b.seg.hi);
        on.next().filter(|_| !held)
    };
    let nexts: Vec<Option<usize>> = (0..n).map(next).collect();
    let mut runs: Vec<Run> = Vec::new();
    for first in (0..n).filter(|i| !nexts.contains(&Some(*i))) {
        let mut parts = vec![first];
        while let Some(j) = nexts[parts[parts.len() - 1]].filter(|j| !parts.contains(j)) {
            parts.push(j);
        }
        let b = &f.bars[first];
        runs.push(Run {
            seg: Seg {
                hi: f.bars[parts[parts.len() - 1]].seg.hi,
                ..b.seg
            },
            top: b.top,
            grade: b.grade,
            parts,
        });
    }
    runs
}

fn middle(a: i64, b: i64) -> f64 {
    (a + b) as f64 / 2.0
}

/// The lines `at` with others between them so that none are farther apart than a bit.
fn cut(mut at: Vec<i64>, lo: i64, hi: i64) -> Vec<i64> {
    at.extend([lo, hi]);
    at.retain(|t| (lo..=hi).contains(t));
    at.sort_unstable();
    at.dedup();
    let mut out: Vec<i64> = Vec::new();
    for w in at.windows(2) {
        let n = (w[1] - w[0] + BIT_MM - 1) / BIT_MM;
        out.extend((0..n).map(|k| w[0] + (w[1] - w[0]) * k / n));
    }
    out.extend(at.last());
    out
}

impl<'a> Down<'a> {
    fn new(f: Frame<'a>, cases: usize) -> Down<'a> {
        Down {
            runs: runs(&f),
            bars: vec![Sum::new(cases); f.bars.len()],
            posts: vec![vec![0.0; cases]; f.posts.len()],
            on_raft: Vec::new(),
            out: WayDown::default(),
            f,
            cases,
        }
    }

    /// A load on its element: bits of a plate, a force on a bar, a force in a post.
    fn lay(&mut self, case: usize, l: &Load, plates: &mut [Vec<Bit>]) {
        let on = l.on();
        if let Some(i) = self.f.posts.iter().position(|c| c.id == on) {
            self.posts[i][case] += l.kn();
            return;
        }
        if let Some(i) = self.f.bars.iter().position(|b| b.id == on) {
            let at = match l {
                Load::Line { a, b, kn_m, .. } => {
                    // The middle of a load that grows evenly.
                    let (q0, q1) = (kn_m[0].0, kn_m[1].0);
                    let s = if q0 + q1 == 0.0 {
                        0.5
                    } else {
                        (q0 + 2.0 * q1) / (3.0 * (q0 + q1))
                    };
                    let mid = |a: i64, b: i64| a as f64 + (b - a) as f64 * s;
                    (mid(a.0 .0, b.0 .0), mid(a.1 .0, b.1 .0))
                }
                Load::Point { at, .. } => (at.0 .0 as f64, at.1 .0 as f64),
                Load::Area { .. } | Load::Height { .. } => return,
            };
            self.bars[i].put(case, at, l.kn());
            return;
        }
        let Some(i) = self.f.plates.iter().position(|s| s.id == on) else {
            return;
        };
        let mut bits: Vec<Bit> = Vec::new();
        match l {
            Load::Area {
                kpa,
                contour,
                holes,
                ..
            } => {
                let c = poly(contour).to_ccw();
                let holes: Vec<Poly> = holes.iter().map(|h| poly(h)).collect();
                for (r, area) in self.bits(i, &c, &holes) {
                    let kn = kpa.0 * area * 1e-6;
                    bits.push(Bit { at: r, case, kn });
                }
            }
            Load::Line { a, b, kn_m, .. } => {
                let (a, b) = ((a.0 .0, a.1 .0), (b.0 .0, b.1 .0));
                let (dx, dy) = ((b.0 - a.0) as f64, (b.1 - a.1) as f64);
                let len = (dx * dx + dy * dy).sqrt();
                let n = (len / BIT_MM as f64).ceil().max(1.0);
                for k in 0..n as usize {
                    let s = (k as f64 + 0.5) / n;
                    let q = kn_m[0].0 + (kn_m[1].0 - kn_m[0].0) * s;
                    bits.push(Bit {
                        at: (a.0 as f64 + dx * s, a.1 as f64 + dy * s),
                        case,
                        kn: q * len / n / 1000.0,
                    });
                }
            }
            Load::Point { at, kn, .. } => bits.push(Bit {
                at: (at.0 .0 as f64, at.1 .0 as f64),
                case,
                kn: kn.0,
            }),
            Load::Height { .. } => {}
        }
        // Bits of a slanting edge are cut to squares: together they weigh what the load does.
        let sum: f64 = bits.iter().map(|b| b.kn).sum();
        if sum != 0.0 {
            let k = l.kn() / sum;
            bits.iter_mut().for_each(|b| b.kn *= k);
        }
        plates[i].extend(bits);
    }

    /// The contour cut into bits along the beams of plate `i`: the middle and the area of
    /// each, mm².
    fn bits(&self, i: usize, c: &Poly, holes: &[Poly]) -> Vec<((f64, f64), f64)> {
        let (mut xs, mut ys) = (Vec::new(), Vec::new());
        let s = &self.f.plates[i];
        for q in [c, &s.contour].into_iter().chain(holes).chain(&s.wells) {
            for v in q.points() {
                xs.push(v.x);
                ys.push(v.y);
            }
        }
        for b in self.beams_of(s).map(|j| &self.f.bars[j]) {
            let (along, across) = if b.seg.along_x {
                (&mut xs, &mut ys)
            } else {
                (&mut ys, &mut xs)
            };
            along.extend([b.seg.lo, b.seg.hi]);
            across.push(b.seg.pos);
        }
        let of = |v: fn(&Pt) -> i64| {
            let all = c.points().iter().map(v);
            (all.clone().min().unwrap_or(0), all.max().unwrap_or(0))
        };
        let ((x0, x1), (y0, y1)) = (of(|q| q.x), of(|q| q.y));
        let (xs, ys) = (cut(xs, x0, x1), cut(ys, y0, y1));
        let mut out = Vec::new();
        for y in ys.windows(2) {
            for x in xs.windows(2) {
                let mid = Pt::new((x[0] + x[1]) / 2, (y[0] + y[1]) / 2);
                if c.contains(mid) && !holes.iter().any(|h| h.contains(mid)) {
                    let area = ((x[1] - x[0]) * (y[1] - y[0])) as f64;
                    out.push(((middle(x[0], x[1]), middle(y[0], y[1])), area));
                }
            }
        }
        out
    }

    /// The beams that touch the slab `s` from its top to its underside.
    fn beams_of<'s>(&'s self, s: &'s Plate) -> impl Iterator<Item = usize> + 's {
        let slab = matches!(s.kind, PlateKind::Floor | PlateKind::Roof);
        self.f
            .bars
            .iter()
            .enumerate()
            .filter(move |(_, b)| slab && !b.grade && b.top >= s.top - s.t && b.top - b.h <= s.top)
            .map(|(i, _)| i)
    }

    /// Where the strip through `at` along x or y finds a beam across it on either side, as
    /// far as the slab goes.
    fn reach(
        &self,
        s: &Plate,
        beams: &[usize],
        at: (f64, f64),
        along_x: bool,
    ) -> [Option<(f64, usize)>; 2] {
        let (t, side) = if along_x { at } else { (at.1, at.0) };
        let on = chords(&s.contour, along_x, side)
            .into_iter()
            .find(|(u, v)| *u <= t && t <= *v);
        let Some((mut lo, mut hi)) = on else {
            return [None, None];
        };
        for (u, v) in s.wells.iter().flat_map(|w| chords(w, along_x, side)) {
            if v <= t {
                lo = lo.max(v);
            } else if u >= t {
                hi = hi.min(u);
            }
        }
        let mut out: [Option<(f64, usize)>; 2] = [None, None];
        for &i in beams {
            let b = &self.f.bars[i];
            let pos = b.seg.pos as f64;
            let half = b.b as f64 / 2.0;
            let across = b.seg.along_x != along_x
                && b.seg.lo as f64 <= side
                && side <= b.seg.hi as f64
                && lo - half <= pos
                && pos <= hi + half;
            if !across {
                continue;
            }
            // Of two beams over each other the one nearer to the slab holds it.
            let off = |j: usize| (self.f.bars[j].top - s.top).abs();
            let better = |was: Option<(f64, usize)>, low: bool| match was {
                None => true,
                Some((q, _)) if q != pos => (q < pos) == low,
                Some((_, j)) => off(i) < off(j),
            };
            if pos <= t && better(out[0], true) {
                out[0] = Some((pos, i));
            }
            if pos >= t && better(out[1], false) {
                out[1] = Some((pos, i));
            }
        }
        out
    }

    /// The nearest beam or column under the slab.
    fn nearest(
        &self,
        s: &Plate,
        beams: &[usize],
        (x, y): (f64, f64),
    ) -> Option<(Holder, (f64, f64))> {
        let lines = beams.iter().map(|&i| {
            let b = &self.f.bars[i].seg;
            let (t, pos) = (if b.along_x { x } else { y }, b.pos as f64);
            let t = t.clamp(b.lo as f64, b.hi as f64);
            (Holder::Bar(i), if b.along_x { (t, pos) } else { (pos, t) })
        });
        let heads = self.f.posts.iter().enumerate().filter(|(_, c)| {
            let reaches = c.bottom < s.top - s.t && c.top >= s.top - s.t;
            reaches && s.contour.contains(Pt::new(c.at.0, c.at.1))
        });
        let heads = heads.map(|(i, c)| (Holder::Post(i), (c.at.0 as f64, c.at.1 as f64)));
        let far = |q: &(f64, f64)| (q.0 - x) * (q.0 - x) + (q.1 - y) * (q.1 - y);
        lines
            .chain(heads)
            .min_by(|a, b| far(&a.1).total_cmp(&far(&b.1)).then(a.0.cmp(&b.0)))
    }

    /// The bits of slab `i` to what holds it.
    fn slab(&mut self, i: usize, bits: &[Bit]) {
        let s = &self.f.plates[i];
        let beams: Vec<usize> = self.beams_of(s).collect();
        let mut to: BTreeMap<Holder, Sum> = BTreeMap::new();
        let mut all = vec![0.0; self.cases];
        let mut loose = false;
        for b in bits {
            all[b.case] += b.kn;
            let (x, y) = b.at;
            let ends = [
                self.reach(s, &beams, b.at, true),
                self.reach(s, &beams, b.at, false),
            ];
            let span = ends.map(|e| match e {
                [Some(a), Some(b)] => Some(b.0 - a.0),
                _ => None,
            });
            let four = |l: f64| l * l * l * l;
            let share = match span {
                // On a beam: it takes all.
                [Some(0.0), _] => [1.0, 0.0],
                [_, Some(0.0)] => [0.0, 1.0],
                [Some(a), Some(b)] => {
                    let all = four(a) + four(b);
                    [four(b) / all, four(a) / all]
                }
                [Some(_), None] => [1.0, 0.0],
                [None, Some(_)] => [0.0, 1.0],
                [None, None] => [0.0, 0.0],
            };
            let mut give = |h: Holder, at: (f64, f64), kn: f64| {
                let sum = to.entry(h).or_insert_with(|| Sum::new(self.cases));
                sum.put(b.case, at, kn);
            };
            if share == [0.0, 0.0] {
                // What hangs over the last beam, or a corner no strip reaches.
                match self.nearest(s, &beams, b.at) {
                    Some((h, at)) => give(h, at, b.kn),
                    None => loose = true,
                }
                continue;
            }
            for (k, part) in share.into_iter().enumerate() {
                let (Some(a), Some(z)) = (ends[k][0], ends[k][1]) else {
                    continue;
                };
                if part == 0.0 {
                    continue;
                }
                let t = if k == 0 { x } else { y };
                let far = if z.0 > a.0 {
                    (t - a.0) / (z.0 - a.0)
                } else {
                    0.0
                };
                for ((pos, bar), of) in [(a, 1.0 - far), (z, far)] {
                    let at = if k == 0 { (pos, y) } else { (x, pos) };
                    if of > 0.0 {
                        give(Holder::Bar(bar), at, b.kn * part * of);
                    }
                }
            }
        }
        let (id, z) = (s.id.clone(), s.top - s.t);
        self.go_through(&id, &all);
        if loose {
            self.out.loose.push(id.clone());
        }
        for (h, sum) in to {
            self.hand(&id, h, sum, z);
        }
    }

    fn go_through(&mut self, id: &str, kn: &[f64]) {
        let cases = self.cases;
        let sum = self.out.through.entry(id.to_string());
        let sum = sum.or_insert_with(|| vec![0.0; cases]);
        sum.iter_mut().zip(kn).for_each(|(a, b)| *a += b);
    }

    /// `sum` from the element `from` to a bar or a post, at the height `z`.
    fn hand(&mut self, from: &str, h: Holder, sum: Sum, z: i64) {
        let to = match h {
            Holder::Bar(i) => {
                self.bars[i].add(&sum);
                self.f.bars[i].id.clone()
            }
            Holder::Post(i) => {
                let have = &mut self.posts[i];
                have.iter_mut().zip(&sum.kn).for_each(|(a, b)| *a += b);
                self.f.posts[i].id.clone()
            }
        };
        self.pass(from, &to, &sum, z);
    }

    /// Writes a pass, or adds to the one there is between the two.
    fn pass(&mut self, from: &str, to: &str, sum: &Sum, z: i64) {
        if sum.kn.iter().all(|v| v.abs() < 1e-6) {
            return;
        }
        let was = self
            .out
            .passes
            .iter_mut()
            .find(|p| p.from == from && p.to == to);
        if let Some(p) = was {
            p.kn.iter_mut().zip(&sum.kn).for_each(|(a, b)| *a += b);
            return;
        }
        let (x, y) = sum.mid().unwrap_or_default();
        self.out.passes.push(Pass {
            from: from.to_string(),
            to: to.to_string(),
            at: [x.round() as i64, y.round() as i64, z],
            kn: sum.kn.clone(),
        });
    }

    /// The column that holds the end `q` of run `r`.
    fn post_of(&self, r: usize, q: (i64, i64)) -> Option<usize> {
        let deep = self.runs[r].parts.iter().map(|&i| self.f.bars[i].h).max();
        post_at(&self.f, q, self.runs[r].top, deep.unwrap_or(0))
    }

    /// The runs of the storey of `r` across it that have the point `q`.
    fn across(&self, r: usize, q: (i64, i64)) -> impl Iterator<Item = usize> + '_ {
        let along_x = self.runs[r].seg.along_x;
        // The bar of a run at the point, or any of it: they are of one height.
        let bar = move |o: &Run| {
            let at = o
                .parts
                .iter()
                .find(|i| self.f.bars[**i].seg.hit(q).is_some());
            &self.f.bars[*at.unwrap_or(&o.parts[0])]
        };
        let own = bar(&self.runs[r]);
        self.runs
            .iter()
            .enumerate()
            .filter(move |(_, o)| {
                let across = o.seg.along_x != along_x && o.seg.hit(q).is_some();
                across && level(own, bar(o))
            })
            .map(|(j, _)| j)
    }

    /// Run `r` hangs with its end `q`, where nothing goes through to hold it.
    fn hangs(&self, r: usize, q: (i64, i64)) -> bool {
        let free =
            self.post_of(r, q).is_none() && !self.across(r, q).any(|j| self.runs[j].seg.passes(q));
        let parts = &self.runs[r].parts;
        free && parts.len() == 1 && hangs(&self.f, parts[0], q)
    }

    /// The run that goes on along the line of `r` from its end `q`.
    fn beyond(&self, r: usize, q: (i64, i64)) -> Option<usize> {
        let b = &self.runs[r];
        self.runs.iter().enumerate().position(|(j, o)| {
            let line = o.seg.along_x == b.seg.along_x && o.seg.pos == b.seg.pos;
            let level = o.grade == b.grade && (o.top - b.top).abs() <= FOOT_MM;
            j != r && line && level && o.seg.ends().contains(&q)
        })
    }

    /// What holds the end `q` of run `r`: a column; a run across it that goes on through
    /// the point; one that hangs there. Two that only end at each other do not hold each
    /// other.
    fn end_of(&self, r: usize, q: (i64, i64)) -> End {
        if let Some(c) = self.post_of(r, q) {
            return End::Post(c);
        }
        let through = self.across(r, q).find(|&j| self.runs[j].seg.passes(q));
        if let Some(j) = through {
            return End::Run(j);
        }
        if self.hangs(r, q) {
            return End::Free;
        }
        let tip = self.across(r, q).find(|&j| self.hangs(j, q));
        tip.map_or(End::Free, End::Run)
    }

    /// The beams to the columns, those that lie on others first; what goes round in a ring
    /// of them comes back smaller each time.
    fn beams(&mut self) {
        let n = self.runs.len();
        let ends: Vec<[End; 2]> = (0..n)
            .map(|r| self.runs[r].seg.ends().map(|q| self.end_of(r, q)))
            .collect();
        for _ in 0..100 * n {
            let left: Vec<usize> = (0..n)
                .filter(|&r| self.runs[r].parts.iter().any(|&i| !self.bars[i].is_none()))
                .collect();
            let free = |r: usize| {
                !left
                    .iter()
                    .any(|&j| j != r && ends[j].contains(&End::Run(r)))
            };
            let Some(&r) = left.iter().find(|&&r| free(r)).or(left.first()) else {
                break;
            };
            self.beam(r, ends[r]);
        }
    }

    /// The load of one run to its ends, from beam to beam where it has several.
    fn beam(&mut self, r: usize, ends: [End; 2]) {
        let parts = self.runs[r].parts.clone();
        let s = self.runs[r].seg;
        let own: Vec<Sum> = parts
            .iter()
            .map(|&i| std::mem::replace(&mut self.bars[i], Sum::new(self.cases)))
            .collect();
        let mut sum = Sum::new(self.cases);
        own.iter().for_each(|o| sum.add(o));
        let moment = if s.along_x { &sum.x } else { &sum.y };
        // By the lever between the ends, all of it to the one that is held.
        let at_hi: Vec<f64> = (sum.kn.iter().zip(moment))
            .map(|(kn, m)| match ends {
                [End::Free, _] => *kn,
                [_, End::Free] => 0.0,
                _ => (m - kn * s.lo as f64) / s.span().max(1) as f64,
            })
            .collect();
        let at_lo: Vec<f64> = sum.kn.iter().zip(&at_hi).map(|(kn, hi)| kn - hi).collect();
        // What goes from each beam of the run into the next, up the line.
        let mut goes: Vec<Vec<f64>> = Vec::new();
        let mut have: Vec<f64> = at_lo.iter().map(|v| -v).collect();
        for o in &own[..own.len() - 1] {
            have.iter_mut().zip(&o.kn).for_each(|(a, b)| *a += b);
            goes.push(have.clone());
        }
        let up = |v: &Vec<f64>| v.iter().sum::<f64>() >= 0.0;
        for (k, o) in own.iter().enumerate() {
            let mut kn = o.kn.clone();
            let mut take = |v: &Vec<f64>, sign: f64| {
                kn.iter_mut().zip(v).for_each(|(a, b)| *a += b * sign);
            };
            if let Some(v) = k.checked_sub(1).map(|j| &goes[j]).filter(|v| up(v)) {
                take(v, 1.0);
            }
            if let Some(v) = goes.get(k).filter(|v| !up(v)) {
                take(v, -1.0);
            }
            let id = self.f.bars[parts[k]].id.clone();
            self.go_through(&id, &kn);
        }
        for (k, v) in goes.iter().enumerate() {
            let (a, b) = (&self.f.bars[parts[k]], &self.f.bars[parts[k + 1]]);
            let (q, z) = (a.seg.at(a.seg.hi), a.top - a.h / 2);
            let (a, b) = (a.id.clone(), b.id.clone());
            if up(v) {
                self.pass(&a, &b, &Sum::at(q, v), z);
            } else {
                let back: Vec<f64> = v.iter().map(|v| -v).collect();
                self.pass(&b, &a, &Sum::at(q, &back), z);
            }
        }
        if ends == [End::Free; 2] {
            let ids = parts.iter().map(|&i| self.f.bars[i].id.clone());
            self.out.loose.extend(ids);
            return;
        }
        let q = s.ends();
        for (k, kn) in [at_lo, at_hi].into_iter().enumerate() {
            let b = &self.f.bars[if k == 0 {
                parts[0]
            } else {
                parts[parts.len() - 1]
            }];
            let (id, z) = (b.id.clone(), b.top - b.h / 2);
            let to = match ends[k] {
                End::Free => continue,
                End::Post(c) => Holder::Post(c),
                End::Run(j) => {
                    let on = self.runs[j].parts.iter();
                    let bar = on
                        .copied()
                        .find(|&i| self.f.bars[i].seg.hit(q[k]).is_some());
                    Holder::Bar(bar.unwrap_or(self.runs[j].parts[0]))
                }
            };
            self.hand(&id, to, Sum::at(q[k], &kn), z);
        }
        for k in 0..2 {
            if ends[k] == End::Free {
                self.turn(r, q[1 - k], &sum);
            }
        }
    }

    /// Run `r` is held at `q` alone: its loads turn the run that goes on beyond the column,
    /// which presses on it the more and lifts at its far end.
    fn turn(&mut self, r: usize, q: (i64, i64), sum: &Sum) {
        let Some(j) = self.beyond(r, q) else {
            return;
        };
        let (along_x, o) = (self.runs[r].seg.along_x, self.runs[j].seg);
        let [lo, hi] = o.ends();
        let far = if lo == q { hi } else { lo };
        let t = if along_x { q.0 } else { q.1 } as f64;
        let moment = if along_x { &sum.x } else { &sum.y };
        let mut pair = Sum::new(self.cases);
        for (case, (kn, m)) in sum.kn.iter().zip(moment).enumerate() {
            let lifts = (m - kn * t).abs() / o.span().max(1) as f64 * kn.signum();
            pair.put(case, (q.0 as f64, q.1 as f64), lifts);
            pair.put(case, (far.0 as f64, far.1 as f64), -lifts);
        }
        // The end of the run beyond that lies on the column takes it to both of its ends.
        let bar = self.runs[j].parts.iter().copied();
        let bar = bar.min_by_key(|&i| usize::from(self.f.bars[i].seg.hit(q).is_none()));
        if let Some(i) = bar {
            self.bars[i].add(&pair);
        }
    }

    /// The columns to what they stand on, the highest first.
    fn columns(&mut self, plates: &mut [Vec<Bit>]) {
        let mut order: Vec<usize> = (0..self.f.posts.len()).collect();
        order.sort_by_key(|&i| std::cmp::Reverse(self.f.posts[i].bottom));
        for i in order {
            let kn = std::mem::replace(&mut self.posts[i], vec![0.0; self.cases]);
            if kn.iter().all(|v| v.abs() < 1e-9) {
                continue;
            }
            let c = &self.f.posts[i];
            let (id, at, foot) = (c.id.clone(), c.at, c.bottom);
            self.go_through(&id, &kn);
            let near = |z: i64| (z - foot).abs() <= FOOT_MM;
            let under = self
                .f
                .posts
                .iter()
                .position(|o| o.at == at && near(o.top) && o.id != id);
            if let Some(j) = under {
                self.hand(&id, Holder::Post(j), Sum::at(at, &kn), foot);
                continue;
            }
            let q = Pt::new(at.0, at.1);
            let plate = self.f.plates.iter().position(|s| {
                let kind = matches!(s.kind, PlateKind::Raft | PlateKind::Cap);
                kind && s.top + FOOT_MM >= foot && foot >= s.top - s.t && s.contour.contains(q)
            });
            if let Some(j) = plate {
                let to = self.f.plates[j].id.clone();
                self.pass(&id, &to, &Sum::at(at, &kn), foot);
                if self.f.plates[j].kind == PlateKind::Raft {
                    self.on_raft.push((j, id, kn));
                    continue;
                }
                plates[j].extend(kn.iter().enumerate().map(|(case, kn)| Bit {
                    at: (at.0 as f64, at.1 as f64),
                    case,
                    kn: *kn,
                }));
                continue;
            }
            let bar = self
                .f
                .bars
                .iter()
                .position(|b| near(b.top) && b.seg.hit(at).is_some());
            if let Some(j) = bar {
                self.hand(&id, Holder::Bar(j), Sum::at(at, &kn), foot);
            }
        }
    }

    /// What has come to a cap to its piles, the same to each.
    fn cap(&mut self, i: usize, bits: &[Bit]) {
        let id = self.f.plates[i].id.clone();
        let mut all = vec![0.0; self.cases];
        bits.iter().for_each(|b| all[b.case] += b.kn);
        self.go_through(&id, &all);
        let piles = self.f.p.structure.piles.iter();
        let own: Vec<&Pile> = piles.filter(|q| q.cap.as_str() == id).collect();
        self.piles(i, &own, &all);
    }

    /// What has come to a raft to the groups of piles under it: a column to its own piles,
    /// what lies on the raft as if a beam ran along every span between two groups.
    fn raft(&mut self, i: usize, bits: &[Bit]) {
        let id = self.f.plates[i].id.clone();
        let columns: Vec<(String, Vec<f64>)> = std::mem::take(&mut self.on_raft)
            .into_iter()
            .filter(|x| x.0 == i)
            .map(|x| (x.1, x.2))
            .collect();
        let mut all = vec![0.0; self.cases];
        bits.iter().for_each(|b| all[b.case] += b.kn);
        for (_, kn) in &columns {
            all.iter_mut().zip(kn).for_each(|(a, b)| *a += b);
        }
        self.go_through(&id, &all);
        // The groups: under a column at its node, a pile between columns where it stands.
        let mut groups: BTreeMap<String, ((i64, i64), Vec<&Pile>)> = BTreeMap::new();
        let piles = self.f.p.structure.piles.iter();
        for q in piles.filter(|q| q.cap.as_str() == id) {
            let own = (q.id.to_string(), (q.x_mm.0, q.y_mm.0));
            let column = q.column.as_ref().and_then(|c| {
                let post = self.f.posts.iter().find(|x| x.id == c.as_str())?;
                Some((post.id.clone(), post.at))
            });
            let (key, at) = column.unwrap_or(own);
            groups.entry(key).or_insert((at, Vec::new())).1.push(q);
        }
        if groups.is_empty() {
            return;
        }
        let s = &self.f.plates[i];
        let post = |(key, (at, _)): (&String, &((i64, i64), Vec<&Pile>))| Post {
            id: key.clone(),
            at: *at,
            sides: (0, 0),
            bottom: s.top - s.t - 1000,
            top: s.top,
            kn_mm3: 0.0,
        };
        let posts: Vec<Post> = groups.iter().map(post).collect();
        let sub = Frame {
            p: self.f.p,
            levels: Vec::new(),
            bars: spans(&posts, s),
            posts,
            plates: vec![Plate {
                id: id.clone(),
                contour: s.contour.clone(),
                wells: Vec::new(),
                top: s.top,
                t: s.t,
                kn_mm3: 0.0,
                kind: PlateKind::Floor,
                level: 0,
            }],
        };
        let mut lies = Down::new(sub, self.cases);
        lies.slab(0, bits);
        lies.beams();
        let takes = lies.posts;
        for ((key, (_, piles)), mut kn) in groups.iter().zip(takes) {
            for (_, own) in columns.iter().filter(|c| &c.0 == key) {
                kn.iter_mut().zip(own).for_each(|(a, b)| *a += b);
            }
            self.piles(i, piles, &kn);
        }
        // A column with no piles of its own: the nearest group takes it.
        for (column, kn) in columns.iter().filter(|c| !groups.contains_key(&c.0)) {
            let at = self.f.posts.iter().find(|x| &x.id == column).map(|x| x.at);
            let far = |q: &(i64, i64)| {
                let (x, y) = at.unwrap_or_default();
                (q.0 - x) * (q.0 - x) + (q.1 - y) * (q.1 - y)
            };
            if let Some((_, piles)) = groups.values().min_by_key(|g| far(&g.0)) {
                self.piles(i, piles, kn);
            }
        }
    }

    /// `kn` from the footing `i` to these piles, the same to each.
    fn piles(&mut self, i: usize, piles: &[&Pile], kn: &[f64]) {
        let s = &self.f.plates[i];
        let (id, under) = (s.id.clone(), s.top - s.t);
        let each: Vec<f64> = kn.iter().map(|v| v / piles.len() as f64).collect();
        for q in piles {
            self.go_through(q.id.as_str(), &each);
            let at = (q.x_mm.0, q.y_mm.0);
            self.pass(&id, q.id.as_str(), &Sum::at(at, &each), under);
        }
    }
}

/// A line along x or y between every two neighbours of `posts` on one line, where the raft
/// goes on between them.
fn spans(posts: &[Post], raft: &Plate) -> Vec<Bar> {
    let mut out = Vec::new();
    for along_x in [true, false] {
        let of = |c: &Post| if along_x { c.at } else { (c.at.1, c.at.0) };
        let mut at: Vec<(i64, i64)> = posts.iter().map(of).collect();
        at.sort_by_key(|(t, pos)| (*pos, *t));
        at.dedup();
        for w in at.windows(2) {
            let ((lo, pos), (hi, other)) = (w[0], w[1]);
            let seg = Seg {
                along_x,
                pos,
                lo,
                hi,
            };
            let mid = seg.at((lo + hi) / 2);
            if pos == other && raft.contour.contains(Pt::new(mid.0, mid.1)) {
                out.push(Bar {
                    id: String::new(),
                    seg,
                    top: raft.top,
                    b: 0,
                    h: raft.t,
                    kn_mm3: 0.0,
                    grade: false,
                    low: false,
                    flank: None,
                });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::rect;
    use sikkatu_model::{from_json_str, LoadWhat, Real, Xy};

    fn sample(rel: &str) -> Project {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures");
        from_json_str(&std::fs::read_to_string(path.join(rel)).unwrap()).unwrap()
    }

    /// Whatever lies on the house comes to its piles, case by case.
    #[test]
    fn every_load_comes_to_a_pile() {
        for name in ["house-a", "house-b"] {
            let mut p = sample(&format!("{name}/project.json"));
            p.loads = crate::cases::build(&p, 1).unwrap().0;
            let way = way_down(&p, &p.loads);
            for (case, c) in p.loads.cases.iter().enumerate() {
                let want: f64 = c.loads.iter().map(Load::kn).sum();
                let piles = p.structure.piles.iter();
                let got: f64 = piles.map(|q| way.through[q.id.as_str()][case]).sum();
                assert!(
                    (got - want).abs() < 1e-6 * want,
                    "{name} {}: {got} {want}",
                    c.id
                );
            }
            assert_eq!(way.loose, Vec::<String>::new(), "{name}");
            // Everything that comes into a part goes out of it, but at the piles.
            let mut left = way.through.clone();
            for x in &way.passes {
                let v = left.get_mut(&x.from).unwrap();
                v.iter_mut().zip(&x.kn).for_each(|(a, b)| *a -= b);
            }
            for (id, v) in left.iter().filter(|(id, _)| !id.starts_with("pil-")) {
                assert!(v.iter().all(|v| v.abs() < 1e-3), "{name} {id}: {v:?}");
            }
        }
    }

    fn bar(id: &str, a: (i64, i64), b: (i64, i64)) -> Bar {
        Bar {
            id: id.into(),
            seg: Seg::between(a, b),
            top: 3000,
            b: 200,
            h: 400,
            kn_mm3: 0.0,
            grade: false,
            low: false,
            flank: None,
        }
    }

    fn posts(at: &[(i64, i64)]) -> Vec<Post> {
        let post = |(i, at): (usize, &(i64, i64))| Post {
            id: format!("col-{}", i + 1),
            at: *at,
            sides: (300, 300),
            bottom: 0,
            top: 3000,
            kn_mm3: 0.0,
        };
        at.iter().enumerate().map(post).collect()
    }

    fn line(on: &str, a: (i64, i64), b: (i64, i64), q: [f64; 2]) -> Load {
        Load::Line {
            on: on.into(),
            what: LoadWhat::Wall,
            from: None,
            a: Xy::new(a.0, a.1),
            b: Xy::new(b.0, b.1),
            kn_m: q.map(Real),
        }
    }

    fn point(on: &str, at: (i64, i64), kn: f64) -> Load {
        Load::Point {
            on: on.into(),
            what: LoadWhat::Wall,
            from: None,
            at: Xy::new(at.0, at.1),
            kn: Real(kn),
        }
    }

    /// What goes through the elements of a small frame, all by hand, kN.
    fn through(f: Frame, loads: &[Load], want: &[(&str, f64)]) -> WayDown {
        let way = go(f, &[loads]);
        for (id, kn) in want {
            assert!(
                (way.kn(id) - kn).abs() < 1e-3,
                "{id}: {} for {kn}",
                way.kn(id)
            );
        }
        way
    }

    /// A slab of 4 by 6 m on four beams under 10 kPa, 240 kN. The strips of 4 m take
    /// 6^4 / (4^4 + 6^4) = 0.835052 of it: 100.206 kN to each beam across them, and the
    /// others get 19.794 each; every corner 60.
    #[test]
    fn two_strips_share_a_slab() {
        let p = sample("house-a/project.json");
        let mut f = Frame::new(&p);
        f.plates = vec![Plate {
            id: "slb-1".into(),
            contour: rect(0, 0, 4000, 6000),
            wells: Vec::new(),
            top: 3000,
            t: 150,
            kn_mm3: 0.0,
            kind: PlateKind::Floor,
            level: 0,
        }];
        f.bars = vec![
            bar("bem-1", (0, 0), (4000, 0)),
            bar("bem-2", (0, 6000), (4000, 6000)),
            bar("bem-3", (0, 0), (0, 6000)),
            bar("bem-4", (4000, 0), (4000, 6000)),
        ];
        f.posts = posts(&[(0, 0), (4000, 0), (0, 6000), (4000, 6000)]);
        let load = Load::Area {
            on: "slb-1".into(),
            what: LoadWhat::People,
            from: None,
            kpa: Real(10.0),
            contour: vec![
                Xy::new(0, 0),
                Xy::new(4000, 0),
                Xy::new(4000, 6000),
                Xy::new(0, 6000),
            ],
            holes: Vec::new(),
        };
        let want = [
            ("slb-1", 240.0),
            ("bem-1", 19.794),
            ("bem-2", 19.794),
            ("bem-3", 100.206),
            ("bem-4", 100.206),
            ("col-1", 60.0),
            ("col-4", 60.0),
        ];
        through(f, &[load], &want);
    }

    /// A load that grows from 0 to 12 kN/m along 6 m: 36 kN, a third of it to its low end.
    #[test]
    fn a_growing_load_leans_to_its_heavy_end() {
        let p = sample("house-a/project.json");
        let mut f = Frame::new(&p);
        f.plates.clear();
        f.bars = vec![bar("bem-1", (0, 0), (6000, 0))];
        f.posts = posts(&[(0, 0), (6000, 0)]);
        let load = line("bem-1", (0, 0), (6000, 0), [0.0, 12.0]);
        through(f, &[load], &[("col-1", 12.0), ("col-2", 24.0)]);
    }

    /// Two beams of 3 m meet with nothing under their joint and carry as one of 6 m: 12 kN
    /// at 1.5 m give 9 to the near column and 3 through the second beam to the far one.
    #[test]
    fn beams_of_one_line_carry_as_one() {
        let p = sample("house-a/project.json");
        let mut f = Frame::new(&p);
        f.plates.clear();
        f.bars = vec![
            bar("bem-1", (0, 0), (3000, 0)),
            bar("bem-2", (3000, 0), (6000, 0)),
        ];
        f.posts = posts(&[(0, 0), (6000, 0)]);
        let want = [
            ("bem-1", 12.0),
            ("bem-2", 3.0),
            ("col-1", 9.0),
            ("col-2", 3.0),
        ];
        let way = through(f, &[point("bem-1", (1500, 0), 12.0)], &want);
        let first = &way.passes[0];
        let ends = (first.from.as_str(), first.to.as_str());
        assert_eq!((ends, first.at), (("bem-1", "bem-2"), [3000, 0, 2800]));
    }

    /// A beam of 1 m hangs from a column that a beam of 4 m goes on beyond; across its tip
    /// lies the end of a third one of 3 m with 10 kN in its middle. 5 kN come to the tip, so
    /// the column gets 5 * (1 + 1 / 4) = 6.25 and the far one is lifted by 5 / 4 = 1.25.
    #[test]
    fn a_beam_that_hangs_lifts_the_far_column() {
        let p = sample("house-a/project.json");
        let mut f = Frame::new(&p);
        f.plates.clear();
        f.bars = vec![
            bar("bem-1", (0, 0), (4000, 0)),
            bar("bem-2", (4000, 0), (5000, 0)),
            bar("bem-3", (5000, 0), (5000, 3000)),
        ];
        f.posts = posts(&[(0, 0), (4000, 0), (5000, 3000)]);
        let want = [
            ("bem-2", 5.0),
            ("col-1", -1.25),
            ("col-2", 6.25),
            ("col-3", 5.0),
        ];
        through(f, &[point("bem-3", (5000, 1500), 10.0)], &want);
    }

    /// A column that stands on a beam: its load goes down once more.
    #[test]
    fn a_column_may_stand_on_a_beam() {
        let p = sample("house-a/project.json");
        let mut f = Frame::new(&p);
        f.plates.clear();
        f.bars = vec![bar("bem-1", (0, 0), (4000, 0))];
        f.posts = posts(&[(0, 0), (4000, 0), (1000, 0)]);
        (f.posts[2].bottom, f.posts[2].top) = (3000, 6000);
        let want = [
            ("col-3", 8.0),
            ("bem-1", 8.0),
            ("col-1", 6.0),
            ("col-2", 2.0),
        ];
        through(f, &[point("col-3", (1000, 0), 8.0)], &want);
    }
}
