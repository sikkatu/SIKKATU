// SPDX-License-Identifier: AGPL-3.0-or-later
//! The sections of the members of a roof: the cheapest that carry it under every combination,
//! found by solving the scheme again and again until it stands with the sections it was solved
//! with.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

use sikkatu_model::rafters::{PartKind, RafterKind, Why};
use sikkatu_model::RoofKind;

use super::data::{rules, Profile};
use super::joints::Splice;
use super::lay::{along_hip, notch, seat};
use super::net::{Feet, Net, On, Stick, Stop, WINDS};
use super::shape::Shape;
use super::strength::{Force, Free, Lasts, Stuff};
use crate::bar::Section;
use crate::scheme::{Bar, Put};
use crate::statics::{Shift, Solved, Structure};

/// The kinds that have sections of their own; jacks are rafters.
pub const KINDS: [PartKind; 8] = [
    PartKind::Rafter,
    PartKind::Edge,
    PartKind::Hip,
    PartKind::Valley,
    PartKind::Purlin,
    PartKind::Ridge,
    PartKind::Post,
    PartKind::Girder,
];

pub fn own_kind(k: PartKind) -> PartKind {
    if k == PartKind::Jack {
        PartKind::Rafter
    } else {
        k
    }
}

/// The section of each kind of member.
pub type Sections = BTreeMap<PartKind, Profile>;

/// The place of a section in the list of its kind, and how long that is.
pub fn place_of(m: RafterKind, kind: PartKind, p: &Profile) -> (usize, usize) {
    let all = rules().sections(m, kind);
    let at = all.iter().position(|x| x.made == p.made);
    (at.unwrap_or(all.len() - 1), all.len())
}

/// How much of a section is used, and by what.
pub type Need = (f64, Why);

/// The places of a bar its forces are read at.
pub const PLACES: usize = 5;
/// A section is taken up to this part of its strength: the last rounding may add a hair.
const FULL: f64 = 0.98;
const ROUNDS: usize = 10;

/// How long a level cut in a rafter `side` thick has to be that presses with `down` over the
/// share of its strength.
fn seat_for(down: f64, side: f64) -> f64 {
    const LEAST_MM: f64 = 60.0;
    let need = down / (side * rules().timber.crush_across_mpa * FULL);
    if need.is_finite() {
        (need / 5.0).ceil() * 5.0
    } else {
        0.0
    }
    .max(LEAST_MM)
}

/// A combination of cases with their factors.
#[derive(Clone, Debug)]
pub struct Sum {
    pub parts: Vec<(usize, f64)>,
    pub lasts: Lasts,
    /// Of characteristic loads, for the sag.
    pub sag: bool,
    /// The wind lifts the roof.
    pub lifts: bool,
}

/// The cases of a roof but for its own weight, which changes with its sections.
pub struct Cases {
    pub puts: Vec<Vec<Put>>,
    pub sums: Vec<Sum>,
}

const OWN: usize = 0;
const HEAVY: usize = 1;
const LIGHT: usize = 2;
const REPAIR: usize = 3;

/// The loads of `on` over the slopes of `s`, and how they come together (SP 20, section 6);
/// `short` are the factors of the snow and of the men who mend the roof.
pub fn cases(net: &Net, s: &Shape, on: &On, short: [f64; 2]) -> Cases {
    let r = rules();
    let l = &r.loads;
    let mut puts = vec![
        Vec::new(),
        net.down(s, false, &|_, _, _| on.heavy),
        net.down(s, false, &|_, _, _| on.light),
        net.down(s, true, &|_, _, _| on.repair),
    ];
    puts[HEAVY].extend(net.on_edges(on.boards));
    // The snow in every way it lies.
    let mut snow = Vec::new();
    for way in on.snow.iter().filter(|w| w.iter().any(|q| q.kpa > 0.0)) {
        snow.push(puts.len());
        let kpa = |i: usize, along: f64, t: f64| {
            let f = &s.faces[i];
            way[f.plane_at(t)].at(f, along, t)
        };
        puts.push(net.down(s, true, &kpa));
    }
    let mut push = Vec::new();
    let mut lift = Vec::new();
    for w in 0..WINDS.len() {
        push.push(puts.len());
        puts.push(net.wind(s, on.wind, w, true));
        lift.push(puts.len());
        puts.push(net.wind(s, on.wind, w, false));
    }
    let [snow_gamma, repair_gamma] = short;
    let dead = vec![(OWN, l.own_gamma), (HEAVY, l.covering_gamma)];
    let sum = |more: &[(usize, f64)], lasts, sag, lifts| Sum {
        parts: more.to_vec(),
        lasts,
        sag,
        lifts,
    };
    let with = |more: &[(usize, f64)]| [&dead[..], more].concat();
    let mut sums = vec![
        sum(&dead, Lasts::Always, false, false),
        sum(&with(&[(REPAIR, repair_gamma)]), Lasts::Short, false, false),
        sum(&[(OWN, 1.0), (HEAVY, 1.0)], Lasts::Always, true, false),
    ];
    for &q in &snow {
        sums.push(sum(&with(&[(q, snow_gamma)]), Lasts::Snow, false, false));
        sums.push(sum(
            &[(OWN, 1.0), (HEAVY, 1.0), (q, 1.0)],
            Lasts::Snow,
            true,
            false,
        ));
        for &w in &push {
            let both = [(q, snow_gamma), (w, r.wind.gamma * l.second_psi)];
            sums.push(sum(&with(&both), Lasts::Wind, false, false));
        }
    }
    for &w in &push {
        sums.push(sum(&with(&[(w, r.wind.gamma)]), Lasts::Wind, false, false));
    }
    for &w in &lift {
        let least = [
            (OWN, l.least_gamma),
            (LIGHT, l.least_gamma),
            (w, r.wind.gamma),
        ];
        sums.push(sum(&least, Lasts::Wind, false, true));
    }
    Cases { puts, sums }
}

