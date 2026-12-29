// SPDX-License-Identifier: AGPL-3.0-or-later
//! A storey cut in two parts, each of them alone (PR 5.7): the wings of an L, or a rectangle
//! parted across.
//!
//! The ways to cut a storey grow with every room, and a search over the whole of it finds
//! few plans of a dozen rooms or none. So the rooms are first shared between two parts
//! ([`LevelCtx::shares`]), the shares that promise most first; each part is cut alone, a
//! strip along its hall or corridor with rooms on both sides before every other way; and the
//! best cuts of both are put together where their halls, corridors and common rooms meet
//! ([`LevelCtx::in_parts`]).
//!
//! What a storey costs beyond its rooms ([`LevelCtx::worth`]) holds for a storey cut whole
//! too: one comes to a bedroom and to a bathroom from a hall, not through the living room;
//! the wet rooms stand round one riser, two at the most ([`crate::wet`]); the living room of
//! an L looks into its yard. A part is weighed so already while it is cut alone, by what the
//! other part may still bring ([`LevelCtx::alone`]): else no good half is left to choose
//! from.

use std::collections::BTreeMap;

use sikkatu_geom::ortho::Rect;
use sikkatu_model::catalog::opening_rules;
use sikkatu_model::program::fair_targets;
use sikkatu_model::RoomKind;

use super::{shared, split, touch, Budget, Leaf, LevelCtx, State};
use crate::build::level_holds;
use crate::wet;
use crate::zoning::Room;

mod wings;

/// What the storeys placed already want of this one.
#[derive(Clone, Debug, Default)]
pub struct Near {
    /// The rooms of the storey below that no waste pipe may cross.
    pub over: Vec<Rect>,
    /// The bathrooms, the toilet and the laundry of the storey above.
    pub under: Vec<Rect>,
    /// The risers of both.
    pub risers: Vec<(i64, i64)>,
}

/// One way to share the rooms of a storey between two parts.
struct Share {
    cost: f64,
    first: Leaf,
    second: Leaf,
}

/// A finished cut of one part, with what it costs beyond its rooms while it is alone.
struct Half {
    state: State,
    alone: f64,
    /// Where the rooms one passes through come to the line between it and each of the others:
    /// room, from, to.
    doors: Vec<Vec<(usize, i64, i64)>>,
}

fn hall(k: RoomKind) -> bool {
    matches!(k, RoomKind::Hall | RoomKind::Corridor)
}

fn rooms_of(leaves: &[Leaf]) -> Vec<(usize, Rect)> {
    leaves.iter().map(|l| (l.rooms[0], l.r)).collect()
}

/// How even the rooms of each class are: the least share a room has of the largest of its
/// class, one from `near` on.
pub fn evenly(rooms: impl Iterator<Item = (usize, f64)>, near: f64) -> f64 {
    let mut classes: BTreeMap<usize, (f64, f64)> = BTreeMap::new();
    for (class, area) in rooms {
        let c = classes.entry(class).or_insert((area, area));
        *c = (c.0.min(area), c.1.max(area));
    }
    let share = |(lo, hi): &(f64, f64)| (lo / hi / near).min(1.0);
    classes.values().map(share).fold(1.0, f64::min)
}

