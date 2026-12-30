// SPDX-License-Identifier: AGPL-3.0-or-later
//! The yard where the bars of a house are laid (PR 5.3), one after another as on the site: what a
//! bar is before its length is settled, stirrups, and the search for a free place.

use sikkatu_model::rebar::Role;
use sikkatu_norms::details::Details;

use crate::practice::{practice, TieBar};
use crate::rod::{cross, length, longer, plus, rounded, times, P3};
use crate::space::{Body, Space};

/// Bars alike that stand in a row in one part of the house. Their length is settled later, when
/// all of them are known: it has some room, and what is cut of one bar of the shop is chosen
/// together.
#[derive(Clone, Debug, PartialEq)]
pub struct Lay {
    pub part: String,
    pub role: Role,
    pub d: i64,
    /// Of the steel of the stirrups.
    pub ties: bool,
    /// The middle of the first one with sharp corners, as short as it may be, and the radius of
    /// its corners.
    pub line: Vec<P3>,
    pub r: f64,
    /// How much longer it may be, and what share of that goes to its start; the rest to its end.
    pub room: f64,
    pub start: f64,
    /// Which way the others follow, and how far each is from the first.
    pub along: P3,
    pub places: Vec<f64>,
}

impl Lay {
    /// How long it may be: the least and the most.
    pub fn lengths(&self) -> [f64; 2] {
        let least = length(&self.line, self.r);
        [least, least + self.room]
    }

    /// Its middle when it is `length` long, `start` of what that is more at its start.
    pub fn cut_to(&self, length: f64, start: f64) -> Vec<P3> {
        let more = length - self.lengths()[0];
        longer(&self.line, more, start / more.max(1e-9))
    }
}

/// Two bars may touch, and a hand moves them apart by this, mm.
pub const TOUCH: f64 = 0.5;
/// One that goes through another by more than this is in its way, mm.
const IN_THE_WAY: f64 = 1.5;

/// The orders in which places aside of the first one are tried: the side that comes first and the
/// steps, mm. A house in which something stays in the way of a bar is laid once more in the next
/// of them, and in all but the first the second rows of beams leave a way to the ends of the
/// stirrups.
pub const ORDERS: [(f64, f64); 4] = [(1.0, 5.0), (-1.0, 5.0), (1.0, 4.0), (-1.0, 4.0)];

/// The bars that are laid.
pub struct Yard<'h> {
    pub tie: &'h TieBar,
    pub rules: &'h Details,
    pub space: Space,
    /// What the roof stands on, among the bodies there.
    pub cast: Vec<u32>,
    pub lays: Vec<Lay>,
    /// How many times one bar goes on in place of another.
    pub laps: u64,
    /// Which of the [`ORDERS`] it is laid in.
    pub order: usize,
    /// How many bars have less concrete beside them than there has to be, or are farther from the
    /// next one than they may be: there was no room.
    pub tight: usize,
}

impl<'h> Yard<'h> {
    /// An empty one: nothing is laid yet, and it will be in one of the [`ORDERS`].
    pub fn new(tie: &'h TieBar, rules: &'h Details, order: usize) -> Yard<'h> {
        Yard {
            tie,
            rules,
            space: Space::default(),
            cast: Vec::new(),
            lays: Vec::new(),
            laps: 0,
            order,
            tight: 0,
        }
    }
}

