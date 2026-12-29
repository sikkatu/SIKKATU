// SPDX-License-Identifier: AGPL-3.0-or-later
//! Where the frame goes: columns, beams and the fields of the slabs.
//!
//! The columns and the main beams are those of the light frame
//! (`sikkatu_model::frame`), which the generator of plans keeps the openings clear of.
//! A deck is the floor of a storey or the roof over one. On each deck:
//!
//! * a main beam runs along every span with a floor, a flat roof or a ring under a
//!   pitched one on a side of it or a wall on it, and stops where the air of a room two
//!   storeys high begins on both sides; no partition asks for a beam, the slab bears it;
//! * the edge of the floor round such an opening has a beam; one that ends in a field goes
//!   on to the nearest beam;
//! * the opening of a stair gets beams across its field on the axes next to it, where the
//!   strip between the opening and the beams round it would be wider than `strip_mm`.
//!
//! The fields of the slab are what the beams part the deck into; the slab of a flat roof
//! goes out to the edge of the roof.
//!
//! Under a pitched roof the beams at the top of the storey make a ring in every bay, the
//! columns go on up to the underside of the roof where it is `post_mm` or more above, and
//! a beam joins the tops of two neighbours of one height. There the ring is left out when
//! no wall stands in the bay: nothing needs it. Under a hip, and under a gable that turns with
//! the wings of a house, the columns end with their storey and its beams are all there are: the
//! posts of the roof stand on those (`roof.run`), and concrete farther up would be in the way
//! of its ridge or of its valley. Rafters lie on these beams; they are not part of the frame.
//!
//! Under a terrace on the roof of the lower storey the slab lies lower than the floor of the rooms
//! beside it, and so do the beams and the columns that hold nothing but that slab. The beam between
//! the two has its top at the floor and is deep enough for the lower slab to end in its side: no
//! shallower than the step with that slab.

use std::collections::{BTreeMap, BTreeSet};

use sikkatu_geom::ortho::{Mask, Rect};
use sikkatu_geom::{Location, Poly, Pt};
use sikkatu_model::roof::{edges, slopes_of, EdgeKind};
use sikkatu_model::{GridDir, Roof, RoofKind, RoofPlane, Xyz};

use crate::map::{Map, Seg, Step};
use crate::rules::{down_to, struct_rules, up};
use crate::sizes::{LineOf, NoRoom, Part, Wanted};

/// The floor of storey `k`, or the roof over storey `k - 1`: a deck may be both, where
/// the storey above is smaller.
pub(crate) struct Deck {
    pub k: usize,
    pub z: i64,
    pub floor: Mask,
    pub air: Mask,
    pub roof: Mask,
}

impl Deck {
    fn of(m: &Map, k: usize) -> Deck {
        let n = m.levels.len();
        let cells = 0..m.rooms[0].len();
        let over = |c: usize| k < n && m.covers(k, c);
        Deck {
            k,
            z: m.top(k - 1),
            floor: cells
                .clone()
                .map(|c| k < n && m.rooms[k][c].is_some())
                .collect(),
            air: cells.clone().map(|c| k < n && m.air[k][c]).collect(),
            roof: cells.map(|c| m.covered(k - 1, c) && !over(c)).collect(),
        }
    }

    /// Something to bear lies over cell `c`.
    pub fn bears(&self, c: usize) -> bool {
        self.floor[c] || self.roof[c]
    }
}

/// A beam between two supports.
#[derive(Clone, Debug, PartialEq)]
pub struct BeamLine {
    pub seg: Seg,
    pub deck: usize,
    /// The storey of the model it belongs to, and whether it is a roof beam there.
    pub storey: usize,
    pub roof: bool,
    pub top_z: i64,
    /// Its top is above the storey, on columns that go on up to a pitched roof.
    pub raised: bool,
    /// How much lower than the floor its top is, under the slab of a terrace on a roof.
    pub low: i64,
    /// Of a beam between a floor and such a slab: how much lower that lies.
    pub step: i64,
    /// It hangs from the column at one end; a beam goes on beyond that column.
    pub hangs: bool,
    pub b_mm: i64,
    pub h_mm: i64,
}

/// A beam where the floor steps down goes on so far under the lower slab, and so far under its top
/// at the least, mm (PR 5.7).
const STEP_UNDER_MM: i64 = 50;
const STEP_LEG_MM: i64 = 200;

/// A beam at the floor in one line with a lower one beyond a column is so much deeper than the step
/// between them: the top bars of the lower one go straight into it over its own lower bars.
const STEP_BARS_MM: i64 = 150;

impl BeamLine {
    /// The line of its deck it is of.
    pub fn line(&self) -> LineOf {
        LineOf {
            deck: self.deck,
            raised: self.raised,
            low: self.low > 0,
            along_x: self.seg.along_x,
            pos: self.seg.pos,
        }
    }