impl LevelCtx<'_> {
    /// The length of a wall two rooms share that holds a door between them.
    fn way(&self, i: usize, j: usize) -> i64 {
        self.door_width(i, j) + 2 * opening_rules().node_clear_mm
    }

    // ------------------------------------------------------------------ what it is worth

    /// What a finished storey costs beyond its rooms.
    pub(super) fn worth(&self, rooms: &[(usize, Rect)]) -> f64 {
        self.past_halls(rooms, &[])
            + self.halls_beside(rooms)
            + self.yard_missed(rooms)
            + self.no_way_out(rooms)
            + self.pipes(rooms)
            + self.twins(rooms)
    }

    /// What a part cut alone costs beyond its rooms, by what the other may still bring.
    pub(super) fn alone(&self, rooms: &[(usize, Rect)]) -> f64 {
        self.past_halls(rooms, &self.others) + self.pipes(rooms) + self.twins(rooms)
    }

    /// Bedrooms the brief does not tell apart are to be of one size.
    fn twins(&self, rooms: &[(usize, Rect)]) -> f64 {
        let class = |i: usize| self.alike.get(i).copied().unwrap_or(i);
        let of = |i: usize, r: &Rect| {
            let slept = self.prog.rooms[i].kind == RoomKind::Bedroom;
            slept.then_some((class(i), r.area() as f64))
        };
        let p = &self.w.parts;
        let beds = rooms.iter().filter_map(|(i, r)| of(*i, r));
        p.twins * (1.0 - evenly(beds, p.twins_near))
    }

    /// The bedrooms and the bathrooms no hall leads to: none of their own part, and none
    /// that may stand across the line in the `others`. Upstairs the stair is a hall too.
    fn past_halls(&self, rooms: &[(usize, Rect)], others: &[Leaf]) -> f64 {
        let rs = &self.prog.rooms;
        let leads =
            |i: usize| hall(rs[i].kind) || (rs[i].kind == RoomKind::Stair && self.level > 0);
        let there = others.iter().filter(|o| o.rooms.iter().any(|&j| leads(j)));
        let there: Vec<&Leaf> = there.collect();
        let p = &self.w.parts;
        let mut out = 0.0;
        for &(i, r) in rooms {
            let worth = match rs[i].kind {
                k if wet::closet(k) && rs[i].ensuite_of.is_none() => p.past_bath,
                RoomKind::Bedroom => p.past_bed,
                _ => continue,
            };
            let own = rooms
                .iter()
                .any(|&(j, q)| leads(j) && shared(&r, &q) >= self.way(i, j));
            let across = there.iter().any(|o| shared(&r, &o.r) >= self.way(i, i));
            if !own && !across {
                out += worth;
            }
        }
        out
    }

    /// The hall and the corridor do not run side by side.
    fn halls_beside(&self, rooms: &[(usize, Rect)]) -> f64 {
        let p = &self.w.parts;
        let halls: Vec<&(usize, Rect)> = rooms
            .iter()
            .filter(|(i, _)| hall(self.prog.rooms[*i].kind))
            .collect();
        let mut out = 0.0;
        for (k, a) in halls.iter().enumerate() {
            for b in &halls[k + 1..] {
                if shared(&a.1, &b.1) > p.halls_beside_mm {
                    out += p.halls_beside;
                }
            }
        }
        out
    }

    /// How far the plan of an L is from looking into its yard: the living room, else the
    /// dining room or the kitchen, has a wall on it wide enough for a glazed door.
    fn yard_missed(&self, rooms: &[(usize, Rect)]) -> f64 {
        let (Some(n), 0) = (&self.notch, self.level) else {
            return 0.0;
        };
        let c = &self.w.corner;
        let looks = |f: &dyn Fn(RoomKind) -> bool| {
            rooms
                .iter()
                .any(|(i, r)| f(self.prog.rooms[*i].kind) && shared(r, n) >= c.yard_wall_mm)
        };
        if looks(&|k| k == RoomKind::Living) {
            0.0
        } else if looks(&|k| matches!(k, RoomKind::Dining | RoomKind::Kitchen)) {
            c.yard_other
        } else {
            c.yard_missed
        }
    }

    /// The waste pipes: metres to the risers, and from them to those of the next storeys, as
    /// a riser goes straight on.
    fn pipes(&self, rooms: &[(usize, Rect)]) -> f64 {
        let kinds: Vec<(RoomKind, Rect)> = rooms
            .iter()
            .map(|&(i, r)| (self.prog.rooms[i].kind, r))
            .collect();
        let over = self.bar.map(|b| [b]);
        let d = wet::drains(&self.w.wet, &kinds, over.as_ref().map(|b| &b[..]));
        let aside = |p: &(i64, i64)| {
            let far = |q: &(i64, i64)| (p.0 - q.0).abs() + (p.1 - q.1).abs();
            self.near.risers.iter().map(far).min().unwrap_or(0) as f64 / 1000.0
        };
        self.w.wet.metre * (d.metres + d.risers.iter().map(aside).sum::<f64>())
    }

    /// What a wet room costs over a room one lives in, and such a room under a wet one.
    pub(super) fn over_or_under(&self, k: RoomKind, r: &Rect) -> f64 {
        let over = |v: &[Rect]| v.iter().map(|q| q.overlap(r)).sum::<i128>() as f64;
        let w = &self.w.wet;
        let mut out = 0.0;
        if wet::heavy(k) {
            out +=
                w.over * wet::weight(w, k).unwrap_or(0.0) * over(&self.near.over) / r.area() as f64;
        }
        if wet::lived_in(k) {
            out += w.over * over(&self.near.under) / 5e6;
        }
        out
    }

    /// The least of [`LevelCtx::over_or_under`] for the rooms of a part, wherever in it they
    /// come to stand.
    pub(super) fn misplaced(&self, l: &Leaf) -> f64 {
        if self.near.over.is_empty() && self.near.under.is_empty() {
            return 0.0;
        }
        let rs = &self.prog.rooms;
        let floor = |f: &dyn Fn(RoomKind) -> bool| -> f64 {
            l.rooms
                .iter()
                .filter(|&&i| f(rs[i].kind))
                .map(|&i| self.fair[i].max(rs[i].min).min(rs[i].max))
                .sum()
        };
        let over = |v: &[Rect]| v.iter().map(|q| q.overlap(&l.r)).sum::<i128>() as f64 / 1e6;
        let mut short = 0.0;
        if !self.near.over.is_empty() {
            let free = l.r.area() as f64 / 1e6 - over(&self.near.over);
            short += (floor(&wet::heavy) - free).max(0.0);
        }
        if !self.near.under.is_empty() {
            let free = floor(&|k| !wet::lived_in(k));
            short += (over(&self.near.under) - free).max(0.0);
        }
        self.w.wet.over * short / 5.0
    }

    /// A corridor few rooms open onto is room given away.
    fn idle(&self, rooms: &[(usize, Rect)]) -> f64 {
        let rs = &self.prog.rooms;
        let p = &self.w.parts;
        let mut out = 0.0;
        for &(i, r) in rooms {
            if rs[i].kind != RoomKind::Corridor || !rs[i].added {
                continue;
            }
            let opens = |j: usize, q: &Rect| {
                j != i && !self.rules.is_transit(rs[j].kind) && shared(&r, q) >= self.way(i, j)
            };
            // Another hall leads there as well.
            let else_where = |j: usize, q: &Rect| {
                rooms
                    .iter()
                    .any(|&(k, h)| k != i && hall(rs[k].kind) && shared(&h, q) >= self.way(k, j))
            };
            let own = rooms
                .iter()
                .filter(|(j, q)| opens(*j, q) && !else_where(*j, q));
            out += p.idle * p.idle_rooms.saturating_sub(own.count()) as f64;
        }
        out
    }

    /// The walls of one part that meet the line between the two close to a wall of the other
    /// and not in line with it: two columns would stand too near each other there.
    fn not_in_line(&self, a: &[Leaf], b: &[Leaf], line: (bool, i64, i64, i64)) -> f64 {
        let (along_x, pos, lo, hi) = line;
        let ends = |v: &[Leaf]| -> Vec<i64> {
            // The corners of the line are walls of both.
            let mut out = vec![lo, hi];
            for l in v {
                let (from, to) = if along_x {
                    (l.r.y0, l.r.y1)
                } else {
                    (l.r.x0, l.r.x1)
                };
                if from == pos || to == pos {
                    out.extend(if along_x {
                        [l.r.x0, l.r.x1]
                    } else {
                        [l.r.y0, l.r.y1]
                    });
                }
            }
            out.sort_unstable();
            out.dedup();
            out
        };
        let near = |p: i64, q: i64| p != q && (p - q).abs() < self.w.parts.close_mm;
        let (x, y) = (ends(a), ends(b));
        let close: usize = x
            .iter()
            .map(|&p| y.iter().filter(|&&q| near(p, q)).count())
            .sum();
        self.w.parts.close * close as f64
    }

    // ------------------------------------------------------------------ strips of rooms

    /// What the rooms `g` cost side by side in a band `depth` deep and `len` long (net), each
    /// from side to side of it: how far their floors get from their shares and how long they
    /// are for their width. None when one of them is too narrow so or they do not fill it.
    pub(super) fn band_cost(&self, g: &[usize], depth: i64, len: i64) -> Option<f64> {
        let rs = &self.prog.rooms;
        let ti = 2 * self.hi();
        let free = len - ti * (g.len() as i64 - 1);
        if depth <= 0 || free <= 0 {
            return None;
        }
        let d = depth as f64 / 1000.0;
        // The narrowest and the widest each may be, m.
        let mut bands: Vec<(f64, f64, f64)> = Vec::with_capacity(g.len());
        for &i in g {
            let r = &rs[i];
            let lo = (r.min / d).max(r.min_w as f64 / 1000.0);
            let hi = r.max / d;
            if lo > hi || (r.min_w > depth && !r.open) {
                return None;
            }
            let fair = (self.fair[i].max(r.min).min(r.max) / d).max(lo).min(hi);
            bands.push((fair, lo, hi));
        }
        let total = free as f64 / 1000.0;
        let least: f64 = bands.iter().map(|b| b.1).sum();
        let most: f64 = bands.iter().map(|b| b.2).sum();
        if least > total + 0.05 || most < total - 0.05 {
            return None;
        }
        let f = fair_targets(&bands, total.max(least).min(most));
        let p = &self.w.penalties;
        let mut cost = 0.0;
        for (&i, w) in g.iter().zip(f) {
            let r = &rs[i];
            let fair = self.fair[i].max(r.min).min(r.max);
            cost += (w * d - fair).abs() / fair;
            let ratio = w.max(d) / w.min(d);
            if !matches!(r.kind, RoomKind::Corridor | RoomKind::Stair) {
                if ratio > self.rules.room_aspect_ok {
                    cost += p.aspect * (ratio - self.rules.room_aspect_ok);
                }
                if !r.open && self.rules.tunnel.is(r.kind, (w * 1000.0) as i64, depth) {
                    return None;
                }
            }
        }
        Some(cost)
    }

    /// The part `r` with the rooms `on` and among them the hub `h` as a strip of its least
    /// width along the longer or the shorter side of it, the other rooms in a band on one or
    /// both sides of the strip: [`LevelCtx::spine_starts`] for a part.
    fn spines(&self, r: &Rect, on: &[usize], h: usize) -> Vec<(f64, Vec<Leaf>)> {
        let rs = &self.prog.rooms;
        let others: Vec<usize> = on.iter().copied().filter(|&i| i != h).collect();
        let m = others.len();
        if !(1..=12).contains(&m) {
            return Vec::new();
        }
        let lat = self.rules.lattice_mm;
        let ti = 2 * self.hi();
        let hx = self.hx();
        let up = |v: i64| v.div_euclid(lat) * lat + if v.rem_euclid(lat) > 0 { lat } else { 0 };
        let down = |v: i64| v.div_euclid(lat) * lat;
        let share = |i: usize| self.fair[i].max(rs[i].min).min(rs[i].max);
        let widest = |g: &[usize]| g.iter().map(|&i| rs[i].min_w).max().unwrap_or(0);
        let mut out = Vec::new();
        for along_x in [true, false] {
            let (lo, hi) = if along_x { (r.y0, r.y1) } else { (r.x0, r.x1) };
            let len = if along_x { r.width() } else { r.height() };
            let rect = |a: i64, b: i64| {
                if along_x {
                    Rect::new(r.x0, a, r.x1, b)
                } else {
                    Rect::new(a, r.y0, b, r.y1)
                }
            };
            let pin = self.pinned.filter(|(si, _)| on.contains(si));
            for mask in 0u32..(1 << m) {
                let twin = |b: usize| {
                    (0..b)
                        .rev()
                        .find(|&a| self.alike[others[a]] == self.alike[others[b]])
                };
                if (0..m)
                    .any(|b| mask & (1 << b) != 0 && twin(b).is_some_and(|a| mask & (1 << a) == 0))
                {
                    continue;
                }
                let pick = |v: bool| -> Vec<usize> {
                    (0..m)
                        .filter(|k| (mask & (1 << k) != 0) == v)
                        .map(|k| others[k])
                        .collect()
                };
                let (low, high) = (pick(true), pick(false));
                let edge = low.is_empty() || high.is_empty();
                let t = if edge {
                    up(rs[h].min_w + hx + ti / 2)
                } else {
                    up(rs[h].min_w + ti)
                };
                let s0 = if low.is_empty() {
                    lo
                } else if high.is_empty() {
                    hi - t
                } else {
                    let fa = low.iter().map(|&i| share(i)).sum::<f64>();
                    let fb = high.iter().map(|&i| share(i)).sum::<f64>();
                    lo + down(((hi - lo - t) as f64 * fa / (fa + fb)) as i64 + lat / 2)
                };
                let s0 = match pin {
                    Some((si, sr)) => {
                        let (a, b) = if along_x {
                            (sr.y0, sr.y1)
                        } else {
                            (sr.x0, sr.x1)
                        };
                        if low.contains(&si) && a == lo {
                            b
                        } else if high.contains(&si) && b == hi {
                            a - t
                        } else {
                            continue;
                        }
                    }
                    None => s0,
                };
                // The strip where the bands on its sides cost the least together.
                let moves: &[i64] = if edge || pin.is_some() {
                    &[0]
                } else {
                    &[0, -3, 3, -6, 6, -9, 9, -12, 12]
                };
                let band = |g: &[usize], a: i64, b: i64| -> Option<f64> {
                    if g.is_empty() {
                        return Some(0.0);
                    }
                    let depth = b - a - hx - ti / 2;
                    if depth < widest(g) {
                        return None;
                    }
                    self.band_cost(g, depth, len - 2 * hx)
                };
                let best = moves
                    .iter()
                    .filter_map(|k| {
                        let s0 = s0 + k * lat;
                        let s1 = s0 + t;
                        if s0 < lo
                            || s1 > hi
                            || (s0 == lo) != low.is_empty()
                            || (s1 == hi) != high.is_empty()
                        {
                            return None;
                        }
                        Some((band(&low, lo, s0)? + band(&high, s1, hi)?, s0))
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
                let Some((worth, s0)) = best else { continue };
                let s1 = s0 + t;
                let mut leaves = Vec::new();
                if !low.is_empty() {
                    leaves.push(Leaf {
                        r: rect(lo, s0),
                        rooms: low,
                        across: Some(along_x),
                    });
                }
                leaves.push(Leaf::free(rect(s0, s1), vec![h]));
                if !high.is_empty() {
                    leaves.push(Leaf {
                        r: rect(s1, hi),
                        rooms: high,
                        across: Some(along_x),
                    });
                }
                out.push((worth, leaves));
            }
        }
        out
    }

    /// [`LevelCtx::spines`] of the part, and of what is left of it when a room of its own
    /// takes one end of it from side to side: the strip ends at the door of that room.
    fn spines_with_ends(&self, r: &Rect, on: &[usize], h: usize) -> Vec<(f64, Vec<Leaf>)> {
        let rs = &self.prog.rooms;
        let mut out = self.spines(r, on, h);
        let lat = self.rules.lattice_mm;
        let ti = 2 * self.hi();
        let hx = self.hx();
        let ends: Vec<usize> = on
            .iter()
            .copied()
            .filter(|&i| i != h && !rs[i].circulation && rs[i].void_of.is_none())
            .filter(|&i| {
                !on.iter()
                    .any(|&j| j < i && self.alike.get(j) == self.alike.get(i))
            })
            .collect();
        for &e in &ends {
            let rest: Vec<usize> = on.iter().copied().filter(|&i| i != e).collect();
            if rest.len() < 2 {
                continue;
            }
            for vertical in [true, false] {
                let (len, across) = if vertical {
                    (r.width(), r.height())
                } else {
                    (r.height(), r.width())
                };
                let net = across - 2 * hx;
                let area = self.fair[e].max(rs[e].min).min(rs[e].max) * 1e6;
                let deep = ((area / net as f64) as i64).max(rs[e].min_w) + hx + ti / 2;
                let deep = (deep + lat - 1).div_euclid(lat) * lat;
                if deep >= len {
                    continue;
                }
                for low in [true, false] {
                    let (a, b) = if vertical {
                        split(r, true, if low { r.x0 + deep } else { r.x1 - deep })
                    } else {
                        split(r, false, if low { r.y0 + deep } else { r.y1 - deep })
                    };
                    let (end, left) = if low { (a, b) } else { (b, a) };
                    if self.finish(e, &end).is_none() {
                        continue;
                    }
                    for (c, mut v) in self.spines(&left, &rest, h) {
                        v.push(Leaf::free(end, vec![e]));
                        out.push((c, v));
                    }
                }
            }
        }
        out
    }

    /// Whether the rooms of one part can all be entered: from a room one passes through of
    /// their own part or across the line between the two.
    pub(super) fn part_holds(&self, rooms: &[(usize, Rect)]) -> bool {
        if self.others.is_empty() {
            return true;
        }
        let rs = &self.prog.rooms;
        let clear = 2 * sikkatu_model::catalog::opening_rules().node_clear_mm;
        let hub = |i: usize| self.rules.is_transit(rs[i].kind) && !rs[i].open;
        let led = self.others.iter();
        let led: Vec<&Leaf> = led.filter(|o| o.rooms.iter().any(|&j| hub(j))).collect();
        let there = !led.is_empty();
        let past = |i: usize, r: &Rect| {
            let long = self.door_width(i, i) + clear;
            led.iter().any(|o| shared(r, &o.r) >= long)
        };
        // The hubs reached from the other part, or from the first of them.
        let hubs: Vec<&(usize, Rect)> = rooms.iter().filter(|(i, _)| hub(*i)).collect();
        let mut seen: Vec<bool> = hubs.iter().map(|(i, r)| past(*i, r)).collect();
        if !seen.iter().any(|&x| x) {
            if there && !hubs.is_empty() {
                return false;
            }
            if let Some(f) = seen.first_mut() {
                *f = true;
            }
        }
        loop {
            let mut more = false;
            for k in 0..hubs.len() {
                if !seen[k]
                    && (0..hubs.len()).any(|m| {
                        seen[m]
                            && shared(&hubs[k].1, &hubs[m].1)
                                >= self.door_width(hubs[k].0, hubs[m].0) + clear
                    })
                {
                    seen[k] = true;
                    more = true;
                }
            }
            if !more {
                break;
            }
        }
        if seen.iter().any(|x| !x) {
            return false;
        }
        let direct = |i: usize, r: &Rect| {
            past(i, r)
                || hubs
                    .iter()
                    .any(|(j, q)| *j != i && shared(r, q) >= self.door_width(i, *j) + clear)
        };
        rooms.iter().all(|&(i, r)| {
            hub(i)
                || rs[i].open
                || rs[i].void_of.is_some()
                || match rs[i].ensuite_of {
                    Some(b) => rooms
                        .iter()
                        .any(|&(j, q)| j == b && shared(&r, &q) >= self.door_width(i, j) + clear),
                    None => {
                        direct(i, &r)
                            || rooms.iter().any(|&(j, q)| {
                                j != i
                                    && self.rules.enters_from(rs[j].kind, rs[i].kind)
                                    && shared(&r, &q) >= self.door_width(i, j) + clear
                                    && direct(j, &q)
                            })
                    }
                }
        })
    }

    // ------------------------------------------------------------------ the two together

    /// The finished cuts of the storey in two parts, the cheapest first.
    pub fn in_parts(&mut self, budget: &mut Budget, want: usize) -> Vec<State> {
        let shares = self.shares();
        let per = (budget.0 / (2 * self.w.parts.shares.max(1) as u64)).max(1);
        let mut done: Vec<State> = Vec::new();
        for s in &shares {
            let a = self.half(&s.first, std::slice::from_ref(&s.second), budget, per);
            if a.is_empty() {
                continue;
            }
            let b = self.half(&s.second, std::slice::from_ref(&s.first), budget, per);
            if !b.is_empty() {
                self.join(s, &a, &b, &mut done);
            }
        }
        done.sort_by(|a, b| a.cost.total_cmp(&b.cost).then(a.key.cmp(&b.key)));
        done.dedup_by(|a, b| a.key == b.key);
        done.truncate(2 * want.max(1));
        done
    }

    /// The best cuts of the part `own` while the `others` that touch it are not cut yet: strips
    /// along its halls with half of the budget `per`, then every way.
    fn half(&mut self, own: &Leaf, others: &[Leaf], budget: &mut Budget, per: u64) -> Vec<Half> {
        self.others = others.to_vec();
        let rs = &self.prog.rooms;
        let mut strips: Vec<State> = Vec::new();
        for &h in own.rooms.iter().filter(|&&i| hall(rs[i].kind)) {
            for (cost, leaves) in self.spines_with_ends(&own.r, &own.rooms, h) {
                let aside: f64 = leaves.iter().map(|l| self.misplaced(l)).sum();
                if let Some(mut s) = self.start(leaves, 0.0) {
                    s.rest = cost + aside;
                    strips.push(s);
                }
            }
        }
        strips.sort_by(|a, b| {
            (a.cost + a.rest)
                .total_cmp(&(b.cost + b.rest))
                .then(a.key.cmp(&b.key))
        });
        strips.truncate(2 * self.w.search.beam);
        let keep = self.w.parts.halves;
        let given = per.min(budget.0);
        let mut first = Budget(given / 2);
        let mut found = self.search(strips, &mut first, keep);
        let mut left = Budget(given - (given / 2 - first.0));
        let whole: Vec<State> = self.start(vec![own.clone()], 0.0).into_iter().collect();
        found.extend(self.search(whole, &mut left, keep));
        budget.0 -= given - left.0;
        found.sort_by(|a, b| a.cost.total_cmp(&b.cost).then(a.key.cmp(&b.key)));
        found.dedup_by(|a, b| a.key == b.key);
        let halves = found
            .into_iter()
            .map(|state| {
                let through = |l: &&Leaf| {
                    let r = &rs[l.rooms[0]];
                    self.rules.is_transit(r.kind) && !r.open
                };
                let doors_to = |o: &Leaf| {
                    let at_line = |l: &Leaf| touch(&l.r, &o.r).map(|t| (l.rooms[0], t.2, t.3));
                    let on = state.leaves.iter().filter(through);
                    on.filter_map(at_line).collect()
                };
                Half {
                    alone: self.alone(&rooms_of(&state.leaves)),
                    doors: others.iter().map(doors_to).collect(),
                    state,
                }
            })
            .collect();
        self.others.clear();
        halves
    }

    /// Puts the halves of a share together: those whose ways through meet at the line, the
    /// cheapest pairs first by themselves, then by their pipes, then looked at whole.
    fn join(&self, s: &Share, a: &[Half], b: &[Half], done: &mut Vec<State>) {
        let rs = &self.prog.rooms;
        let p = &self.w.parts;
        let Some(line) = touch(&s.first.r, &s.second.r) else {
            return;
        };
        let through = |l: &Leaf| l.rooms.iter().any(|&i| self.rules.is_transit(rs[i].kind));
        let both = through(&s.first) && through(&s.second);
        let meet = |x: &Half, y: &Half| !both || self.doors_meet(&x.doors[0], &y.doors[0]);
        let mut pairs: Vec<(f64, usize, usize, f64)> = Vec::new();
        for (i, x) in a.iter().enumerate() {
            for (j, y) in b.iter().enumerate() {
                if meet(x, y) {
                    let aside = self.not_in_line(&x.state.leaves, &y.state.leaves, line);
                    pairs.push((x.state.cost + y.state.cost + aside, i, j, aside));
                }
            }
        }
        let first = |p: &(f64, usize, usize, f64), q: &(f64, usize, usize, f64)| {
            p.0.total_cmp(&q.0).then((p.1, p.2).cmp(&(q.1, q.2)))
        };
        pairs.sort_by(first);
        pairs.truncate(p.pairs_looked.max(p.pairs));
        let leaves = |i: usize, j: usize| -> Vec<Leaf> {
            let (x, y) = (&a[i].state.leaves, &b[j].state.leaves);
            x.iter().chain(y).cloned().collect()
        };
        for (cost, i, j, _) in &mut pairs {
            let rooms = rooms_of(&leaves(*i, *j));
            *cost += self.pipes(&rooms) + self.twins(&rooms) - a[*i].alone - b[*j].alone;
        }
        pairs.sort_by(first);
        for &(_, i, j, aside) in pairs.iter().take(p.pairs) {
            let leaves = leaves(i, j);
            let rooms = rooms_of(&leaves);
            if self.access_misses(&rooms) != 0
                || !self.musts_held(&rooms)
                || !self.entry_ok(&rooms)
                || !level_holds(self.prog, self.level, &rooms, &self.shapes)
                || self.stair_ways(&rooms) == 0
                || !self.galleries_ok(&rooms)
            {
                continue;
            }
            let own = |h: &Half| h.state.cost - h.alone;
            let cost = s.cost
                + own(&a[i])
                + own(&b[j])
                + self.w.penalties.gallery * self.second_light_misses(&rooms)
                + self.worth(&rooms)
                + self.idle(&rooms)
                + aside;
            done.push(State {
                key: Self::key(&leaves),
                leaves,
                cost,
                rest: 0.0,
            });
        }
    }

    /// Whether a door may stand between a room one passes through on one side of a line and one
    /// on the other.
    fn doors_meet(&self, a: &[(usize, i64, i64)], b: &[(usize, i64, i64)]) -> bool {
        a.iter().any(|d| {
            let long = |e: &(usize, i64, i64)| d.2.min(e.2) - d.1.max(e.1);
            b.iter().any(|e| long(e) >= self.way(d.0, e.0))
        })
    }

    /// The two parts the outline falls into, every way: an L along either of the walls that
    /// meet at its yard, a rectangle across.
    fn partings(&self) -> Vec<(Rect, Rect)> {
        let fp = self.fp;
        let Some(n) = self.notch else {
            let lat = self.rules.lattice_mm;
            let at = |lo: i64, hi: i64, s: f64| {
                lo + (((hi - lo) as f64 * s) as i64 + lat / 2).div_euclid(lat) * lat
            };
            let both = |&s: &f64| {
                [
                    split(&fp, true, at(fp.x0, fp.x1, s)),
                    split(&fp, false, at(fp.y0, fp.y1, s)),
                ]
            };
            return self.w.parts.across.iter().flat_map(both).collect();
        };
        let (west, low) = (n.x0 == fp.x0, n.y0 == fp.y0);
        let beside = if west {
            Rect::new(n.x1, fp.y0, fp.x1, fp.y1)
        } else {
            Rect::new(fp.x0, fp.y0, n.x0, fp.y1)
        };
        let behind = if low {
            Rect::new(fp.x0, n.y1, fp.x1, fp.y1)
        } else {
            Rect::new(fp.x0, fp.y0, fp.x1, n.y0)
        };
        let (y0, y1) = if low { (n.y1, fp.y1) } else { (fp.y0, n.y0) };
        let (x0, x1) = if west { (n.x1, fp.x1) } else { (fp.x0, n.x0) };
        vec![
            (beside, Rect::new(n.x0, y0, n.x1, y1)),
            (behind, Rect::new(x0, n.y0, x1, n.y1)),
        ]
    }

    /// The ways to share the rooms of the storey between two parts that promise most: the
    /// floors of both filled near the shares of their rooms, the day apart from the night,
    /// a bathroom where one sleeps, no wish on neighbours broken for nothing.
    fn shares(&self) -> Vec<Share> {
        let rs = &self.prog.rooms;
        let on = self.prog.cut_on_level(self.level);
        let m = on.len();
        if !(2..=17).contains(&m) {
            return Vec::new();
        }
        let p = &self.w.parts;
        // The least and the largest floors, the walls round the rooms and the widest of their
        // least widths, over every set of rooms: by the set without its first room.
        let round = |r: &Room| 4.1 * (r.target * 1e6).sqrt();
        let sets = 1usize << m;
        let mut of: Vec<(f64, f64, f64, i64)> = vec![(0.0, 0.0, 0.0, 0); sets];
        for s in 1..sets {
            let r = &rs[on[s.trailing_zeros() as usize]];
            let rest = of[s & (s - 1)];
            of[s] = (
                rest.0 + r.min,
                rest.1 + r.max,
                rest.2 + round(r),
                rest.3.max(r.min_w),
            );
        }
        let ti = 2.0 * self.hi() as f64;
        // What the rooms of a set get of the part `r`, net m², when it holds them.
        let floor = |r: &Rect, s: usize| -> Option<f64> {
            let (least, most, walls, widest) = of[s];
            let (w, d) = self.net(r, false);
            let inner = ((walls - 2.0 * (w + d) as f64) / 2.0).max(0.0);
            let floor = ((w * d) as f64 - ti * inner) / 1e6;
            let holds = w.min(d) >= widest && (w * d) as f64 / 1e6 >= least && floor <= most * 1.05;
            holds.then_some(floor)
        };
        let bit = |i: usize| on.iter().position(|&j| j == i).map(|k| 1usize << k);
        // An ensuite bathroom stays with its bedroom; of rooms alike the first ones go to the
        // first part.
        let tied: Vec<(usize, usize)> = on
            .iter()
            .filter_map(|&i| Some((bit(i)?, bit(rs[i].ensuite_of?)?)))
            .collect();
        let order: Vec<(usize, usize)> = (0..m)
            .filter_map(|b| {
                let twin = |&a: &usize| self.alike[on[a]] == self.alike[on[b]];
                Some((1 << (0..b).rev().find(twin)?, 1 << b))
            })
            .collect();
        let partings = self.partings();
        let mut picks: Vec<(f64, usize, usize)> = Vec::new();
        for (at, (ra, rb)) in partings.iter().enumerate() {
            for s in 1..sets - 1 {
                if order.iter().any(|&(a, b)| s & a == 0 && s & b != 0)
                    || tied.iter().any(|&(a, b)| (s & a == 0) != (s & b == 0))
                {
                    continue;
                }
                let (Some(fa), Some(fb)) = (floor(ra, s), floor(rb, sets - 1 - s)) else {
                    continue;
                };
                let (a, b) = side_by_side(&on, s);
                if let Some((stair, place)) = self.pinned {
                    let home = if a.contains(&stair) { ra } else { rb };
                    if on.contains(&stair) && !home.contains_rect(&place) {
                        continue;
                    }
                }
                let mut cost = self.links_cost(&a, &b);
                for (g, floor) in [(&a, fa), (&b, fb)] {
                    // How far its rooms get from their shares.
                    let bands: Vec<(f64, f64, f64)> =
                        g.iter().map(|&i| self.prog.band(i)).collect();
                    for (&i, v) in g.iter().zip(fair_targets(&bands, floor)) {
                        let fair = self.fair[i].max(rs[i].min).min(rs[i].max);
                        cost += (v - fair).abs() / fair;
                    }
                }
                picks.push((cost + self.apart_well(&a, &b), at, s));
            }
        }
        picks.sort_by(|a, b| a.0.total_cmp(&b.0).then((a.1, a.2).cmp(&(b.1, b.2))));
        picks.truncate(p.shares);
        picks
            .into_iter()
            .map(|(cost, at, s)| {
                let (a, b) = side_by_side(&on, s);
                Share {
                    cost,
                    first: Leaf::free(partings[at].0, a),
                    second: Leaf::free(partings[at].1, b),
                }
            })
            .collect()
    }

    /// What it costs to have the rooms `a` in one part and `b` in the other, wherever in them
    /// they come to stand.
    fn apart_well(&self, a: &[usize], b: &[usize]) -> f64 {
        let rs = &self.prog.rooms;
        let p = &self.w.parts;
        let count =
            |g: &[usize], f: &dyn Fn(&Room) -> bool| g.iter().filter(|&&i| f(&rs[i])).count();
        let mut cost = 0.0;
        if self.level == 0 {
            let sum = |g: &[usize], f: &dyn Fn(&Room) -> bool| -> f64 {
                g.iter()
                    .filter(|&&i| f(&rs[i]))
                    .map(|&i| rs[i].target)
                    .sum()
            };
            let day = |r: &Room| r.public && !r.entry && !r.open;
            let night = |r: &Room| r.private;
            let (da, db) = (sum(a, &day), sum(b, &day));
            let (na, nb) = (sum(a, &night), sum(b, &night));
            cost += p.day_night * (da + nb).min(db + na) / (da + db + na + nb).max(1.0);
        }
        // Whoever sleeps in a part has a bathroom in it, and one is left for the day.
        let bath = |r: &Room| wet::closet(r.kind) && r.ensuite_of.is_none();
        let baths = count(a, &bath) + count(b, &bath);
        for g in [a, b] {
            if baths > 0 && count(g, &bath) == 0 {
                if count(g, &|r| r.kind == RoomKind::Bedroom) > 0 {
                    cost += p.no_bath;
                }
                if baths > 1 {
                    cost += p.no_day_bath;
                }
            }
        }
        // Two closets stay in one part, or meet across the line.
        let (ca, cb) = (
            count(a, &|r| wet::closet(r.kind)),
            count(b, &|r| wet::closet(r.kind)),
        );
        if ca + cb == 2 && ca == cb {
            cost += p.split_closets;
        }
        // Two halls in one part are one too many.
        if [a, b].iter().any(|g| count(g, &|r| hall(r.kind)) > 1) {
            cost += p.two_halls;
        }
        cost
    }
}

/// The rooms of the set `s` of `on`, and the others.
fn side_by_side(on: &[usize], s: usize) -> (Vec<usize>, Vec<usize>) {
    let pick = |v: bool| {
        let of = on
            .iter()
            .enumerate()
            .filter(|(k, _)| (s & (1 << k) != 0) == v);
        of.map(|(_, &i)| i).collect()
    };
    (pick(true), pick(false))
}