impl Yard<'_> {
    /// How many bars go through each other or lie too near to each other.
    pub fn wrong(&self) -> usize {
        self.tight + self.space.met(IN_THE_WAY)
    }

    /// How far aside a place is looked for, no farther than `most`: the nearest places first.
    fn steps(&self, most: f64) -> impl Iterator<Item = f64> {
        let (first, step) = ORDERS[self.order % ORDERS.len()];
        let steps = (0..).map(move |i| step * f64::from(i));
        let steps = steps.take_while(move |v| *v <= most);
        steps.flat_map(move |v| [first * v, -first * v])
    }

    /// A bar as a body: one with ribs is thicker than its number.
    pub fn body(&self, d: i64, ties: bool, line: &[P3], r: f64) -> Body {
        let ribs = if ties { 1.0 } else { practice().spacer_mm.ribs };
        Body {
            line: rounded(line, r),
            half: ribs * d as f64 / 2.0,
        }
    }

    /// Whether there is room for a body beside all but some of those that are laid.
    pub fn free(&self, b: &Body, but: &[u32]) -> bool {
        self.space.clear(b, but) >= -TOUCH
    }

    /// The nearest free place for a body along `way`: its own, or up to `most` to either side in
    /// steps of some millimetres.
    pub fn finds(&self, b: &Body, way: P3, most: f64) -> Option<f64> {
        self.finds_all(std::slice::from_ref(b), way, [-most, most])
    }

    /// The same for bodies that keep together, from so far back to so far on.
    pub fn finds_all(&self, all: &[Body], way: P3, ends: [f64; 2]) -> Option<f64> {
        self.finds_where(all, way, ends, &|_| true)
    }

    /// Whether bodies moved by so much have enough concrete between them and the bars that go
    /// side by side with them near the top of a part, or elsewhere (10.3.5).
    pub fn roomy(&self, all: &[Body], by: P3, top: bool, but: &[u32]) -> bool {
        let g = &self.rules.gap;
        let gap = [if top { g.top } else { g.bottom }, g.bottom];
        all.iter()
            .all(|b| self.space.roomy(&moved(b, by), but, gap))
    }

    /// The same, only where `may` says they may come.
    pub fn finds_where(
        &self,
        all: &[Body],
        way: P3,
        [back, on]: [f64; 2],
        may: &dyn Fn(f64) -> bool,
    ) -> Option<f64> {
        let tried = self.steps(on.max(-back));
        let mut tried = tried.filter(|v| back <= *v && *v <= on && may(*v));
        tried.find(|by| {
            let free = |b: &Body| self.free(&moved(b, times(way, *by)), &[]);
            all.iter().all(free)
        })
    }

    /// The same, its own place where there is none.
    pub fn aside(&self, b: &Body, way: P3, most: f64) -> f64 {
        self.finds(b, way, most).unwrap_or(0.0)
    }

    /// [`TieBar::sits`] and [`TieBar::corner`] of the stirrups of the house.
    pub fn sits(&self, d: i64) -> f64 {
        self.tie.sits(self.rules, d)
    }

    pub fn corner(&self, d: i64) -> f64 {
        self.tie.corner(self.rules, d)
    }

    /// The end of a stirrup past its bend, the least and the most of it.
    pub fn hook(&self) -> [f64; 2] {
        let own = &practice().bars;
        let d = self.tie.d;
        let least = (own.hook_least_bars * d).max(own.hook_least_mm);
        [least, (own.hook_bars * d).max(least)]
    }

    /// A stirrup round `middle`, `half` of it to each side along `p` and along `q`, its corners
    /// with the radius `r`; its two ends go round the bar in the corner to `p` and `q` past each
    /// other, `end` past their bends: in between the other bars, or `back` along the sides they
    /// came by.
    pub fn ring(
        &self,
        middle: P3,
        half: [f64; 2],
        [p, q]: [P3; 2],
        r: f64,
        (end, back): (f64, bool),
    ) -> Vec<P3> {
        let n = cross(p, q);
        let [a, b] = half;
        let d = self.tie.d;
        let at = |x: f64, y: f64, z: f64| {
            let flat = plus(times(p, x), times(q, y));
            plus(middle, plus(flat, times(n, z * d)))
        };
        if back {
            // Half a turn: two right corners as near to each other as the bend is wide.
            let [far, deep] = [r + end, 2.0 * r];
            return vec![
                at(a - far, b - deep, -0.5),
                at(a, b - deep, -0.5),
                at(a, b, -0.5),
                at(-a, b, -0.25),
                at(-a, -b, 0.0),
                at(a, -b, 0.25),
                at(a, b, 0.5),
                at(a - deep, b, 0.5),
                at(a - deep, b - far, 0.5),
            ];
        }
        // A bend of 135 degrees round the bar in the corner: its sharp corner lies beyond.
        let k = core::f64::consts::FRAC_1_SQRT_2;
        let (near, far, out) = ((1.0 - k) * r, (1.0 + k) * r, 2.0 * k * r);
        vec![
            at(a - near - k * end, b - far - k * end, -0.5),
            at(a + out, b, -0.5),
            at(-a, b, -0.25),
            at(-a, -b, 0.0),
            at(a, -b, 0.25),
            at(a, b + out, 0.5),
            at(a - far - k * end, b - near - k * end, 0.5),
        ]
    }

    /// Lays stirrups at the places `at`, one after another, turned in turn, so that their ends do
    /// not all come in one corner. Where something is in the way of one it is turned otherwise,
    /// and then moved aside, no farther than `most`; where too wide a gap is left there is one
    /// more in the middle of it.
    pub fn stirrups(
        &mut self,
        s: &Stirrups,
        at: &[f64],
        line: impl Fn(&Self, f64, [P3; 2], (f64, bool)) -> Vec<P3>,
    ) {
        let mut rows: Vec<Option<(f64, Lay)>> = vec![None; 2 * s.ways.len()];
        let mut before: Option<(f64, f64)> = None;
        for (n, u) in at.iter().enumerate() {
            let place = self.stirrup(s, (n, *u, true), &mut rows, &line);
            if let Some((was, planned)) = before {
                let gap = place - was;
                if gap > u - planned + practice().bars.aside_mm && gap > s.gap {
                    self.stirrup(s, (n + 1, (was + place) / 2.0, true), &mut rows, &line);
                }
            }
            before = Some((place, *u));
        }
        self.lays.extend(rows.into_iter().flatten().map(|r| r.1));
    }

    /// Lays one more at `u` or near it, if it goes through nothing there.
    pub fn one_more(
        &mut self,
        s: &Stirrups,
        u: f64,
        line: impl Fn(&Self, f64, [P3; 2], (f64, bool)) -> Vec<P3>,
    ) {
        let mut rows: Vec<Option<(f64, Lay)>> = vec![None; 2 * s.ways.len()];
        self.stirrup(s, (0, u, false), &mut rows, line);
        self.lays.extend(rows.into_iter().flatten().map(|r| r.1));
    }

    /// Lays the stirrup `n` at `u` or near it: where it is. Where no place is free only one that
    /// the design counts on, a `must`, is laid; the ends of another are as short as they may be.
    fn stirrup(
        &mut self,
        s: &Stirrups,
        (n, u, must): (usize, f64, bool),
        rows: &mut [Option<(f64, Lay)>],
        line: impl Fn(&Self, f64, [P3; 2], (f64, bool)) -> Vec<P3>,
    ) -> f64 {
        let d = self.tie.d as i64;
        let [least, longest] = self.hook();
        let longest = if must { longest } else { least };
        // First as its turn comes, then the other ways; the first of the ways are the best, and
        // those with the ends turned back come last.
        let (all, count) = (s.ways.len(), s.turns.min(s.ways.len()));
        let first = (0..count).map(|k| (n + k) % count);
        let every = if s.back { 2 * all } else { all };
        let order: Vec<usize> = first.chain(count..every).collect();
        let drawn = |yard: &Self, u: f64, way: usize, end: f64| {
            line(yard, u, s.ways[way % all], (end, way >= all))
        };
        let bodies: Vec<Body> = order
            .iter()
            .map(|k| self.body(d, true, &drawn(self, u, *k, longest), s.r))
            .collect();
        // The first free place, or the one where the least is in the way; one where there is
        // concrete between it and what goes side by side with it is better than one where it only
        // does not go through anything.
        let look = |yard: &Self, k: usize, by: f64| {
            let way = times(s.along, by);
            let clear = yard.space.clear(&moved(&bodies[k], way), &[]);
            let roomy = clear >= -IN_THE_WAY && yard.roomy(&bodies[k..=k], way, false, &[]);
            // Those that are free are as good as each other: the first of them is taken.
            (roomy, clear.min(-TOUCH))
        };
        let better =
            |a: (bool, f64), b: (bool, f64)| (a.0 && !b.0) || (a.0 == b.0 && a.1 > b.1 + 1e-9);
        let tried = self.steps(s.far);
        let mut best = (0, 0.0, (false, f64::NEG_INFINITY));
        for (k, by) in tried.flat_map(|by| (0..order.len()).map(move |k| (k, by))) {
            let found = look(self, k, by);
            if better(found, best.2) {
                best = (k, by, found);
            }
            if found == (true, -TOUCH) {
                break;
            }
        }
        // Where there is none a hand sets it more finely.
        if best.2 .1 < -TOUCH {
            let (k, near, _) = best;
            for by in (-4..=4).map(|i| near + f64::from(i)) {
                let found = look(self, k, by);
                if better(found, best.2) {
                    best = (k, by, found);
                }
            }
        }
        // One that goes through another is counted there.
        let (k, by, (roomy, clear)) = best;
        if clear < -TOUCH && !must {
            return u;
        }
        self.tight += usize::from(!roomy && clear >= -IN_THE_WAY);
        self.space.put(moved(&bodies[k], times(s.along, by)));
        let place = u + by;
        let way = order[k];
        match &mut rows[way] {
            Some((first, row)) => row.places.push(place - *first),
            row => {
                let lay = Lay {
                    part: s.part.to_string(),
                    role: s.role,
                    d,
                    ties: true,
                    line: drawn(self, place, way, least),
                    r: s.r,
                    room: 2.0 * (longest - least),
                    start: 0.5,
                    along: s.along,
                    places: vec![0.0],
                };
                *row = Some((place, lay));
            }
        }
        place
    }
}