/// One way the roof is held, solved for every case.
#[derive(Clone)]
struct Way {
    /// By cases, by bars, by places.
    forces: Vec<Vec<[Section; PLACES]>>,
    shifts: Vec<Vec<Shift>>,
    feet: Vec<Vec<Shift>>,
    /// The most a rafter presses a purlin with, N, by the share of the strength that is left
    /// then; and how long the level cut in the thinnest one has to be for that.
    on_purlins: f64,
    seat: f64,
}

/// A roof solved with its sections.
#[derive(Clone)]
pub struct Stands {
    pub sections: Sections,
    /// The rafters for which one board of two is enough, by the members of the net.
    pub light: Vec<bool>,
    ways: Vec<Way>,
}

impl Stands {
    /// The way it is held in where its feet give; the only way under a shed.
    pub fn gives(&self) -> usize {
        self.ways.len() - 1
    }

    /// The same forces in members one kind of which is of another section.
    pub fn with(&self, kind: PartKind, other: &Profile) -> Self {
        let mut out = self.clone();
        out.sections.insert(kind, other.clone());
        out
    }

    /// How long the level cuts of the rafters over the purlins are.
    pub fn seat(&self) -> f64 {
        self.ways.iter().map(|w| w.seat).fold(0.0, f64::max)
    }
}

/// The sum of a case over its parts.
fn add<const N: usize>(parts: &[(usize, f64)], of: impl Fn(usize) -> [f64; N]) -> [f64; N] {
    let mut out = [0.0; N];
    for (c, k) in parts {
        for (a, b) in out.iter_mut().zip(of(*c)) {
            *a += k * b;
        }
    }
    out
}

pub struct Sizing<'a> {
    pub net: &'a Net,
    pub shape: &'a Shape,
    pub cases: &'a Cases,
    pub stuff: Stuff,
}