    /// Whether a beam across this one may end on it at `q`.
    pub fn holds(&self, q: (i64, i64)) -> bool {
        self.seg.passes(q) || self.hangs && self.seg.hit(q).is_some()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ColumnLine {
    pub at: (i64, i64),
    pub top_z: i64,
    /// The highest storey it stands in.
    pub storey: usize,
    /// Its sides along X and along Y.
    pub sides: [i64; 2],
}

/// A part of a slab between beams.
#[derive(Clone, Debug)]
pub(crate) struct Field {
    pub deck: usize,
    pub roof: bool,
    pub contour: Vec<Pt>,
    pub two_way: bool,
    pub thickness_mm: i64,
    /// How much lower than its storey it lies.
    pub drop: i64,
    /// The stairs whose openings are in it, by their index in the model.
    pub wells: Vec<usize>,
}

pub(crate) struct Scheme {
    pub decks: Vec<Deck>,
    pub columns: Vec<ColumnLine>,
    pub beams: Vec<BeamLine>,
    pub fields: Vec<Field>,
}

/// The underside of the pitched roofs over the point `q`, the lowest of them, rounded
/// down; `None` where no plane lies.
fn roof_over(m: &Map, q: (i64, i64)) -> Option<i64> {
    let planes =
        m.p.arch
            .roofs
            .iter()
            .filter(|r| r.kind != RoofKind::Flat)
            .flat_map(|r| &r.planes);
    planes
        .filter_map(|r| {
            let ring: Vec<Pt> = r.points.iter().map(|v| Pt::new(v.0 .0, v.1 .0)).collect();
            if !Poly::new(ring).contains(Pt::new(q.0, q.1)) {
                return None;
            }
            height(&r.points, q)
        })
        .min()
}

/// The height of the plane of `v` over `q`, rounded down.
fn height(v: &[Xyz], q: (i64, i64)) -> Option<i64> {
    let p = |i: usize| {
        let a = &v[i % v.len()];
        [a.0 .0, a.1 .0, a.2 .0].map(i128::from)
    };
    (0..v.len()).find_map(|i| {
        let (a, b, c) = (p(i), p(i + 1), p(i + 2));
        let (u, w) = (
            [0, 1, 2].map(|k| b[k] - a[k]),
            [0, 1, 2].map(|k| c[k] - a[k]),
        );
        let nx = u[1] * w[2] - u[2] * w[1];
        let ny = u[2] * w[0] - u[0] * w[2];
        let nz = u[0] * w[1] - u[1] * w[0];
        if nz == 0 {
            return None;
        }
        let rise = -(nx * (i128::from(q.0) - a[0]) + ny * (i128::from(q.1) - a[1]));
        let (rise, nz) = if nz < 0 { (-rise, -nz) } else { (rise, nz) };
        i64::try_from(a[2] + rise.div_euclid(nz)).ok()
    })
}

/// What a line of beams on one deck needs along it.
struct Lines<'a, 'b> {
    m: &'a Map<'b>,
    deck: &'a Deck,
    /// Beams with a support at each end, and those that hang from one.
    done: Vec<Seg>,
    hung: BTreeSet<Seg>,
    /// Stretches that still lack one.
    loose: Vec<Seg>,
}

impl Lines<'_, '_> {
    /// The parts of a line the openings of stairs cut, out to the axes next to them: a
    /// beam ends on a beam, and beams lie on axes.
    fn cuts(&self, s: &Seg) -> Vec<(i64, i64)> {
        if self.deck.k >= self.m.levels.len() {
            return Vec::new();
        }
        let dir = if s.along_x { GridDir::X } else { GridDir::Y };
        let axes = || {
            self.m
                .p
                .grid
                .iter()
                .filter(move |g| g.dir == dir)
                .map(|g| g.pos_mm.0)
        };
        self.m.wells[self.deck.k]
            .iter()
            .filter_map(|w| {
                let (a, b, c, d) = if s.along_x {
                    (w.y0, w.y1, w.x0, w.x1)
                } else {
                    (w.x0, w.x1, w.y0, w.y1)
                };
                let through = a < s.pos && s.pos < b;
                let lo = axes().filter(|&t| t <= c).max().unwrap_or(c);
                let hi = axes().filter(|&t| t >= d).min().unwrap_or(d);
                through.then_some((lo, hi))
            })
            .collect()
    }

    fn cut(&self, s: &Seg, lo: i64, hi: i64) -> bool {
        self.cuts(s).iter().any(|(a, b)| *a < hi && lo < *b)
    }

    fn wall_above(&self, s: &Seg, step: &Step) -> bool {
        let part = Seg {
            lo: step.lo,
            hi: step.hi,
            ..*s
        };
        self.deck.k < self.m.levels.len() && self.m.walls_on(self.deck.k, &part).any(|w| w.external)
    }

    /// What a beam along `along_x` may end on at `q`: a column, a beam across it that goes
    /// on through the point, the end of one that hangs.
    fn holds(&self, along_x: bool, q: (i64, i64)) -> bool {
        let on = |d: &Seg| d.passes(q) || self.hung.contains(d) && d.hit(q).is_some();
        self.m.nodes.contains(&q) || self.done.iter().any(|d| d.along_x != along_x && on(d))
    }

    /// The main beams along the spans of the frame, in stretches a wall, a floor or a roof
    /// needs. A stretch that ends at the air goes on through it to a column close by, or
    /// hangs from its own column when it is short and a beam no shorter goes on beyond that
    /// column.
    fn main(&mut self) {
        let r = &struct_rules().beam;
        let mut short: Vec<Seg> = Vec::new();
        let spans: Vec<Seg> = self
            .m
            .frame
            .spans
            .iter()
            .map(|s| Seg::between(s.a, s.b))
            .collect();
        for s in &spans {
            let mut run: Option<(i64, i64)> = None;
            let mut runs: Vec<(i64, i64)> = Vec::new();
            for step in self.m.steps(s) {
                let needed = self.deck.bears(step.low)
                    || self.deck.bears(step.high)
                    || self.wall_above(s, &step);
                if needed && !self.cut(s, step.lo, step.hi) {
                    run = Some((run.map_or(step.lo, |r| r.0), step.hi));
                } else {
                    runs.extend(run.take());
                }
            }
            runs.extend(run);
            // Beams across hold the two parts of one a stair cuts.
            let cuts = self.cuts(s);
            for &(lo, hi) in cuts.iter().filter(|(lo, hi)| *lo < s.hi && s.lo < *hi) {
                for t in [lo, hi] {
                    if s.lo < t && t < s.hi {
                        self.loose.push(Seg {
                            along_x: !s.along_x,
                            pos: t,
                            lo: s.pos,
                            hi: s.pos,
                        });
                    }
                }
            }
            for (lo, hi) in runs {
                let (part, left) = (Seg { lo, hi, ..*s }, s.span() - (hi - lo));
                let through = !self.cut(s, s.lo, s.hi);
                if left == 0 || (lo == s.lo || hi == s.hi) && left <= r.over_air_mm && through {
                    self.done.push(*s);
                } else if (lo == s.lo || hi == s.hi) && hi - lo <= r.hang_mm {
                    short.push(part);
                } else {
                    self.loose.push(part);
                }
            }
        }
        for s in short {
            let goes_on = self.done.iter().any(|d| {
                d.along_x == s.along_x
                    && d.pos == s.pos
                    && (d.hi == s.lo || d.lo == s.hi)
                    && d.span() >= s.span()
            });
            if goes_on {
                self.done.push(s);
                self.hung.insert(s);
            } else {
                self.loose.push(s);
            }
        }
    }

    /// The edges of the floor round the air of a room two storeys high.
    fn edges(&mut self) {
        let (xs, ys) = (self.m.ras.xs(), self.m.ras.ys());
        for along_x in [true, false] {
            let (along, across) = if along_x { (xs, ys) } else { (ys, xs) };
            let (Some(&lo), Some(&hi)) = (along.get(1), along.get(along.len().wrapping_sub(2)))
            else {
                continue;
            };
            for &pos in &across[1..across.len() - 1] {
                let line = Seg {
                    along_x,
                    pos,
                    lo,
                    hi,
                };
                let mut run: Option<(i64, i64)> = None;
                let mut runs = Vec::new();
                for step in self.m.steps(&line) {
                    let d = self.deck;
                    let edge = d.floor[step.low] && d.air[step.high]
                        || d.air[step.low] && d.floor[step.high];
                    let part = Seg {
                        lo: step.lo,
                        hi: step.hi,
                        ..line
                    };
                    let there = |v: &[Seg]| v.iter().any(|s| s.shared(&part).is_some());
                    if edge && !there(&self.done) && !there(&self.loose) {
                        run = Some((run.map_or(step.lo, |r| r.0), step.hi));
                    } else {
                        runs.extend(run.take());
                    }
                }
                runs.extend(run);
                self.loose
                    .extend(runs.into_iter().map(|(lo, hi)| Seg { lo, hi, ..line }));
            }
        }
    }

    /// The first support of the line of `s` beyond `from`, over the floor or, when
    /// `anywhere`, over the air too.
    fn reach(&self, s: &Seg, from: i64, upward: bool, anywhere: bool) -> Option<i64> {
        let mut t = from;
        loop {
            let step = self.m.next_step(s, t, upward)?;
            let over = |c: usize| self.deck.bears(c) || anywhere && self.deck.air[c];
            if !(over(step.low) && over(step.high)) || self.cut(s, step.lo, step.hi) {
                return None;
            }
            t = if upward { step.hi } else { step.lo };
            if self.holds(s.along_x, s.at(t)) {
                return Some(t);
            }
        }
    }

    /// Gives every loose stretch its supports: those that have them already first, then
    /// the one that is shortest when it goes on to the next beams.
    fn settle(&mut self) {
        while !self.loose.is_empty() {
            // A beam across a stretch parts it in two.
            let mut parts: Vec<Seg> = Vec::new();
            for s in std::mem::take(&mut self.loose) {
                let mut cuts: Vec<i64> = self
                    .m
                    .steps(&s)
                    .iter()
                    .map(|x| x.lo)
                    .filter(|&t| t > s.lo && self.holds(s.along_x, s.at(t)))
                    .collect();
                cuts.push(s.hi);
                let mut lo = s.lo;
                for hi in cuts {
                    parts.push(Seg { lo, hi, ..s });
                    lo = hi;
                }
            }
            parts.sort();
            parts.dedup();
            self.loose = parts;
            let whole =
                |x: &Self, s: &Seg| s.lo < s.hi && s.ends().iter().all(|&q| x.holds(s.along_x, q));
            if let Some(i) = (0..self.loose.len()).find(|&i| whole(self, &self.loose[i])) {
                let s = self.loose.remove(i);
                self.done.push(s);
                continue;
            }
            let mut best: Option<(i64, usize, Seg)> = None;
            for anywhere in [false, true] {
                for (i, s) in self.loose.iter().enumerate() {
                    let end = |t: i64, upward: bool| {
                        if s.lo < s.hi && self.holds(s.along_x, s.at(t)) {
                            Some(t)
                        } else {
                            self.reach(s, t, upward, anywhere)
                        }
                    };
                    let (Some(lo), Some(hi)) = (end(s.lo, false), end(s.hi, true)) else {
                        continue;
                    };
                    let longer = Seg { lo, hi, ..*s };
                    if best
                        .as_ref()
                        .is_none_or(|b| (longer.span(), i) < (b.0, b.1))
                    {
                        best = Some((longer.span(), i, longer));
                    }
                }
                if best.is_some() {
                    break;
                }
            }
            // Nothing holds what is left: the check of the load path says so.
            let Some((_, i, s)) = best else {
                self.done.append(&mut self.loose);
                break;
            };
            self.loose.remove(i);
            self.done.push(s);
            // What it runs along is part of it.
            self.loose.retain(|o| {
                !(o.along_x == s.along_x && o.pos == s.pos && s.lo <= o.lo && o.hi <= s.hi)
            });
        }
        self.done.sort();
        self.done.dedup();
    }
}

/// The cells of a deck joined over the edges no beam runs along.
pub(crate) struct Pieces<'a, 'b> {
    m: &'a Map<'b>,
    /// A beam along the lower and along the left edge of each cell.
    below: Vec<bool>,
    left: Vec<bool>,
}

impl<'a, 'b> Pieces<'a, 'b> {
    pub fn new(m: &'a Map<'b>, beams: &[Seg]) -> Pieces<'a, 'b> {
        let none = vec![false; m.rooms[0].len()];
        let mut p = Pieces {
            m,
            below: none.clone(),
            left: none,
        };
        for s in beams {
            for step in m.steps(s) {
                if s.along_x {
                    p.below[step.high] = true;
                } else {
                    p.left[step.high] = true;
                }
            }
        }
        p
    }

    /// The neighbour of cell `c` to the left, right, below, above that no beam parts
    /// from it.
    fn next(&self, c: usize, side: usize) -> Option<usize> {
        let (nx, ny) = self.m.ras.dims();
        let (i, j) = (c % nx, c / nx);
        match side {
            0 => (i > 0 && !self.left[c]).then(|| c - 1),
            1 => (i + 1 < nx && !self.left[c + 1]).then(|| c + 1),
            2 => (j > 0 && !self.below[c]).then(|| c - nx),
            _ => (j + 1 < ny && !self.below[c + nx]).then(|| c + nx),
        }
    }

    /// Whether a beam runs along that side of cell `c`.
    fn beam(&self, c: usize, side: usize) -> bool {
        let (nx, ny) = self.m.ras.dims();
        match side {
            0 => self.left[c],
            1 => c % nx + 1 < nx && self.left[c + 1],
            2 => self.below[c],
            _ => c / nx + 1 < ny && self.below[c + nx],
        }
    }

    fn pieces(&self, on: &Mask) -> Vec<Vec<usize>> {
        let mut seen = vec![false; on.len()];
        let mut out = Vec::new();
        for start in 0..on.len() {
            if !on[start] || seen[start] {
                continue;
            }
            let (mut piece, mut stack) = (Vec::new(), vec![start]);
            seen[start] = true;
            while let Some(c) = stack.pop() {
                piece.push(c);
                for side in 0..4 {
                    if let Some(n) = self.next(c, side).filter(|&n| on[n] && !seen[n]) {
                        seen[n] = true;
                        stack.push(n);
                    }
                }
            }
            piece.sort_unstable();
            out.push(piece);
        }
        out
    }

    /// How far the slab goes from cell `c` along x (`true`) or y: the two ends, and
    /// whether a beam holds each.
    pub fn reach(&self, on: &Mask, c: usize, along_x: bool) -> [(i64, bool); 2] {
        [0, 1].map(|k| {
            let side = usize::from(!along_x) * 2 + k;
            let mut at = c;
            while let Some(n) = self.next(at, side).filter(|&n| on[n]) {
                at = n;
            }
            let r = self.m.ras.cell(at);
            let t = [r.x0, r.x1, r.y0, r.y1][side];
            (t, self.beam(at, side))
        })
    }
}

/// The beams beside the opening `w` of a stair in a field: across the whole field along
/// one direction, on the axis next to an edge that lies farther than a strip from the side
/// of the field; between those the slab beyond the other two edges spans, and gets a beam
/// of its own next to the opening where that is too far. Of the two directions the one
/// with fewer edges without an axis near them, then the one with shorter beams.
fn beside_well(m: &Map, pieces: &Pieces, on: &Mask, w: &Rect) -> Vec<Seg> {
    let r = &struct_rules().slab;
    let centre = (0..on.len()).find(|&c| on[c] && w.contains_rect(&m.ras.cell(c)));
    let Some(c) = centre else {
        return Vec::new();
    };
    // The sides of the field and of the opening across `along_x`, the axes next to it.
    let across = |along_x: bool| {
        let [(f0, _), (f1, _)] = pieces.reach(on, c, !along_x);
        let (w0, w1) = if along_x { (w.y0, w.y1) } else { (w.x0, w.x1) };
        let dir = if along_x { GridDir::Y } else { GridDir::X };
        let axes = || {
            m.p.grid
                .iter()
                .filter(move |g| g.dir == dir)
                .map(|g| g.pos_mm.0)
        };
        let low = axes().filter(|&t| f0 < t && t <= w0 && w0 - t <= r.strip_mm);
        let high = axes().filter(|&t| w1 <= t && t < f1 && t - w1 <= r.strip_mm);
        [(w0 - f0, f0, low.max()), (f1 - w1, f1, high.min())]
    };
    let mut best: Option<((usize, i64), Vec<Seg>)> = None;
    for along_x in [true, false] {
        let (here, there) = (across(along_x), across(!along_x));
        let mut missing = 0;
        let mut found = Vec::new();
        let mut held = [here[0].1, here[1].1];
        for (k, (gap, _, axis)) in here.into_iter().enumerate() {
            if gap <= r.strip_mm {
                continue;
            }
            let Some(pos) = axis else {
                missing += 1;
                continue;
            };
            held[k] = pos;
            found.push(Seg {
                along_x,
                pos,
                lo: there[0].1,
                hi: there[1].1,
            });
        }
        for (gap, _, axis) in there {
            if gap <= r.strip_mm || held[1] - held[0] <= r.beside_mm {
                continue;
            }
            match axis {
                Some(pos) => found.push(Seg {
                    along_x: !along_x,
                    pos,
                    lo: held[0],
                    hi: held[1],
                }),
                None => missing += 1,
            }
        }
        let key = (missing, found.iter().map(Seg::span).sum());
        if best.as_ref().is_none_or(|b| key < b.0) {
            best = Some((key, found));
        }
    }
    best.map_or(Vec::new(), |b| b.1)
}

/// The slopes of the roofs under which no column goes farther up than its storey: of a hip, and
/// of any roof with a valley.
fn with_low_columns(m: &Map) -> Vec<Poly> {
    let valley = |r: &Roof| {
        let edges = edges(&slopes_of(r));
        edges.iter().any(|e| e.kind == EdgeKind::Valley)
    };
    let roofs = m.p.arch.roofs.iter();
    let low = roofs.filter(|r| r.kind == RoofKind::Hip || valley(r));
    let of = |f: &RoofPlane| {
        let ring = f.points.iter().map(|v| Pt::new(v.0 .0, v.1 .0));
        Poly::new(ring.collect())
    };
    low.flat_map(|r| &r.planes).map(of).collect()
}

impl Scheme {
    /// The frame of a plan; `want` says what sizes it has beyond those of the rules.
    pub fn new(m: &Map, want: &Wanted) -> Result<Scheme, Box<NoRoom>> {
        let r = struct_rules();
        let n = m.levels.len();
        let decks: Vec<Deck> = (1..=n).map(|k| Deck::of(m, k)).collect();
        // The columns: how high each stands, and how high it would with the least sides.
        let low = with_low_columns(m);
        let ends_there = |x: i64, y: i64| {
            let mut all = low.iter().map(|p| p.locate(Pt::new(x, y)));
            all.any(|at| at != Location::Outside)
        };
        let mut columns: Vec<ColumnLine> = Vec::new();
        let mut usual: Vec<(usize, i64)> = Vec::new();
        for &(x, y) in &m.nodes {
            let around: Vec<usize> = (0..m.rooms[0].len())
                .filter(|&c| {
                    let q = m.ras.cell(c);
                    q.x0 <= x && x <= q.x1 && q.y0 <= y && y <= q.y1
                })
                .collect();
            let storey = (0..n)
                .rev()
                .find(|&l| around.iter().any(|&c| m.covered(l, c)))
                .unwrap_or(0);
            let top = m.top(storey) - m.low(storey + 1, &around);
            // The lowest point of the roof over the head of the column.
            let head = |sides: [i64; 2]| {
                let half = sides.map(|s| s / 2);
                let under = [(-1, -1), (-1, 1), (1, -1), (1, 1)]
                    .iter()
                    .filter(|_| !ends_there(x, y))
                    .filter_map(|(i, j)| roof_over(m, (x + i * half[0], y + j * half[1])))
                    .min()
                    .map(|z| down_to(z, r.roof.round_mm));
                under.filter(|z| z - top >= r.roof.post_mm).unwrap_or(top)
            };
            let least = [r.column.side_min_mm; 2];
            let (sides, _) = want.sides(Part::Column(x, y), least);
            usual.push((storey, head(least)));
            columns.push(ColumnLine {
                at: (x, y),
                top_z: head(sides),
                storey,
                sides,
            });
        }
        // A larger column ends lower under a slope. The heads that are level while all the
        // columns are of one size stay level with it: the beams under the ridge go from one to
        // the next.
        let mut lowest: BTreeMap<(usize, i64), i64> = BTreeMap::new();
        for (c, at) in columns.iter().zip(&usual) {
            let low = lowest.entry(*at).or_insert(c.top_z);
            *low = c.top_z.min(*low);
        }
        for (c, at) in columns.iter_mut().zip(&usual) {
            c.top_z = lowest[at];
        }
        let head = |q: (i64, i64)| columns.iter().find(|c| c.at == q);
        let mut beams: Vec<BeamLine> = Vec::new();
        for deck in &decks {
            let mut lines = Lines {
                m,
                deck,
                done: Vec::new(),
                hung: BTreeSet::new(),
                loose: Vec::new(),
            };
            lines.main();
            lines.edges();
            lines.settle();
            // Beams beside the openings of stairs, then the fields with them.
            if deck.k < n {
                for w in &m.wells[deck.k] {
                    let pieces = Pieces::new(m, &lines.done);
                    let more = beside_well(m, &pieces, &deck.floor, w);
                    lines.loose.extend(more);
                    lines.settle();
                }
            }
            for s in &lines.done {
                let steps = m.steps(s);
                let of_floor = deck.k < n
                    && (steps.iter().any(|x| {
                        [x.low, x.high]
                            .iter()
                            .any(|&c| deck.floor[c] || deck.air[c])
                    }) || m.walls_on(deck.k, s).next().is_some());
                let ends = s.ends().map(|q| head(q).map(|c| (c.top_z, c.storey)));
                let raised = match ends {
                    [Some((a, i)), Some((b, j))] if a == b && a > deck.z => {
                        i + 1 == deck.k && j + 1 == deck.k
                    }
                    _ => false,
                };
                // Lower only where nothing at the height of the floor lies on it: no room on
                // either side, all along it.
                let sides: Vec<usize> = steps.iter().flat_map(|x| [x.low, x.high]).collect();
                let low = if of_floor { m.low(deck.k, &sides) } else { 0 };
                let lowest = sides.iter().map(|c| m.low(deck.k, &[*c])).max();
                let step = lowest.filter(|_| of_floor).unwrap_or(0) - low;
                let line = |top_z: i64, raised: bool| BeamLine {
                    seg: *s,
                    deck: deck.k,
                    storey: if of_floor { deck.k } else { deck.k - 1 },
                    roof: !of_floor,
                    top_z,
                    raised,
                    low,
                    step,
                    hangs: lines.hung.contains(s),
                    b_mm: 0,
                    h_mm: 0,
                };
                // Under a pitched roof a bay without a wall needs no beam below its roof,
                // unless its columns would stand too high without one.
                let walls = m.walls_on(deck.k - 1, s).any(|w| w.full);
                let free = s.ends().iter().any(|&q| {
                    let low = beams
                        .iter()
                        .filter(|b| b.seg.along_x == s.along_x && b.seg.hit(q).is_some())
                        .map(|b| b.top_z)
                        .max()
                        .unwrap_or(m.levels[0].elevation_mm.0);
                    let top = head(q).map_or(0, |c| c.top_z);
                    top - low > r.column.free_height_sides * r.column.side_min_mm
                });
                if !raised || of_floor || walls || free {
                    beams.push(line(deck.z - low, false));
                }
                if let (true, [Some((top, _)), _]) = (raised && !of_floor, ends) {
                    beams.push(line(top, true));
                }
            }
        }
        beams.sort_by_key(|b| (b.deck, b.raised, !b.seg.along_x, b.seg.pos, b.seg.lo));
        let mut s = Scheme {
            decks,
            columns,
            beams,
            fields: Vec::new(),
        };
        s.size_beams(m, want, 0)?;
        s.lay_slabs(m, want);
        // Between a floor and a lower slab a beam is as deep as the step with that slab: known when
        // the slabs are.
        let slab = |s: &Scheme, b: &BeamLine| {
            let of = s.fields.iter().filter(|f| f.deck == b.deck && f.drop > 0);
            of.map(|f| f.thickness_mm).max().unwrap_or(0)
        };
        let thick = s.beams.iter().filter(|b| b.step > 0).map(|b| slab(&s, b));
        if let Some(thick) = thick.max() {
            s.size_beams(m, want, thick)?;
        }
        Ok(s)
    }

    /// The beams of deck `k` as lines, for what lies between them.
    pub fn lines_of(&self, k: usize) -> Vec<Seg> {
        self.beams
            .iter()
            .filter(|b| b.deck == k)
            .map(|b| b.seg)
            .collect()
    }

    /// The beams another beam of the deck ends on, by their place in `beams`: the end at
    /// `q` of a beam along `along_x` with its top at `top_z`.
    pub fn carrier(&self, deck: usize, along_x: bool, top_z: i64, q: (i64, i64)) -> Option<usize> {
        // A lower beam ends in the side of one at the floor.
        let level = |b: &BeamLine| b.top_z == top_z || !b.raised && b.top_z > top_z && b.step > 0;
        self.beams
            .iter()
            .position(|b| b.deck == deck && b.seg.along_x != along_x && level(b) && b.holds(q))
    }

    /// The openings of the storey below under the beam `b` leave it so much room, mm; None of a
    /// beam over none.
    fn room_under(m: &Map, b: &BeamLine) -> Option<i64> {
        if b.raised {
            return None;
        }
        let below = b.deck - 1;
        let over = |&&(lo, hi, _): &&(i64, i64, i64)| lo < b.seg.hi && b.seg.lo < hi;
        let room = |&(_, _, head): &(i64, i64, i64)| m.levels[below].height_mm.0 - b.low - head;
        m.walls_on(below, &b.seg)
            .flat_map(|w| w.heads.iter().filter(over).map(room))
            .min()
    }

    /// Depths and widths: one section along a line of a deck, by its longest span; no
    /// deeper than the openings below leave and than one can walk under, and no beam deeper
    /// than the one it lies on.
    ///
    /// A line whose section a person has fixed has it, or there is no frame: over an opening
    /// that leaves less room, and on a beam that is less deep and may not be deeper. The others
    /// follow: a beam under a deeper one grows, one that lies on a fixed one is no deeper
    /// than it.
    ///
    /// `thick`: of the slab that ends in the side of a beam between two heights.
    fn size_beams(&mut self, m: &Map, want: &Wanted, thick: i64) -> Result<(), Box<NoRoom>> {
        let r = &struct_rules().beam;
        let said: Vec<Option<(String, [i64; 2])>> = self
            .beams
            .iter()
            .map(|b| {
                let s = want.fixed.get(Part::Beam(b.line()))?;
                Some((s.of.clone(), s.size.sides()?))
            })
            .collect();
        let rooms: Vec<Option<i64>> = self.beams.iter().map(|b| Self::room_under(m, b)).collect();
        // No beam is deeper than this.
        let mut most: Vec<i64> = Vec::new();
        for ((b, said), room) in self.beams.iter().zip(&said).zip(&rooms) {
            most.push(match said {
                Some((of, [_, h])) => {
                    if let Some(room) = room.filter(|room| room < h) {
                        return Err(Box::new(NoRoom::Opening {
                            of: of.clone(),
                            beam: b.seg,
                            line: b.line(),
                            h_mm: *h,
                            most_mm: down_to(room, struct_rules().sizes.step_mm),
                        }));
                    }
                    *h
                }
                None => {
                    let under = m.levels[b.deck - 1].height_mm.0 - b.low - r.head_mm;
                    let head = if b.raised {
                        i64::MAX
                    } else {
                        under.max(r.h_min_mm)
                    };
                    let room = room.map_or(i64::MAX, |v| v.max(r.b_min_mm));
                    down_to(room.min(head), r.step_mm)
                }
            });
        }
        // The beams of a line are built as one, with the same bars all along: they are as deep and
        // as wide as each other.
        let lines: Vec<LineOf> = self.beams.iter().map(BeamLine::line).collect();
        let mates: Vec<Vec<usize>> = lines
            .iter()
            .map(|l| (0..lines.len()).filter(|k| lines[*k] == *l).collect())
            .collect();
        let mut most: Vec<i64> = (0..most.len())
            .map(|i| mates[i].iter().map(|k| most[*k]).min().unwrap_or(most[i]))
            .collect();
        // What each end lies on, when that is a beam.
        let lies: Vec<(usize, usize)> = (0..self.beams.len())
            .flat_map(|i| {
                let b = &self.beams[i];
                let ends = b.seg.ends().into_iter().filter(|q| !m.nodes.contains(q));
                let on = ends.filter_map(|q| self.carrier(b.deck, b.seg.along_x, b.top_z, q));
                on.map(|j| (i, j)).collect::<Vec<_>>()
            })
            .collect();
        // By how much the underside of a beam as deep as the other is farther down.
        let under = |i: usize, j: usize| self.beams[i].low - self.beams[j].low;
        loop {
            let mut changed = false;
            for &(i, j) in &lies {
                if most[j] >= most[i] + under(i, j) {
                    continue;
                }
                if let Some((of, [_, h])) = &said[i] {
                    let (b, on) = (&self.beams[i], &self.beams[j]);
                    return Err(Box::new(match &said[j] {
                        Some((on_of, _)) => NoRoom::OnLess {
                            of: of.clone(),
                            beam: b.seg,
                            line: b.line(),
                            h_mm: *h,
                            on_of: on_of.clone(),
                            on: on.seg,
                            on_line: on.line(),
                            on_mm: most[j],
                        },
                        None => NoRoom::Opening {
                            of: of.clone(),
                            beam: on.seg,
                            line: on.line(),
                            h_mm: *h,
                            most_mm: most[j],
                        },
                    }));
                }
                let less = most[j] - under(i, j);
                mates[i].iter().for_each(|k| most[*k] = less);
                changed = true;
            }
            if !changed {
                break;
            }
        }
        let first: Vec<(i64, i64)> = self
            .beams
            .iter()
            .enumerate()
            .map(|(i, b)| {
                if let Some((_, [w, h])) = &said[i] {
                    return (*w, *h);
                }
                let same = self.beams.iter().filter(|o| o.line() == b.line());
                let span = same.map(|o| o.seg.span()).max().unwrap_or(0);
                let grown = want.grown.sizes.get(&Part::Beam(b.line()));
                let grown = grown.and_then(|s| s.sides()).unwrap_or([0, 0]);
                let h = up(span.div_euclid(r.span_share), r.step_mm).max(r.h_min_mm);
                // Between a floor and the lower slab of a terrace: so much under that slab that its
                // lower bars pass over those of the beam, and its upper ones have room to go down.
                let under = (thick + STEP_UNDER_MM).max(STEP_LEG_MM);
                let step = if b.step > 0 { b.step + under } else { 0 };
                let next = |o: &&BeamLine| {
                    let line = (o.deck, o.seg.along_x, o.seg.pos);
                    let meets = o.seg.hi == b.seg.lo || o.seg.lo == b.seg.hi;
                    line == (b.deck, b.seg.along_x, b.seg.pos)
                        && !b.raised
                        && o.low > b.low
                        && meets
                };
                let lower = self.beams.iter().filter(next).map(|o| o.low - b.low);
                let ahead = lower.max().map_or(0, |mm| mm + STEP_BARS_MM);
                let h = h.max(up(step.max(ahead), r.step_mm));
                let h = h.max(grown[1]).min(most[i]);
                let on = |l: usize| m.walls_on(l, &b.seg).map(|w| w.thickness_mm).max();
                let wall = [b.deck, b.deck - 1]
                    .into_iter()
                    .filter(|&l| l < m.levels.len())
                    .filter_map(on)
                    .max()
                    .unwrap_or(0);
                // No wider for its depth, or under a thick wall, than two legs of a stirrup hold:
                // such a wall stands a little over its sides.
                let widest = down_to(struct_rules().sizes.beam_max_mm[0], r.step_mm);
                let b_mm = up((h as f64 / r.depth_to_width).ceil() as i64, r.step_mm)
                    .max(up(wall, r.step_mm))
                    .min(widest)
                    .max(r.b_min_mm)
                    .max(grown[0]);
                (b_mm, h)
            })
            .collect();
        let mut sizes: Vec<(i64, i64)> = (0..first.len())
            .map(|i| {
                let all = mates[i].iter().map(|k| first[*k]);
                all.fold((0, 0), |(b, h), q| (b.max(q.0), h.max(q.1)))
            })
            .collect();
        // A beam lies on one at least as deep.
        loop {
            let mut changed = false;
            for &(i, j) in &lies {
                let deep = sizes[i].1 + self.beams[i].low - self.beams[j].low;
                if sizes[j].1 < deep {
                    mates[j].iter().for_each(|k| sizes[*k].1 = deep);
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        for (b, (w, h)) in self.beams.iter_mut().zip(sizes) {
            (b.b_mm, b.h_mm) = (w, h);
        }
        Ok(())
    }

    /// The fields between the beams of the floors and flat roofs, and one thickness for
    /// each deck.
    fn lay_slabs(&mut self, m: &Map, want: &Wanted) {
        let flat = m.p.arch.roofs.iter().all(|r| r.kind == RoofKind::Flat);
        let mut fields = Vec::new();
        for deck in &self.decks {
            let pieces = Pieces::new(m, &self.lines_of(deck.k));
            let mut thickness = struct_rules().slab.min_mm;
            let first = fields.len();
            // The floor at its height, and the slabs of terraces that lie lower, each by itself: a
            // slab does not go on over a step.
            let low = |c: usize| m.low(deck.k, &[c]);
            let mut drops: Vec<i64> = (0..deck.floor.len()).map(low).collect();
            drops.push(0);
            drops.sort_unstable();
            drops.dedup();
            let mut all: Vec<(Mask, bool, i64)> = Vec::new();
            for d in drops {
                let on = (0..deck.floor.len()).map(|c| deck.floor[c] && low(c) == d);
                all.push((on.collect(), false, d));
            }
            all.push((deck.roof.clone(), true, 0));
            for (on, roof, drop) in &all {
                let (roof, drop) = (*roof, *drop);
                if roof && !flat {
                    continue;
                }
                let solid = (0..deck.floor.len()).map(|c| deck.bears(c) && low(c) == drop);
                let solid: Mask = solid.collect();
                let parts = pieces.pieces(on);
                let edges = match roof {
                    true => eaves(m, deck, &parts),
                    false => vec![Vec::new(); parts.len()],
                };
                for (cells, edge) in parts.into_iter().zip(edges) {
                    // The stairs that come up here with a cell of the field under them.
                    let wells: Vec<usize> = (0..m.p.arch.stairs.len())
                        .filter(|&i| !roof && cells.iter().any(|&c| m.up_through(deck.k, i, c)))
                        .collect();
                    let open = |c: &usize| wells.iter().any(|&i| m.up_through(deck.k, i, *c));
                    if cells.iter().all(open) {
                        // Beams all round the opening: nothing to bear.
                        continue;
                    }
                    let (t, two_way) = thickness_of(&pieces, on, &solid, &cells);
                    thickness = thickness.max(t);
                    let mut mask = m.ras.empty();
                    for &c in cells.iter().chain(&edge) {
                        mask[c] = true;
                    }
                    // A ring round an opening has no one contour: its rows then.
                    let contours: Vec<Vec<Pt>> = match m.ras.outline(&mask) {
                        Some(p) => vec![p.points().to_vec()],
                        None => rows(m, &mask),
                    };
                    for contour in contours {
                        fields.push(Field {
                            deck: deck.k,
                            roof,
                            contour,
                            two_way,
                            thickness_mm: 0,
                            drop,
                            wells: Vec::clone(&wells),
                        });
                    }
                }
            }
            let (thickness, _) = want.thick(Part::Deck(deck.k), thickness);
            for f in &mut fields[first..] {
                f.thickness_mm = thickness;
            }
        }
        self.fields = fields;
    }
}

/// The slab of a flat roof goes out over the outside walls to the edge of the roof: for
/// each field `parts` of the deck the cells of the overhang that are its own, corners
/// included. A cell belongs to the field nearest to it, so that in an inner corner of the
/// house the slabs meet and none lies over another (PR 4.3).
fn eaves(m: &Map, deck: &Deck, parts: &[Vec<usize>]) -> Vec<Vec<usize>> {
    let edge: Vec<sikkatu_geom::Poly> =
        m.p.arch
            .roofs
            .iter()
            .flat_map(|r| &r.planes)
            .map(|p| {
                sikkatu_geom::Poly::new(p.points.iter().map(|v| Pt::new(v.0 .0, v.1 .0)).collect())
            })
            .collect();
    let mut own = vec![Vec::new(); parts.len()];
    for c in 0..m.rooms[0].len() {
        let q = m.ras.cell(c);
        let mid = Pt::new((q.x0 + q.x1).div_euclid(2), (q.y0 + q.y1).div_euclid(2));
        if deck.bears(c) || deck.air[c] || !edge.iter().any(|e| e.contains(mid)) {
            continue;
        }
        // How far a cell of a field is, and whether it lies beside or round the corner.
        let far = |k: usize| {
            let r = m.ras.cell(k);
            let x = (r.x0 - q.x1).max(q.x0 - r.x1);
            let y = (r.y0 - q.y1).max(q.y0 - r.y1);
            (x.max(0).pow(2) + y.max(0).pow(2), x >= 0 && y >= 0)
        };
        let near = |cells: &Vec<usize>| cells.iter().map(|&k| far(k)).min();
        let best = (0..parts.len()).min_by_key(|&i| (near(&parts[i]), i));
        if let Some(i) = best {
            own[i].push(c);
        }
    }
    own
}

/// The rectangles of the rows of a mask, equal ones over each other joined.
fn rows(m: &Map, mask: &Mask) -> Vec<Vec<Pt>> {
    let (nx, ny) = m.ras.dims();
    let mut out: Vec<Rect> = Vec::new();
    for j in 0..ny {
        let mut i = 0;
        while i < nx {
            if !mask[j * nx + i] {
                i += 1;
                continue;
            }
            let first = i;
            while i < nx && mask[j * nx + i] {
                i += 1;
            }
            let (a, b) = (m.ras.cell(j * nx + first), m.ras.cell(j * nx + i - 1));
            let row = Rect::new(a.x0, a.y0, b.x1, b.y1);
            match out
                .iter_mut()
                .find(|q| q.x0 == row.x0 && q.x1 == row.x1 && q.y1 == row.y0)
            {
                Some(q) => q.y1 = row.y1,
                None => out.push(row),
            }
        }
    }
    out.iter().map(|q| q.poly().points().to_vec()).collect()
}

/// The thickness a field asks for and whether it works both ways, by the largest span of
/// any part of it.
fn thickness_of(p: &Pieces, on: &Mask, solid: &Mask, cells: &[usize]) -> (i64, bool) {
    let r = &struct_rules().slab;
    let half = struct_rules().beam.b_min_mm;
    let mut best = (r.min_mm as f64, false);
    let mut widest = 0;
    for &c in cells {
        let ends = [true, false].map(|along_x| p.reach(on, c, along_x));
        // The slab goes on over the beam at an end when the next field is there.
        let goes_on = |along_x: bool, k: usize| {
            let side = usize::from(!along_x) * 2 + k;
            let mut at = c;
            while let Some(n) = p.next(at, side).filter(|&n| on[n]) {
                at = n;
            }
            let (nx, _) = p.m.ras.dims();
            let next = match side {
                0 => at.checked_sub(1),
                1 => Some(at + 1),
                2 => at.checked_sub(nx),
                _ => Some(at + nx),
            };
            next.is_some_and(|n| solid.get(n).copied().unwrap_or(false))
        };
        let clear = |e: [(i64, bool); 2]| e[1].0 - e[0].0 - half;
        let held: Vec<bool> = ends.iter().map(|e| e[0].1 && e[1].1).collect();
        let (t, two) = match (held[0], held[1]) {
            (true, true) => {
                let (a, b) = (clear(ends[0]), clear(ends[1]));
                let (short, long) = (a.min(b).max(1) as f64, a.max(b).max(1) as f64);
                if long < 2.0 * short {
                    let w = &r.two_way;
                    let t = long * (0.8 + w.fy_mpa / 1400.0) / (w.base + w.beta * long / short);
                    (t, true)
                } else {
                    let along_x = a <= b;
                    let on = usize::from(goes_on(along_x, 0)) + usize::from(goes_on(along_x, 1));
                    (short / r.one_way[on] as f64, false)
                }
            }
            (true, false) | (false, true) => {
                let along_x = held[0];
                let e = ends[usize::from(!along_x)];
                let on = usize::from(goes_on(along_x, 0)) + usize::from(goes_on(along_x, 1));
                (clear(e).max(1) as f64 / r.one_way[on] as f64, false)
            }
            (false, false) => {
                let out = ends.iter().map(|e| e[1].0 - e[0].0).min().unwrap_or(0);
                (out as f64 / r.cantilever as f64, false)
            }
        };
        // The part that decides is the one with the largest spans.
        let size = ends.iter().map(|e| e[1].0 - e[0].0).min().unwrap_or(0);
        if size > widest {
            widest = size;
            best.1 = two;
        }
        best.0 = best.0.max(t);
    }
    (up(best.0.ceil() as i64, r.step_mm).max(r.min_mm), best.1)
}