/// Straight or bent bars alike of one length, one beside another.
pub struct Row<'s> {
    pub part: &'s str,
    pub role: Role,
    pub d: i64,
    /// The radius of their corners.
    pub r: f64,
    /// Which way they follow, and how far aside one may come.
    pub along: P3,
    pub most: f64,
    /// How far each has to stay from the one before it, between their middles; nought where what
    /// is beside it says that.
    pub least: f64,
    /// How far of that the first and the last of them may go out of the row, before the first
    /// place and past the last: there is concrete there.
    pub out: [f64; 2],
    /// How much longer each of their ends may be.
    pub room: [f64; 2],
}

impl Row<'_> {
    /// Lays them at the places `at`, each a little aside where something is in its way; `line`
    /// is the middle of the one at nought, as short as it may be.
    pub fn lay(&self, yard: &mut Yard, line: &[P3], at: &[f64]) {
        let (longest, room, start) = self.longest(line);
        let mut all = self.puts(yard, &longest, at);
        // Where the outer ones have come in too near to their neighbours, all of them are spread
        // between the places these have found.
        let (low, high) = outer(all.iter().map(|q| q.0));
        if self.crowded(yard, all.iter().map(|q| q.0)) && all.len() > 1 {
            for (_, body) in &all {
                yard.space.take(*body);
            }
            let step = (high - low) / (all.len() - 1) as f64;
            let even: Vec<f64> = (0..all.len()).map(|i| low + step * i as f64).collect();
            all = self.puts(yard, &longest, &even);
        }
        let found: Vec<f64> = all.iter().map(|q| q.0).collect();
        self.told(yard, line, &found, (room, start));
    }

    /// Lays them among bars that go the same way, at the places `at` or near them, each with as
    /// much concrete on both its sides as there has to be.
    pub fn among(&self, yard: &mut Yard, line: &[P3], at: &[f64]) {
        let (longest, room, start) = self.longest(line);
        let mut found = Vec::new();
        if self.all_among(yard, &longest, at, &mut found, &mut 0) {
            return self.told(yard, line, &found, (room, start));
        }
        for v in at {
            let drawn = longest.iter().map(|q| plus(*q, times(self.along, *v)));
            let body = yard.body(self.d, false, &drawn.collect::<Vec<P3>>(), self.r);
            let one = std::slice::from_ref(&body);
            let ends = [-self.most, self.most];
            let roomy = |by: f64| yard.roomy(one, times(self.along, by), false, &[]);
            let good = yard.finds_where(one, self.along, ends, &roomy);
            let by = good.or_else(|| yard.finds_all(one, self.along, ends));
            let by = by.unwrap_or(0.0);
            yard.tight += usize::from(good.is_none());
            yard.space.put(moved(&body, times(self.along, by)));
            found.push(v + by);
        }
        self.told(yard, line, &found, (room, start));
    }

    /// Puts all of them where each has that much concrete beside it: where the nearest place of one
    /// leaves the next none, the first goes farther aside. Those before are at `found`.
    fn all_among(
        &self,
        yard: &mut Yard,
        line: &[P3],
        at: &[f64],
        found: &mut Vec<f64>,
        tried: &mut usize,
    ) -> bool {
        /// So many places are looked at, and no more.
        const MOST: usize = 400;
        let Some((v, rest)) = at.split_first() else {
            return true;
        };
        let drawn = line.iter().map(|q| plus(*q, times(self.along, *v)));
        let body = yard.body(self.d, false, &drawn.collect::<Vec<P3>>(), self.r);
        let one = std::slice::from_ref(&body);
        let good = |by: &f64| {
            let way = times(self.along, *by);
            yard.free(&moved(&body, way), &[]) && yard.roomy(one, way, false, &[])
        };
        let places: Vec<f64> = yard.steps(self.most).filter(good).collect();
        for by in places {
            *tried += 1;
            if *tried > MOST {
                return false;
            }
            let put = yard.space.put(moved(&body, times(self.along, by)));
            found.push(v + by);
            if self.all_among(yard, line, rest, found, tried) {
                return true;
            }
            found.pop();
            yard.space.take(put);
        }
        false
    }

    /// Tells the bars that have found their places.
    fn told(&self, yard: &mut Yard, line: &[P3], found: &[f64], (room, start): (f64, f64)) {
        let Some(first) = found.first().copied() else {
            return;
        };
        let line = line.iter().map(|q| plus(*q, times(self.along, first)));
        yard.lays.push(Lay {
            part: self.part.to_string(),
            role: self.role,
            d: self.d,
            ties: false,
            line: line.collect(),
            r: self.r,
            room,
            start,
            along: self.along,
            places: found.iter().map(|v| v - first).collect(),
        });
    }

    /// The bar at `v` of those at `at`, `line` being the middle of the one at nought, and how far
    /// aside it is free: past the first place and the last no farther than there is concrete.
    fn finds(&self, yard: &Yard, line: &[P3], v: f64, at: &[f64]) -> (Body, Option<f64>) {
        let drawn = line.iter().map(|q| plus(*q, times(self.along, v)));
        let body = yard.body(self.d, false, &drawn.collect::<Vec<P3>>(), self.r);
        let (first, last) = outer(at.iter().copied());
        let (first, last) = (first - self.out[0], last + self.out[1]);
        let ends = [(first - v).max(-self.most), (last - v).min(self.most)];
        let by = yard.finds_all(std::slice::from_ref(&body), self.along, ends);
        (body, by)
    }

    /// Free places for all of them that keep as far apart as they have to, `at` going up: where the
    /// nearest place of one leaves the next none, the first goes farther aside.
    fn spread(&self, yard: &Yard, line: &[P3], at: &[f64]) -> Option<Vec<f64>> {
        /// So many places are looked at, and no more.
        const MOST: usize = 2000;
        let (first, last) = outer(at.iter().copied());
        let (first, last) = (first - self.out[0] - 1e-6, last + self.out[1] + 1e-6);
        let free = |v: &f64| -> Vec<f64> {
            let drawn = line.iter().map(|q| plus(*q, times(self.along, *v)));
            let body = yard.body(self.d, false, &drawn.collect::<Vec<P3>>(), self.r);
            let by = yard.steps(self.most);
            let by = by.filter(|by| (first..=last).contains(&(v + by)));
            let free = by.filter(|by| yard.free(&moved(&body, times(self.along, *by)), &[]));
            free.map(|by| v + by).collect()
        };
        let all: Vec<Vec<f64>> = at.iter().map(free).collect();
        if all.is_empty() {
            return Some(Vec::new());
        }
        // Which of its places each of them has now.
        let mut now: Vec<usize> = vec![0];
        for _ in 0..MOST {
            let i = now.len() - 1;
            let before = (i > 0).then(|| all[i - 1][now[i - 1]]);
            let good = |v: &f64| before.is_none_or(|b| v - b >= self.least - 1e-6);
            match all[i][now[i]..].iter().position(good) {
                Some(n) => {
                    now[i] += n;
                    if now.len() == at.len() {
                        return Some(now.iter().zip(&all).map(|(n, a)| a[*n]).collect());
                    }
                    now.push(0);
                }
                None => {
                    now.pop();
                    *now.last_mut()? += 1;
                }
            }
        }
        None
    }

    /// Puts a bar at or near each place: where they are, with their bodies.
    fn puts(&self, yard: &mut Yard, line: &[P3], at: &[f64]) -> Vec<(f64, u32)> {
        let apart = (self.least > 0.0).then(|| self.spread(yard, line, at));
        let apart = apart.flatten();
        let at = apart.as_deref().unwrap_or(at);
        let mut out = Vec::new();
        for v in at {
            let (body, by) = self.finds(yard, line, *v, at);
            let by = by.unwrap_or(0.0);
            let body = yard.space.put(moved(&body, times(self.along, by)));
            out.push((v + by, body));
        }
        out
    }

    /// The line with both its ends as long as they may be, how much longer that is in all, and
    /// which part of that is at its start.
    fn longest(&self, line: &[P3]) -> (Vec<P3>, f64, f64) {
        let room: f64 = self.room.iter().sum();
        let start = if room > 0.0 { self.room[0] / room } else { 0.5 };
        (longer(line, room, start), room, start)
    }

    /// Whether all of them have places at or near `at`.
    pub fn fits(&self, yard: &Yard, line: &[P3], at: &[f64]) -> bool {
        self.misses(yard, line, at) == 0
    }

    /// How many of them have none.
    pub fn misses(&self, yard: &Yard, line: &[P3], at: &[f64]) -> usize {
        let longest = self.longest(line).0;
        if self.least > 0.0 && self.spread(yard, &longest, at).is_some() {
            return 0;
        }
        let none = |v: &&f64| self.finds(yard, &longest, **v, at).1.is_none();
        let none = at.iter().filter(none).count();
        // They have places, and some are too near to each other.
        none.max(usize::from(self.least > 0.0 && !at.is_empty()))
    }

    /// Whether two of the places are nearer to each other than bars beside each other may be.
    fn crowded(&self, yard: &Yard, at: impl Iterator<Item = f64>) -> bool {
        let mut at: Vec<f64> = at.collect();
        at.sort_by(f64::total_cmp);
        let d = self.d as f64;
        let least = yard.rules.gap.bottom.max(d) + d;
        at.windows(2).any(|w| w[1] - w[0] < least - 1e-6)
    }
}