impl Sizing<'_> {
    fn bar_of(&self, p: &Profile) -> Bar {
        Bar {
            joints: [0, 0],
            e: self.stuff.e(),
            g: self.stuff.g(),
            area: p.area,
            iy: p.iy,
            iz: p.iz,
            it: p.it,
        }
    }

    /// The section of the member `n`.
    fn section(&self, sections: &Sections, light: &[bool], n: usize) -> Profile {
        let p = &sections[&own_kind(self.net.sticks[n].kind)];
        if light[n] {
            p.one()
        } else {
            p.clone()
        }
    }

    pub fn of(&self, s: &Stands, n: usize) -> Profile {
        self.section(&s.sections, &s.light, n)
    }

    fn solve(&self, sections: &Sections, light: &[bool]) -> Option<Vec<Way>> {
        let mut out = vec![self.solve_way(sections, light, Feet::Held)?];
        if self.shape.kind != RoofKind::Shed {
            out.push(self.solve_way(sections, light, Feet::Give)?);
        }
        Some(out)
    }

    /// The roof solved with its feet held so; `None` where it falls.
    fn solve_way(&self, sections: &Sections, light: &[bool], feet: Feet) -> Option<Way> {
        let of = |n: usize| self.bar_of(&self.section(sections, light, n));
        let density = self.stuff.density();
        let own = self
            .net
            .own(&|n| self.section(sections, light, n).weight(density));
        let calm = self.net.scheme(&of, feet);
        // Between hips the feet that give do so otherwise in the wind, whose cases are the last.
        let hipped = feet == Feet::Give && self.shape.hipped();
        let blown = hipped.then(|| self.net.scheme(&of, Feet::Blown));
        let still = Structure::new(&calm).ok()?;
        let windy = match &blown {
            Some(scheme) => Some((Structure::new(scheme).ok()?, scheme)),
            None => None,
        };
        let winds = self.cases.puts.len() - 2 * WINDS.len();
        let mut way = Way {
            forces: Vec::new(),
            shifts: Vec::new(),
            feet: Vec::new(),
            on_purlins: 0.0,
            seat: 0.0,
        };
        for (c, puts) in self.cases.puts.iter().enumerate() {
            let puts = if c == OWN { &own } else { puts };
            let (structure, scheme) = match &windy {
                Some((structure, scheme)) if c >= winds => (structure, *scheme),
                _ => (&still, &calm),
            };
            let solved: Solved = structure.solve(puts);
            let at = |bar: usize| {
                let l = structure.length(bar);
                std::array::from_fn(|i| {
                    structure.section(&solved, bar, l * i as f64 / (PLACES - 1) as f64)
                })
            };
            way.forces.push((0..self.net.bars.len()).map(at).collect());
            let mut feet = structure.reactions(&solved);
            for (i, spring) in scheme.springs.iter().enumerate() {
                let press = structure.press(&solved, i);
                for (to, v) in feet[spring.joint].iter_mut().zip(press) {
                    *to += v;
                }
            }
            way.feet.push(feet);
            way.shifts.push(solved.shifts);
        }
        let mut thin = f64::MAX;
        for (n, x) in self.net.sticks.iter().enumerate() {
            if x.kind == PartKind::Purlin || !x.stops.contains(&Stop::Purlin) {
                continue;
            }
            thin = thin.min(self.section(sections, light, n).side);
            for k in (0..x.stops.len()).filter(|k| x.stops[*k] == Stop::Purlin) {
                for sum in self.cases.sums.iter().filter(|s| !s.sag && !s.lifts) {
                    let down = self.step_of(&way, sum, n, k) / self.stuff.share(sum.lasts);
                    way.on_purlins = way.on_purlins.max(down);
                }
            }
        }
        way.seat = seat_for(way.on_purlins, thin);
        Some(way)
    }

    /// The most slender part of a member's way: between what holds it up, and aside.
    fn free(&self, stick: usize, k: usize) -> Free {
        let x = &self.net.sticks[stick];
        let holds = |s: Stop| s.holds() || s == Stop::Top;
        let from = (0..=k).rev().find(|i| holds(x.stops[*i])).unwrap_or(0);
        let to = (k + 1..x.nodes.len())
            .find(|i| holds(x.stops[*i]))
            .unwrap_or(x.nodes.len() - 1);
        let along: f64 = (from..to).map(|i| self.net.length(x.bars[i])).sum();
        let one = self.net.length(x.bars[k]);
        let aside = match x.kind {
            // Battens every so often.
            PartKind::Rafter | PartKind::Jack | PartKind::Edge => 1_000.0f64.min(one),
            PartKind::Post => along,
            _ => one,
        };
        Free {
            up: along,
            aside,
            below: along,
        }
    }

    /// How long the lower edge of a member is pressed around each of the places its forces `f`
    /// are read at: between what holds it up or the places where the moment changes its sign.
    fn pressed(&self, stick: usize, f: &[[Force; PLACES]]) -> Vec<[f64; PLACES]> {
        const LAST: usize = PLACES - 1;
        let x = &self.net.sticks[stick];
        // The places of all its bars in a row: how far along it, the moment, whether it is held.
        let mut all: Vec<(f64, f64, bool)> = Vec::new();
        let mut start = 0.0;
        for (k, bar) in x.bars.iter().enumerate() {
            let long = self.net.length(*bar);
            for (at, f) in f[k].iter().enumerate() {
                let held = match at {
                    0 => x.stops[k].holds(),
                    LAST => x.stops[k + 1].holds(),
                    _ => false,
                };
                all.push((start + long * at as f64 / LAST as f64, f.my, held));
            }
            start += long;
        }
        let end = |i: usize, on: bool| -> f64 {
            // At a hold the way goes on into its own bar alone.
            if all[i].2 && (i % PLACES == LAST) == on {
                return all[i].0;
            }
            let mut j = i;
            loop {
                let next = if on { j + 1 } else { j.wrapping_sub(1) };
                let (s, m, _) = all[j];
                let Some(&(t, n, held)) = all.get(next) else {
                    return s;
                };
                if n >= 0.0 {
                    return s + (t - s) * m / (m - n);
                }
                if held {
                    return t;
                }
                j = next;
            }
        };
        let of = |i: usize| {
            let hogs = all[i].1 < 0.0;
            if hogs {
                end(i, true) - end(i, false)
            } else {
                0.0
            }
        };
        (0..x.bars.len())
            .map(|k| std::array::from_fn(|at| of(k * PLACES + at)))
            .collect()
    }

    /// How long the level cut of a member `p` is where it lies on something at its joint `k`,
    /// and how steep it is there; nothing where it is not cut.
    fn cut(
        &self,
        ways: &[Way],
        p: &Profile,
        now: &Sections,
        n: usize,
        k: usize,
    ) -> Option<(f64, f64)> {
        if self.stuff.kind == RafterKind::Steel {
            return None;
        }
        let x = &self.net.sticks[n];
        let faces = &self.shape.faces;
        let side = |k: PartKind| now.get(&k).map_or(100.0, |p| p.side);
        let (wide, tan) = match (x.kind, x.stops[k]) {
            (PartKind::Hip | PartKind::Valley, Stop::Plate) => {
                (super::lay::HIP_SEAT_MM, along_hip(faces[0].tan_at(0.0)))
            }
            (PartKind::Rafter | PartKind::Edge | PartKind::Jack, stop) => {
                let tan = faces[x.face?].tan_at(x.at[k] - 1.0);
                match stop {
                    Stop::Plate | Stop::Beam => (rules().timber.plate_wide_mm, tan),
                    // No longer than it has to be: a deep cut takes the strength of a rafter
                    // right where it bends the most.
                    Stop::Purlin => {
                        let need = |w: &Way| w.seat.max(seat_for(w.on_purlins, p.side));
                        let need = ways.iter().map(need).fold(0.0, f64::max);
                        (side(PartKind::Purlin).min(need), tan)
                    }
                    // On a beam under the ridge it has half of that.
                    Stop::Top
                        if x.kind != PartKind::Jack
                            && self.net.ridge_stands()
                            && !self.shape.hipped() =>
                    {
                        (side(PartKind::Ridge) / 2.0, tan)
                    }
                    _ => return None,
                }
            }
            _ => return None,
        };
        Some((seat(p.high, wide, tan), notch(p.high, wide, tan)))
    }

    /// What every section of `all` of a kind would need for the forces of `ways`, solved with
    /// `now`: the sag changes with the stiffness, the forces hardly.
    fn needs(&self, ways: &[Way], kind: PartKind, now: &Sections, all: &[Profile]) -> Vec<Need> {
        let mut out = vec![(0.0f64, Why::Least); all.len()];
        for (n, x) in self.net.sticks.iter().enumerate() {
            if own_kind(x.kind) == kind {
                self.needs_of(ways, n, now[&kind].iy, now, all, &mut out);
            }
        }
        out
    }

    /// Whether the section `p` is enough for every member of a kind under the forces of `ways`,
    /// solved with `now`. The one it was too weak for the last time is looked at first.
    fn does(
        &self,
        ways: &[Way],
        kind: PartKind,
        now: &Sections,
        p: &Profile,
        first: &Cell<usize>,
    ) -> bool {
        let sticks = &self.net.sticks;
        let weak = |n: &usize| {
            let mut out = [(0.0, Why::Least)];
            let one = std::slice::from_ref(p);
            self.needs_of(ways, *n, now[&kind].iy, now, one, &mut out);
            out[0].0 > FULL
        };
        let own = |n: &usize| own_kind(sticks[*n].kind) == kind;
        let found = std::iter::once(first.get())
            .chain(0..sticks.len())
            .filter(own)
            .find(weak);
        if let Some(n) = found {
            first.set(n);
        }
        found.is_none()
    }

    /// The same of one member, solved with a section as stiff as `stiff`.
    fn needs_of(
        &self,
        ways: &[Way],
        n: usize,
        stiff: f64,
        now: &Sections,
        all: &[Profile],
        out: &mut [Need],
    ) {
        let mut worst = |i: usize, u: f64, why: Why| {
            if u > out[i].0 {
                out[i] = (u, why);
            }
        };
        let x = &self.net.sticks[n];
        let post = x.kind == PartKind::Post;
        let seat = self.seat(now);
        // The upper corner of a beam under a post is cut off over the wall.
        let beam_ends = (x.kind == PartKind::Girder)
            .then(|| super::lay::Lay::of(self.shape, now, 0.0, self.stuff.kind, 0.0));
        let over_beam = |p: &Profile, k: usize| {
            let (Some(lay), true) = (&beam_ends, k == 0 || k + 1 == x.nodes.len()) else {
                return 0.0;
            };
            let j = self.net.joints[x.nodes[k]];
            if !self.shape.on_wall([j[0], j[1]]) {
                return 0.0;
            }
            lay.over_beam(self.shape.faces[0].tan_at(-1.0), p).1
        };
        // Where its head is too small, a steel plate on it goes along what it bears.
        let cap = rules().cap();
        let slender = rules().slender(self.stuff.kind, x.kind);
        let long: f64 = x.bars.iter().map(|b| self.net.length(*b)).sum();
        let beam = |k: usize| {
            let level = matches!(x.kind, PartKind::Purlin | PartKind::Ridge);
            level && (x.stops[k] == Stop::Post || x.stops[k + 1] == Stop::Post)
        };
        // The tops of the rafters right beyond a purlin of timber are only pinned to the ridge:
        // what they take there comes down on it where the pins give way.
        const PINNED: f64 = 1.3;
        // One that sags leaves a part of its load to what is beside it, as long as the rafters
        // over it are as stiff as here: a tenth more than that it bears too.
        const SAGS: f64 = 1.1;
        let by_ridge = |f: &super::shape::Face| {
            let mid = (x.at[0] + x.at[x.at.len() - 1]) / 2.0;
            f.top(mid) - x.s < rules().layout.lever_mm
        };
        let face = x.face.map(|f| &self.shape.faces[f]);
        let purlin = x.kind == PartKind::Purlin && self.stuff.kind == RafterKind::Timber;
        let more = match purlin {
            true if face.is_some_and(by_ridge) => PINNED,
            true => SAGS,
            false => 1.0,
        };
        for way in ways {
            for sum in &self.cases.sums {
                if sum.sag {
                    if !post {
                        let part = self.sags(way, sum, n);
                        // Timber gives way in time.
                        let soft = match (self.stuff.kind, sum.lasts) {
                            (RafterKind::Timber, Lasts::Always) => 0.75,
                            (RafterKind::Timber, _) => 0.9,
                            _ => 1.0,
                        };
                        for (i, p) in all.iter().enumerate() {
                            worst(i, part * stiff / p.iy / soft, Why::Sag);
                        }
                    }
                    continue;
                }
                let read = |bar: &usize| std::array::from_fn(|at| self.force(way, sum, *bar, at));
                let forces: Vec<[Force; PLACES]> = x.bars.iter().map(read).collect();
                let pressed = self.pressed(n, &forces);
                for (k, &bar) in x.bars.iter().enumerate() {
                    let free = self.free(n, k);
                    for at in 0..PLACES {
                        let f = forces[k][at];
                        let free = Free {
                            below: pressed[k][at],
                            ..free
                        };
                        let end = match at {
                            0 => Some(k),
                            a if a == PLACES - 1 => Some(k + 1),
                            _ => None,
                        };
                        for (i, p) in all.iter().enumerate() {
                            let (u, why) = if post {
                                let head = p.high.max(cap);
                                let crush = self.stuff.crush(-f.n, head * seat, sum.lasts);
                                worst(i, crush, Why::Crush);
                                self.stuff.post(p, -f.n, sum.lasts, long, slender)
                            } else {
                                let cut = end.and_then(|k| self.cut(ways, p, now, n, k));
                                let cut = cut.map_or(0.0, |c| c.1);
                                let cut = end.map_or(cut, |k| cut.max(over_beam(p, k)));
                                if cut > p.high / 2.0 {
                                    // Too little of it is left there.
                                    worst(i, f64::INFINITY, Why::Shear);
                                    continue;
                                }
                                // What lies on a beam right beside its post goes straight
                                // into that.
                                let v = if self.net.length(bar) < p.high && beam(k) {
                                    0.0
                                } else {
                                    f.v
                                };
                                let f = Force { v, ..f };
                                let (u, why) = self.stuff.used(p, &f, sum.lasts, &free, cut);
                                (u * more, why)
                            };
                            worst(i, u, why);
                        }
                    }
                }
            }
            if matches!(x.kind, PartKind::Rafter | PartKind::Edge | PartKind::Jack) {
                self.men(way, n, all, &mut worst);
            }
        }
        self.on_seats(ways, n, now, all, &mut worst);
        // Where a post bears it, its wood is pressed by the head of that, or by the plate on it.
        let bears = |k: &usize| !post && x.stops[*k] == Stop::Post;
        for k in (0..x.stops.len()).filter(bears) {
            for way in ways {
                for sum in self.cases.sums.iter().filter(|s| !s.sag && !s.lifts) {
                    let down = self.step_of(way, sum, n, k);
                    for (i, p) in all.iter().enumerate() {
                        let long = self.cut(ways, p, now, n, k).map_or(cap, |c| c.0.min(cap));
                        let crush = self.stuff.crush(down, p.side * long, sum.lasts);
                        worst(i, crush, Why::Crush);
                    }
                }
            }
        }
    }

    /// How wide the narrowest of the members is that posts bear.
    pub fn seat(&self, now: &Sections) -> f64 {
        let on = [
            PartKind::Purlin,
            PartKind::Hip,
            PartKind::Valley,
            PartKind::Ridge,
        ];
        let borne = |k: &PartKind| {
            let of = |x: &Stick| x.kind == *k && x.stops.contains(&Stop::Post);
            self.net.sticks.iter().any(of)
        };
        on.iter()
            .filter(|k| borne(k))
            .filter_map(|k| now.get(k))
            .map(|p| p.side)
            .fold(f64::MAX, f64::min)
    }

    /// How much of its strength the member `n` needs in the frame `s`.
    pub fn used(&self, s: &Stands, n: usize) -> Need {
        let p = self.of(s, n);
        let mut out = [(0.0, Why::Least)];
        let one = std::slice::from_ref(&p);
        self.needs_of(&s.ways, n, p.iy, &s.sections, one, &mut out);
        out[0]
    }

    /// A man with his tools on one rafter, at the worst place between two supports and on the
    /// eaves, over the weight of the roof (SP 20, 8.3).
    fn men(&self, way: &Way, n: usize, all: &[Profile], worst: &mut impl FnMut(usize, f64, Why)) {
        let l = &rules().loads;
        let x = &self.net.sticks[n];
        let man = l.man_kn * l.man_gamma * 1000.0;
        let dead = &self.cases.sums[0];
        let mut from = None;
        let mut run = 0.0;
        for (k, &bar) in x.bars.iter().enumerate() {
            let long = self.net.length(bar);
            let flat = {
                let [a, b] = self.net.bars[bar].0.map(|j| self.net.joints[j]);
                let d = [b[0] - a[0], b[1] - a[1]];
                (d[0] * d[0] + d[1] * d[1]).sqrt() / long
            };
            if x.stops[k].holds() {
                from = Some(run);
            }
            let f = self.force(way, dead, bar, PLACES / 2);
            let mut free = self.free(n, k);
            let my = match from {
                // On the eaves, at their very end.
                None => {
                    free.below = run + long;
                    -(man * flat * (run + long))
                }
                Some(a) => {
                    let mid = run + long / 2.0 - a;
                    man * flat * mid * (free.up - mid).max(0.0) / free.up
                }
            };
            let g = Force {
                my: f.my + my,
                v: f.v.abs() + man * flat,
                ..f
            };
            for (i, p) in all.iter().enumerate() {
                let (u, why) = self.stuff.used(p, &g, Lasts::Short, &free, 0.0);
                worst(i, u, why);
            }
            run += long;
        }
    }

    /// Where a timber rafter lies on something by a level cut: the wood pressed across its
    /// grain, and at its ends the shear by the whole section.
    fn on_seats(
        &self,
        ways: &[Way],
        n: usize,
        now: &Sections,
        all: &[Profile],
        worst: &mut impl FnMut(usize, f64, Why),
    ) {
        let x = &self.net.sticks[n];
        if self.stuff.kind == RafterKind::Steel || x.face.is_none() || x.kind == PartKind::Purlin {
            return;
        }
        let t = &rules().timber;
        for (k, stop) in x.stops.iter().enumerate() {
            let top = *stop == Stop::Top;
            for way in ways {
                for sum in self.cases.sums.iter().filter(|s| !s.sag && !s.lifts) {
                    let beside = self.beside(way, sum, n, k);
                    let cut = beside[0].abs().max(beside[1].abs());
                    let down = if top {
                        cut
                    } else {
                        self.bears(way, sum, x.nodes[k], n, k)
                    };
                    let share = self.stuff.share(sum.lasts);
                    for (i, p) in all.iter().enumerate() {
                        let Some((long, _)) = self.cut(ways, p, now, n, k) else {
                            continue;
                        };
                        let crush = down / (p.side * long) / (t.crush_across_mpa * share);
                        worst(i, crush, Why::Crush);
                        if top || *stop == Stop::Plate {
                            worst(i, cut / (p.side * p.high) / t.notch_mpa, Why::Shear);
                        }
                    }
                }
            }
        }
    }

    /// What a member brings down at one of its joints: the step of its shear there, and at the
    /// concrete the support itself.
    fn bears(&self, way: &Way, sum: &Sum, joint: usize, n: usize, k: usize) -> f64 {
        let x = &self.net.sticks[n];
        if matches!(x.stops[k], Stop::Plate | Stop::Beam) {
            let r = add(&sum.parts, |c| way.feet[c][joint]);
            return r[2].max(0.0);
        }
        self.step_of(way, sum, n, k).max(0.0)
    }

    /// The forces of a combination at a place of a bar; a moment that sags is above zero.
    pub fn force_at(&self, s: &Stands, way: usize, sum: &Sum, bar: usize, at: usize) -> Force {
        self.force(&s.ways[way], sum, bar, at)
    }

    /// The same between two of the places, under what lies evenly on the bar there.
    pub fn force_between(&self, s: &Stands, way: usize, sum: &Sum, x: &Splice) -> Force {
        let [a, b] = [0, 1].map(|k| self.force_at(s, way, sum, x.bar, x.place + k));
        let mid = |a: f64, b: f64| a + (b - a) * x.part;
        let long = self.net.length(x.bar) / (PLACES - 1) as f64;
        let sag = (a.v - b.v) * long * x.part * (1.0 - x.part) / 2.0;
        Force {
            n: mid(a.n, b.n),
            v: mid(a.v, b.v),
            my: mid(a.my, b.my) + sag,
            mz: mid(a.mz, b.mz),
        }
    }

    fn force(&self, way: &Way, sum: &Sum, bar: usize, at: usize) -> Force {
        let v = add(&sum.parts, |c| way.forces[c][bar][at].parts());
        Force {
            n: v[0],
            v: v[2],
            my: v[4],
            mz: v[5],
        }
    }

    /// How much of the sag allowed a member has: between its supports, and at its free ends.
    fn sags(&self, way: &Way, sum: &Sum, n: usize) -> f64 {
        let x = &self.net.sticks[n];
        let z = |i: usize| add(&sum.parts, |c| way.shifts[c][x.nodes[i]])[2];
        let mut place = vec![0.0];
        for b in &x.bars {
            place.push(place[place.len() - 1] + self.net.length(*b));
        }
        let holds = |i: usize| x.stops[i].holds();
        let mut stops: Vec<usize> = (0..x.nodes.len()).filter(|i| holds(*i)).collect();
        // Leaning on another at its top it hangs between the two.
        let last = x.nodes.len() - 1;
        if stops.len() < 2 && x.stops[last] == Stop::Top {
            stops.push(last);
        }
        let mut most = 0.0f64;
        for w in stops.windows(2) {
            let (a, b) = (w[0], w[1]);
            let l = place[b] - place[a];
            for i in a + 1..b {
                let k = (place[i] - place[a]) / l;
                let chord = z(a) + (z(b) - z(a)) * k;
                most = most.max((z(i) - chord).abs() / rules().sag(l));
            }
        }
        // Its free end from the line through its first two supports: how far those have gone
        // themselves is not its own sag.
        if let ([a, b, ..], true) = (&stops[..], x.kind != PartKind::Ridge) {
            let (a, b) = (*a, *b);
            if a > 0 {
                let out = place[a] - place[0];
                let line = z(a) - (z(b) - z(a)) * out / (place[b] - place[a]);
                most = most.max((z(0) - line).abs() / rules().sag((2.0 * out).max(1_000.0)));
            }
        }
        most
    }

    /// The cheapest sections that carry the roof, none smaller than `floor` says, by their
    /// places in the lists; the kind of member none of which does. The search begins with those
    /// of `from`, else in the middle of the lists. `alike`: the short rafters have as many boards
    /// as the section has.
    pub fn size(
        &self,
        floor: &BTreeMap<PartKind, usize>,
        from: Option<&Sections>,
        alike: bool,
    ) -> Result<Stands, PartKind> {
        let r = rules();
        let there: Vec<PartKind> = KINDS
            .into_iter()
            .filter(|k| self.net.sticks.iter().any(|x| own_kind(x.kind) == *k))
            .collect();
        let of = |k: PartKind| match (k, self.shape.at_ridge.on) {
            // The plate on the concrete is as high as it has to be, whatever lies on it.
            (PartKind::Ridge, Some(_)) => vec![r.plate(100.0)],
            _ => r.sections(self.stuff.kind, k),
        };
        let lists: BTreeMap<PartKind, Vec<Profile>> = there.iter().map(|k| (*k, of(*k))).collect();
        let floor: BTreeMap<PartKind, usize> = there
            .iter()
            .map(|k| (*k, floor.get(k).copied().unwrap_or(0)))
            .collect();
        let start = |k: &PartKind| -> usize {
            let own = from.and_then(|s| s.get(k));
            let own = own.and_then(|p| lists[k].iter().position(|o| o.made == p.made));
            own.unwrap_or(lists[k].len() / 2)
        };
        let mut at: BTreeMap<PartKind, usize> =
            there.iter().map(|k| (*k, floor[k].max(start(k)))).collect();
        let mut least = floor.clone();
        let heavy = vec![false; self.net.sticks.len()];
        let first: BTreeMap<PartKind, Cell<usize>> =
            there.iter().map(|k| (*k, Cell::default())).collect();
        let mut weak = None;
        for round in 0..ROUNDS {
            let now: Sections = at.iter().map(|(k, i)| (*k, lists[k][*i].clone())).collect();
            let ways = self.solve(&now, &heavy).ok_or(PartKind::Rafter)?;
            let mut next = BTreeMap::new();
            // What none is enough for now may be once the others have changed: a post under a
            // wider purlin.
            weak = None;
            let known: RefCell<BTreeMap<(PartKind, usize), bool>> = RefCell::default();
            let does = |k: PartKind, i: usize| {
                let find = || self.does(&ways, k, &now, &lists[&k][i], &first[&k]);
                *known.borrow_mut().entry((k, i)).or_insert_with(find)
            };
            for k in &there {
                let all = lists[k].len();
                let fits = (least[k]..all).find(|i| does(*k, *i));
                if fits.is_none() {
                    weak = weak.or(Some(*k));
                }
                next.insert(*k, fits.unwrap_or(all - 1));
            }
            // The battens lie on all rafters: those at the ends of a gable are as high as the
            // others, or all of them higher.
            if let Some(&e) = next.get(&PartKind::Edge) {
                let (own, all) = (&lists[&PartKind::Edge], &lists[&PartKind::Rafter]);
                let a = next[&PartKind::Rafter];
                let alike = |a: usize| {
                    let fits = |i: &usize| own[*i].high == all[a].high && does(PartKind::Edge, *i);
                    let e = (e..own.len())
                        .find(fits)
                        .filter(|_| does(PartKind::Rafter, a))?;
                    Some((a, e))
                };
                if let Some((a, e)) = (a..all.len()).find_map(alike) {
                    next.insert(PartKind::Rafter, a);
                    next.insert(PartKind::Edge, e);
                } else {
                    weak = weak.or(Some(PartKind::Edge));
                }
            }
            // A hip is no lower than the rafters that end on it, a valley than what is cut there of
            // those that hang on it.
            for k in [PartKind::Hip, PartKind::Valley] {
                if let (Some(h), Some(a)) = (next.get(&k), next.get(&PartKind::Rafter)) {
                    let high = self.cut_end(k, lists[&PartKind::Rafter][*a].high);
                    let fits = (*h..lists[&k].len())
                        .find(|i| lists[&k][*i].high >= high)
                        .ok_or(k)?;
                    next.insert(k, fits);
                }
            }
            if next == at {
                if let Some(k) = weak {
                    return Err(k);
                }
                let stands = Stands {
                    sections: now,
                    light: heavy,
                    ways,
                };
                return Ok(self.lighten(self.shrink(stands, &lists, at, &floor), alike));
            }
            // Going round in a circle it only grows.
            if round >= 3 {
                for k in &there {
                    let grown = at[k].max(next[k]);
                    least.insert(*k, grown);
                    next.insert(*k, grown);
                }
            }
            at = next;
        }
        Err(weak.unwrap_or(PartKind::Rafter))
    }

    /// How high a hip or a valley is at the least that rafters `high` end on.
    fn cut_end(&self, k: PartKind, high: f64) -> f64 {
        if k != PartKind::Valley {
            return high;
        }
        // Their ends are cut upright; the valley goes up less steeply than they do.
        let steep = |tan: f64| (1.0 + tan * tan).sqrt();
        let tan = self.shape.faces[0].tan;
        high * steep(tan) / steep(along_hip(tan)) - 1.0
    }

    /// The same with smaller sections where they do: what grew while others were too weak.
    fn shrink(
        &self,
        mut s: Stands,
        lists: &BTreeMap<PartKind, Vec<Profile>>,
        mut at: BTreeMap<PartKind, usize>,
        floor: &BTreeMap<PartKind, usize>,
    ) -> Stands {
        // The largest ones first: the kind, and the next smaller section of it.
        let kinds: Vec<PartKind> = at.keys().copied().collect();
        for k in kinds {
            while at[&k] > floor[&k] {
                let mut less = at.clone();
                less.insert(k, at[&k] - 1);
                let now: Sections = less
                    .iter()
                    .map(|(k, i)| (*k, lists[k][*i].clone()))
                    .collect();
                let high = now[&PartKind::Rafter].high;
                let low = |k: PartKind| now.get(&k).is_some_and(|p| p.high < self.cut_end(k, high));
                let edge = now.get(&PartKind::Edge).map_or(high, |p| p.high);
                if low(PartKind::Hip) || low(PartKind::Valley) || edge != high {
                    break;
                }
                // Under the forces of now it lacks so much that no other frame makes up for it.
                const LACKS: f64 = 1.3;
                let one = std::slice::from_ref(&now[&k]);
                if self.needs(&s.ways, k, &s.sections, one)[0].0 > LACKS {
                    break;
                }
                let Some(ways) = self.solve(&now, &s.light) else {
                    break;
                };
                let holds = |k: &PartKind| {
                    let one = std::slice::from_ref(&now[k]);
                    self.needs(&ways, *k, &now, one)[0].0 <= FULL
                };
                if ways.len() < s.ways.len() || !less.keys().all(holds) {
                    break;
                }
                at = less;
                (s.sections, s.ways) = (now, ways);
            }
        }
        s
    }

    /// The kind of a member that others lean on and that would be too weak if it did not give
    /// under them: a purlin, a hip or a ridge as one reckons it by hand, a beam under all that
    /// the rafters over it bring down. In the frame they take a part of that on themselves. With
    /// the place in the list of the first larger section that holds it, if any does.
    pub fn leaned_on(&self, s: &Stands) -> Option<(PartKind, Option<usize>)> {
        /// As good as rigid beside a rafter.
        const STIFF: f64 = 100.0;
        let on = [
            PartKind::Purlin,
            PartKind::Hip,
            PartKind::Valley,
            PartKind::Ridge,
            PartKind::Girder,
        ];
        let ridge = self.net.ridge_stands();
        // Rafters that bend at the eaves hang between the wall and what carries them at the ridge,
        // and pull at both; as beams they hold without that.
        let bent = self.shape.faces.iter().any(|f| f.band.is_some());
        if self.shape.leans() && (ridge || self.leans()) && bent {
            let way = [self.solve_way(&s.sections, &s.light, Feet::Slide)?];
            for k in [PartKind::Rafter, PartKind::Edge] {
                if s.sections.contains_key(&k) {
                    if let Some(next) = self.next_for(&way, k, s, &s.sections) {
                        return Some((k, next));
                    }
                }
            }
        }
        let own: Vec<PartKind> = on
            .into_iter()
            .filter(|k| s.sections.contains_key(k) && (*k != PartKind::Ridge || ridge))
            .collect();
        if own.is_empty() {
            return None;
        }
        let mut stiff = s.sections.clone();
        for k in &own {
            if let Some(p) = stiff.get_mut(k) {
                p.iy *= STIFF;
            }
        }
        let ways = self.solve(&stiff, &s.light)?;
        own.into_iter()
            .find_map(|k| Some((k, self.next_for(&ways, k, s, &stiff)?)))
    }

    /// Whether the section of a kind is too weak for the forces of `ways`, solved with `now`; and
    /// the place in its list of the next one that is not.
    fn next_for(
        &self,
        ways: &[Way],
        k: PartKind,
        s: &Stands,
        now: &Sections,
    ) -> Option<Option<usize>> {
        let all = rules().sections(self.stuff.kind, k);
        let own = &s.sections[&k];
        let weak = |(used, why): Need| used > 1.0 && why != Why::Sag;
        if !weak(self.needs(ways, k, now, std::slice::from_ref(own))[0]) {
            return None;
        }
        let at = all.iter().position(|p| p.made == own.made).unwrap_or(0);
        let needs = self.needs(ways, k, now, &all);
        Some((at + 1..all.len()).find(|i| !weak(needs[*i])))
    }

    /// Whether of every two rafters that meet at the ridge one at the least rests on something
    /// inside the house, and so carries the other.
    fn leans(&self) -> bool {
        let full = |x: &&Stick| matches!(x.kind, PartKind::Rafter | PartKind::Edge);
        let mut by: BTreeMap<i64, bool> = BTreeMap::new();
        for x in self.net.sticks.iter().filter(full) {
            let rests = x.stops.iter().filter(|s| s.holds()).count() > 1;
            *by.entry(x.s.round() as i64).or_default() |= rests;
        }
        by.values().all(|v| *v)
    }

    /// How far the foot of a rafter or of a hip that gives way is shifted at the most, mm.
    pub fn shifts(&self, s: &Stands) -> f64 {
        let way = &s.ways[s.gives()];
        let feet: Vec<usize> = self.net.giving().collect();
        let mut most = 0.0f64;
        for sum in self.cases.sums.iter().filter(|x| !x.sag) {
            for &j in &feet {
                let [x, y, _] = add(&sum.parts, |c| {
                    let v = way.shifts[c][j];
                    [v[0], v[1], v[2]]
                });
                most = most.max((x * x + y * y).sqrt());
            }
        }
        most
    }

    /// Whether every member of the frame does.
    fn holds(&self, s: &Stands) -> bool {
        (0..self.net.sticks.len()).all(|n| self.used(s, n).0 <= 1.0)
    }

    /// The same with one board where two are not needed: a few long rafters make the section,
    /// most of them have enough with half of it. The short ones stay as they are where they have
    /// to be `alike`.
    fn lighten(&self, s: Stands, alike: bool) -> Stands {
        /// So much of its strength one board may use: as a beam on its supports alone, that push
        /// back at neither of its ends, it needs more than in the frame.
        const ALONE: f64 = 0.85;
        let two = &s.sections[&PartKind::Rafter];
        if self.stuff.kind == RafterKind::Steel || two.made.n < 2 {
            return s;
        }
        let one = two.one();
        let own = |n: usize| {
            let x = &self.net.sticks[n];
            let whole = x.eased || alike && x.kind == PartKind::Jack;
            own_kind(x.kind) == PartKind::Rafter && !whole
        };
        let enough = |s: &Stands, n: usize, stiff: f64| {
            let mut out = [(0.0, Why::Least)];
            let all = std::slice::from_ref(&one);
            self.needs_of(&s.ways, n, stiff, &s.sections, all, &mut out);
            out[0].0 <= ALONE
        };
        let mut light: Vec<bool> = (0..s.light.len())
            .map(|n| own(n) && enough(&s, n, two.iy))
            .collect();
        // Those that go up to the ridge meet there: they are all alike, from the eaves or from a
        // valley.
        let level = |light: &mut Vec<bool>| {
            let full = |n: &usize| {
                let x = &self.net.sticks[*n];
                let to_ridge = |i: usize| self.shape.faces[i].is_level(x.s);
                let hung = x.stops.first() == Some(&Stop::Hung);
                x.kind == PartKind::Rafter || hung && x.face.is_some_and(to_ridge)
            };
            let all: Vec<usize> = (0..light.len()).filter(full).collect();
            let some = all.iter().any(|n| light[*n]);
            let every = all.iter().all(|n| light[*n]);
            all.iter().for_each(|n| light[*n] = every);
            some && !every
        };
        level(&mut light);
        for _ in 0..ROUNDS {
            if !light.contains(&true) {
                break;
            }
            let Some(ways) = self.solve(&s.sections, &light) else {
                break;
            };
            let next = Stands {
                sections: s.sections.clone(),
                light: light.clone(),
                ways,
            };
            if next.ways.len() == s.ways.len() && self.holds(&next) {
                return next;
            }
            // Those that lose by it get their second board back, and the ones beside them.
            let mut again = false;
            for (n, l) in light.iter_mut().enumerate() {
                if *l && !enough(&next, n, one.iy) {
                    *l = false;
                    again = true;
                }
            }
            if !(again | level(&mut light)) {
                break;
            }
        }
        s
    }

    /// What it costs, by `data/rafters.json`.
    pub fn price(&self, s: &Stands) -> f64 {
        let p = &rules().price;
        let mut sum = 0.0;
        for (n, x) in self.net.sticks.iter().enumerate() {
            let long: f64 = x.bars.iter().map(|b| self.net.length(*b)).sum();
            let a = self.of(s, n).area * long * 1e-9;
            let glued = s.sections[&own_kind(x.kind)].made.name.is_some();
            sum += match self.stuff.kind {
                RafterKind::Timber if glued => a * p.glued_m3,
                RafterKind::Timber => a * p.timber_m3,
                RafterKind::Steel => a * self.stuff.density() * p.steel_kg / 20.0,
            };
            if x.kind == PartKind::Post {
                sum += p.post;
            }
            sum += long / 1000.0 * p.line_m / 10.0;
        }
        sum
    }

    /// The combinations of design loads, for each way the roof is held.
    pub fn sums<'a>(&'a self, s: &'a Stands) -> impl Iterator<Item = (usize, &'a Sum)> + 'a {
        let strong = || self.cases.sums.iter().filter(|x| !x.sag);
        (0..s.ways.len()).flat_map(move |w| strong().map(move |x| (w, x)))
    }

    fn step_of(&self, way: &Way, sum: &Sum, n: usize, k: usize) -> f64 {
        let [before, after] = self.beside(way, sum, n, k);
        after - before
    }

    /// The shear of the member `n` on both sides of its joint `k`.
    fn beside(&self, way: &Way, sum: &Sum, n: usize, k: usize) -> [f64; 2] {
        let x = &self.net.sticks[n];
        let v = |bar: usize, at: usize| self.force(way, sum, bar, at).v;
        let before = if k > 0 {
            v(x.bars[k - 1], PLACES - 1)
        } else {
            0.0
        };
        let after = if k < x.bars.len() {
            v(x.bars[k], 0)
        } else {
            0.0
        };
        [before, after]
    }

    /// The force of a support on the joint `j`, N: along X, Y and Z.
    pub fn foot(&self, s: &Stands, way: usize, sum: &Sum, j: usize) -> [f64; 6] {
        add(&sum.parts, |c| s.ways[way].feet[c][j])
    }

    /// What the concrete gives the joint `j` under the case number `case` alone, N along X, Y and Z:
    /// where the feet give way.
    pub fn held(&self, s: &Stands, case: usize, j: usize) -> [f64; 3] {
        let [x, y, z, ..] = s.ways[s.gives()].feet[case][j];
        [x, y, z]
    }

    /// The characteristic weight on a joint of the concrete, and the most with snow or men, kN.
    pub fn stands_on(&self, s: &Stands, j: usize) -> (f64, f64) {
        let way = &s.ways[s.gives()];
        let of = |parts: &[(usize, f64)]| add(parts, |c| way.feet[c][j])[2] / 1000.0;
        let weight = of(&[(OWN, 1.0), (HEAVY, 1.0)]);
        let snows = self.cases.sums.iter().filter(|x| x.sag).map(|x| &x.parts);
        let most = snows.map(|p| of(p)).fold(weight, f64::max);
        let men = of(&[(OWN, 1.0), (HEAVY, 1.0), (REPAIR, 1.0)]);
        (weight, most.max(men))
    }
}