/// The least and the most of some places.
fn outer(at: impl Iterator<Item = f64>) -> (f64, f64) {
    at.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| {
        (a.min(v), b.max(v))
    })
}

/// Stirrups that follow one another in a part.
pub struct Stirrups<'s> {
    pub part: &'s str,
    pub role: Role,
    /// Which way they follow.
    pub along: P3,
    /// How far aside one may come, and how far apart two may be in the end.
    pub far: f64,
    pub gap: f64,
    /// The radius of their corners.
    pub r: f64,
    /// The ways their planes may be turned: their ends are in the corner to both. The first
    /// `turns` of them come in turn, the others where these have no room.
    pub ways: Vec<[P3; 2]>,
    pub turns: usize,
    /// Whether their ends may turn back along their sides where nothing else is free.
    pub back: bool,
}

pub fn moved(b: &Body, by: P3) -> Body {
    Body {
        line: b.line.iter().map(|p| plus(*p, by)).collect(),
        half: b.half,
    }
}

/// The places of stirrups between two faces, from `a` to `b`: the first ones `first` from them,
/// no farther than `near` apart within `zone` of a face and no farther than `between` elsewhere.
/// They are measured from both faces, so that what is left over comes in the middle.
pub fn stations(a: f64, b: f64, first: f64, [near, zone, between]: [f64; 3]) -> Vec<f64> {
    let (mut low, mut high) = (a + first, b - first);
    if high - low < 1.0 {
        return vec![(a + b) / 2.0];
    }
    let mut lower = vec![low];
    let mut upper = vec![high];
    while near < between && low < a + zone && high - low > near {
        low += near;
        lower.push(low);
        if high - low > near {
            high -= near;
            upper.push(high);
        }
    }
    let gaps = ((high - low) / between - 1e-9).ceil().max(1.0) as u32;
    let each = (gaps - 1) / 2;
    for i in 1..=each {
        lower.push(low + between * f64::from(i));
        upper.push(high - between * f64::from(i));
    }
    if (gaps - 1) % 2 == 1 {
        lower.push((low + high) / 2.0);
    }
    lower.extend(upper.into_iter().rev());
    lower
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rod::{minus, size};
    use sikkatu_norms::package;

    /// Between faces 3000 apart stirrups at 200: 50 from each face and 14 gaps of 200 and one of
    /// 100 in the middle; closer ones near the faces when they are asked for.
    #[test]
    fn stirrups_from_both_faces() {
        let all = stations(0.0, 3000.0, 50.0, [200.0, 0.0, 200.0]);
        let gaps = |v: &[f64]| -> Vec<f64> { v.windows(2).map(|w| w[1] - w[0]).collect() };
        assert_eq!((all[0], all[all.len() - 1]), (50.0, 2950.0));
        assert_eq!(all.len(), 16);
        assert!(gaps(&all).iter().all(|g| *g > 99.0 && *g <= 200.0));
        assert_eq!(gaps(&all).iter().filter(|g| **g == 200.0).count(), 14);
        let all = stations(0.0, 4000.0, 50.0, [100.0, 500.0, 200.0]);
        let gaps = gaps(&all);
        assert!(gaps[..5].iter().all(|g| *g == 100.0) && gaps[5] == 200.0);
        assert!(gaps.iter().all(|g| *g > 0.0 && *g <= 200.0), "{gaps:?}");
        assert_eq!(gaps[gaps.len() - 1], 100.0);
        assert_eq!(stations(0.0, 90.0, 50.0, [200.0, 0.0, 200.0]), [45.0]);
    }

    /// Bars 70 apart, and a post where the last one is to lie: it comes 40 in and would be 30 from
    /// its neighbour, so all of them are spread between the first and the place it has found. A
    /// bar that crosses the way of all of them leaves them no places.
    #[test]
    fn a_row_between_the_places_of_its_outer_bars() {
        let tie = TieBar {
            grade: "A240".into(),
            class: "A240".into(),
            d: 8.0,
            ribbed: false,
            rsw: 170.0,
        };
        let mut y = Yard::new(&tie, package("sp-ru").unwrap().details(), 0);
        let post = y.body(
            32,
            false,
            &[[268.0, 500.0, -500.0], [268.0, 500.0, 500.0]],
            0.0,
        );
        y.space.put(post);
        let row = Row {
            part: "str-1",
            role: Role::Flight,
            d: 16,
            r: 0.0,
            along: [1.0, 0.0, 0.0],
            most: 50.0,
            least: 0.0,
            out: [0.0; 2],
            room: [0.0; 2],
        };
        let line = [[0.0, 0.0, 0.0], [0.0, 1000.0, 0.0]];
        let at = [0.0, 70.0, 140.0, 210.0, 280.0];
        assert!(row.fits(&y, &line, &at));
        row.lay(&mut y, &line, &at);
        let places = &y.lays[0].places;
        let gaps: Vec<f64> = places.windows(2).map(|w| w[1] - w[0]).collect();
        // The post is 34.6 thick and the bar 17.3.
        assert!(places[4] <= 268.0 - 25.9 + 0.1, "{places:?}");
        assert!(
            gaps.iter()
                .all(|g| *g >= 41.0 && (*g - gaps[0]).abs() < 0.1),
            "{gaps:?}"
        );
        let beam = y.body(16, false, &[[-500.0, 200.0, 5.0], [900.0, 200.0, 5.0]], 0.0);
        y.space.put(beam);
        assert!(!row.fits(&y, &line, &[500.0]));
        // A little deeper they pass under it.
        let deeper = line.map(|q| [q[0], q[1], q[2] - 13.0]);
        assert!(row.fits(&y, &deeper, &[500.0]));
        // One bar alone right in the way of the post: it stays in it where the concrete ends
        // beside it, and passes it where there is more.
        let shorter = [line[0], [0.0, 600.0, 0.0]].map(|q| [q[0], q[1] + 300.0, q[2]]);
        assert!(!row.fits(&y, &shorter, &[268.0]));
        let row = Row {
            out: [0.0, 30.0],
            ..row
        };
        let (_, by) = row.finds(&y, &shorter, 268.0, &[268.0]);
        assert!(by.is_some_and(|v| v > 25.8 && v <= 30.0), "{by:?}");
    }

    /// Two bars of 12 mm between two of 10 mm that are 150 mm apart, and one that stands in the
    /// way 100 mm from the first of these. Where they are meant to lie the second one has no room:
    /// the first gives way to it. By hand: 25 mm of concrete between bars of 12 and of 10 mm is 36
    /// mm between their middles, between two of 12 mm it is 37 mm, and the one that stands leaves
    /// nothing from 86.5 to 113.5 mm.
    #[test]
    fn a_bar_gives_way_to_the_next_one() {
        let tie = TieBar {
            grade: "A240".into(),
            class: "A240".into(),
            d: 8.0,
            ribbed: false,
            rsw: 170.0,
        };
        let mut y = Yard::new(&tie, package("sp-ru").unwrap().details(), 0);
        for x in [0.0, 150.0] {
            let bar = y.body(10, false, &[[x, 0.0, 0.0], [x, 1000.0, 0.0]], 0.0);
            y.space.put(bar);
        }
        let stands = [[100.0, 500.0, -500.0], [100.0, 500.0, 500.0]];
        let stands = y.body(12, false, &stands, 0.0);
        y.space.put(stands);
        let row = Row {
            part: "str-1",
            role: Role::Edge,
            d: 12,
            r: 0.0,
            along: [1.0, 0.0, 0.0],
            most: 25.0,
            least: 0.0,
            out: [0.0; 2],
            room: [0.0; 2],
        };
        row.among(&mut y, &[[0.0; 3], [0.0, 1000.0, 0.0]], &[62.0, 80.0]);
        let first = y.lays[0].line[0][0];
        let second = first + y.lays[0].places[1];
        assert!(
            first >= 36.0 && second - first >= 37.0 - 0.01,
            "{first} {second}"
        );
        assert!(second <= 86.6, "{second}");
        assert_eq!(y.tight, 0);
    }

    /// The ends of a stirrup go round the bar in its corner: they touch it and come out between
    /// the others, one to each side of it.
    #[test]
    fn a_stirrup_holds_the_bar_in_its_corner() {
        let tie = TieBar {
            grade: "SR24".into(),
            class: "A240".into(),
            d: 9.0,
            ribbed: false,
            rsw: 170.0,
        };
        // Round a mandrel of 2.5 diameters, in whole millimetres.
        let r = (23.0 + 9.0) / 2.0;
        let y = Yard::new(&tie, package("sp-ru").unwrap().details(), 0);
        let axes = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        assert_eq!((y.corner(12), y.corner(25)), (r, 18.0));
        let line = y.ring([0.0; 3], [70.0, 120.0], axes, r, (75.0, false));
        // The four sides, two ends of 75 mm, two bends of 135 degrees and three right ones.
        let sides = 2.0 * (140.0 + 240.0) - 8.0 * r;
        let arcs = core::f64::consts::PI * r * (1.5 + 1.5);
        let hand = sides + arcs + 2.0 * 75.0;
        assert!(
            (length(&line, r) - hand).abs() < 0.5,
            "{}",
            length(&line, r)
        );
        // A bar 16 thick in that corner touches the sides; the rounded stirrup goes round it.
        let bar = [70.0 - 4.5 - 8.0, 120.0 - 4.5 - 8.0, 0.0];
        let round = rounded(&line, r);
        let near = round.iter().map(|p| size(minus([p[0], p[1], 0.0], bar)));
        let near = near.fold(f64::INFINITY, f64::min);
        assert!(near > 10.0 && near < 14.0, "{near}");
        // Its ends go through a bar that stands near that corner; turned back along the sides they
        // pass under it, and the bar in the corner is held as well: it sits in the bend, 1.1 mm off
        // both sides.
        let beside = [20.0, 120.0 - 4.5 - 10.0, 0.0];
        let clear = |line: &[P3], bar: P3, d: f64| {
            let flat = rounded(line, r);
            let flat: Vec<P3> = flat.iter().map(|p| [p[0], p[1], 0.0]).collect();
            let of = flat.windows(2).map(|w| {
                let [a, b] = [w[0], w[1]];
                let far = size(minus(b, a)).max(1.0).ceil() as i32;
                let on = (0..=far).map(|i| {
                    let t = f64::from(i) / f64::from(far);
                    size(minus(plus(a, times(minus(b, a), t)), bar))
                });
                on.fold(f64::INFINITY, f64::min)
            });
            of.fold(f64::INFINITY, f64::min) - 4.5 - d / 2.0
        };
        let back = y.ring([0.0; 3], [70.0, 120.0], axes, r, (75.0, true));
        assert!(clear(&line, beside, 20.0) < -2.0 && clear(&back, beside, 20.0) > -0.1);
        assert!(clear(&back, plus(bar, [-1.1, -1.1, 0.0]), 16.0) > -0.1);
        // The same sides, three right bends and two half turns.
        let half = core::f64::consts::PI * r;
        let hand = sides + 1.5 * half + 2.0 * (half + 75.0);
        assert!(
            (length(&back, r) - hand).abs() < 0.5,
            "{}",
            length(&back, r)
        );
    }
}
