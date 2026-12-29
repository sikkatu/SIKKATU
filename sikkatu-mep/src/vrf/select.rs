// SPDX-License-Identifier: AGPL-3.0-or-later
//! The ways to cool a house (PR 8.5). Every room gets the smallest unit that is enough for its
//! worst hour and has a place there; the units of a system hang on boxes and on the smallest
//! outdoor unit that is enough for the worst hour of the whole house with the pipes as long as
//! they are. That is done with the units out of sight and with those on the walls, with one system
//! and with one for every storey, and the best of all that come out are kept, each with what the
//! user has to know of it.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::json;
use sikkatu_model::cooling::{CoolingLoads, RoomLoad};
use sikkatu_model::mep::{basis, Chosen, ChosenSystem, UnitForm};
use sikkatu_model::vrf::{
    Airs as Told, BoxAt, Candidate, Look, Note, OfLoads, OutdoorSet, Place, Refused, Scores, Split,
    Stands, UnitAt, VrfChoice, VrfSystem,
};
use sikkatu_model::{Code, Deg, Issue, Project, Real, Severity, SpcId, Xyz};
use sikkatu_vendor::pack::Pack;

use super::boxes::{across, share, spot, Group};
use super::hang::{hang, turn, Hung, NoPlace};
use super::indoor::{strong, Airs, Need, Strong, Unit};
use super::outdoor::{Fits, Module, Unfit, Wanted};
use super::papers::{families, Family, Limits, NoPapers};
use super::rooms::{House, Inner, Rect, P2};
use super::rules::{idu_rules, odu_rules, placement};
use super::tables::Inside;
use super::yard::{Free, Yard};

/// So many candidates are kept at most.
pub const CANDIDATES: usize = 3;
/// Units may be taken stronger than their rooms need, so that the outdoor one can run at all, but
/// not over so many times the need.
const RAISED: f64 = 2.0;
/// The air outside where nobody has told the climate: that of the rating of the machines, °C.
const RATED_C: f64 = 35.0;

/// What a choice is made by beside the house and the papers.
#[derive(Clone, Copy, Debug)]
pub struct By<'a> {
    pub loads: &'a CoolingLoads,
    pub run: &'a str,
    /// The loads are of another house, or a guess, or by what nobody has said.
    pub preliminary: bool,
    pub pressure_pa: f64,
    /// The way of the pipes to the farthest unit, m, as if straight, and how high the outdoor unit
    /// stands over the units, where that is known; else it is reckoned from the places.
    pub pipes: Option<[f64; 2]>,
    /// How the rooms are to be shared out, where the user has said it.
    pub split: Option<Split>,
    pub variants: usize,
}

/// Why there is nothing to choose from.
#[derive(Clone, Debug, PartialEq)]
pub enum NoChoice {
    /// No room needs cooling.
    NoLoad,
    Papers(NoPapers),
    /// Nothing that was tried can be built; the findings are those of the rooms no unit is for.
    None(Vec<Refused>, Vec<Issue>),
    /// What the house is made from cannot be told.
    Basis(String),
}

/// A room and the units it gets.
struct InRoom<'a> {
    inner: &'a Inner<'a>,
    load: &'a RoomLoad,
    airs: Airs,
    unit: &'a Unit,
    n: u32,
    gives_w: [i64; 2],
    hung: Vec<Hung>,
}

impl InRoom<'_> {
    fn need(&self) -> f64 {
        self.load.load.total_w as f64 / f64::from(self.n)
    }

    /// How much more one of its units gives than the room needs of it.
    fn over(&self) -> f64 {
        self.gives_w[0] as f64 / self.need().max(1.0)
    }

    fn index(&self) -> f64 {
        self.unit.index * f64::from(self.n)
    }

    /// Whether one sleeps in it.
    fn sleeps(&self) -> bool {
        sleeps(self.load)
    }

    /// The middle of its units.
    fn middle(&self) -> P2 {
        let n = self.hung.len().max(1) as f64;
        let of = |i: usize| self.hung.iter().map(|h| h.rect.at[i]).sum::<f64>() / n;
        [of(0), of(1)]
    }
}

fn sleeps(r: &RoomLoad) -> bool {
    idu_rules().room(r.kind).night
}

fn note(what: &str, warns: bool, room: Option<&SpcId>, numbers: &[(&str, f64)]) -> Note {
    Note {
        what: what.to_string(),
        warns,
        room: room.cloned(),
        numbers: numbers
            .iter()
            .map(|(k, v)| (k.to_string(), libm::round(v * 100.0) / 100.0))
            .collect(),
    }
}

/// Which units a room takes, or why it takes none, by the kinds of them.
type ForRoom<'a> = Result<(InRoom<'a>, Vec<Note>), Vec<serde_json::Value>>;

struct Chooser<'a> {
    p: &'a Project,
    h: &'a House<'a>,
    yard: &'a Yard<'a>,
    by: By<'a>,
    house_air: Inside,
    out_c: f64,
}

impl<'a> Chooser<'a> {
    fn airs(&self, room: &RoomLoad) -> Airs {
        Airs {
            inside: Inside::of(room.t_c, self.by.loads.rh_pct, self.by.pressure_pa),
            out_c: self.out_c,
            pressure_pa: self.by.pressure_pa,
        }
    }

    /// The units of a room of such a look.
    fn for_room(&self, f: &'a Family, load: &'a RoomLoad, look: Look) -> Option<ForRoom<'a>> {
        let inner = self.h.room(&load.id)?;
        let rules = idu_rules();
        let of = rules.room(inner.space.kind);
        let said = self.p.mep.inputs.cool_rooms.iter();
        let said = said.clone().find(|c| c.room == load.id);
        let wish = said.and_then(|c| c.unit.as_ref()).map(|u| u.value);
        let mut tiers: Vec<Vec<UnitForm>> = wish.map(|w| vec![w]).into_iter().collect();
        tiers.extend(rules.look(look).iter().cloned());
        let need = Need {
            total_w: load.load.total_w,
            sensible_w: load.load.sensible_w,
        };
        let airs = self.airs(load);
        let mut no_place: BTreeMap<UnitForm, NoPlace> = BTreeMap::new();
        let mut enough: BTreeSet<&str> = BTreeSet::new();
        for tier in &tiers {
            for s in strong(&f.units, of, tier, need, &airs) {
                enough.insert(&s.unit.kind);
                match hang(self.h, inner, s.unit, s.n) {
                    Ok(hung) => {
                        let mut notes = Vec::new();
                        let why = |form: UnitForm| match no_place.get(&form) {
                            Some(NoPlace::Low { would, least }) => {
                                vec![("would", *would as f64), ("least", *least as f64)]
                            }
                            _ => Vec::new(),
                        };
                        if wish.is_some_and(|w| w != s.unit.form) {
                            let numbers = wish.map(why).unwrap_or_default();
                            notes.push(note("wish_unmet", true, Some(&load.id), &numbers));
                        } else if wish.is_none() && !tiers[0].contains(&s.unit.form) {
                            let lows = tiers[0].iter().map(|f| why(*f));
                            let numbers = lows.max_by_key(Vec::len).unwrap_or_default();
                            notes.push(note("other_form", false, Some(&load.id), &numbers));
                        }
                        let own = InRoom {
                            inner,
                            load,
                            airs,
                            unit: s.unit,
                            n: s.n,
                            gives_w: [s.gives_w, s.gives_sensible_w],
                            hung,
                        };
                        return Some(Ok((own, notes)));
                    }
                    Err(e) => {
                        no_place.entry(s.unit.form).or_insert(e);
                    }
                }
            }
        }
        let reason = |kind: &String| {
            let there = f.units.iter().find(|u| &u.kind == kind);
            match there {
                None => json!({"kind": kind, "why": "no-papers"}),
                Some(_) if !enough.contains(kind.as_str()) => json!({"kind": kind, "why": "weak"}),
                Some(u) => match no_place.get(&u.form) {
                    Some(NoPlace::Low { would, least }) => {
                        json!({"kind": kind, "why": "low", "would_mm": would, "least_mm": least})
                    }
                    _ => json!({"kind": kind, "why": "no-wall"}),
                },
            }
        };
        Some(Err(of.kinds.iter().map(reason).collect()))
    }

    /// Takes the next larger unit where that is the least too much, until the indexes come to
    /// `least`. Says whether they do.
    fn raise(&self, f: &'a Family, rooms: &mut [&mut InRoom<'a>], least: f64) -> bool {
        loop {
            let sum: f64 = rooms.iter().map(|r| r.index()).sum();
            if sum >= least - 1e-9 {
                return true;
            }
            let mut best: Option<(f64, usize, Strong<'a>, Vec<Hung>)> = None;
            for (i, r) in rooms.iter().enumerate() {
                let next = f.units.iter().filter(|u| {
                    u.kind == r.unit.kind && u.pack == r.unit.pack && u.index > r.unit.index
                });
                let Some(unit) = next.min_by(|a, b| a.index.total_cmp(&b.index)) else {
                    continue;
                };
                let Some([gives_w, gives_sensible_w]) = unit.gives_w(&r.airs) else {
                    continue;
                };
                let over = gives_w as f64 / r.need().max(1.0);
                if over > RAISED || best.as_ref().is_some_and(|b| b.0 <= over) {
                    continue;
                }
                if let Ok(hung) = hang(self.h, r.inner, unit, r.n) {
                    let s = Strong {
                        unit,
                        n: r.n,
                        gives_w,
                        gives_sensible_w,
                    };
                    best = Some((over, i, s, hung));
                }
            }
            let Some((_, i, s, hung)) = best else {
                return false;
            };
            rooms[i].unit = s.unit;
            rooms[i].gives_w = [s.gives_w, s.gives_sensible_w];
            rooms[i].hung = hung;
        }
    }

    /// The rooms of one system, by their numbers, for every system.
    fn split(&self, rooms: &[InRoom], split: Split) -> Vec<Vec<usize>> {
        let all: Vec<usize> = (0..rooms.len()).collect();
        match split {
            Split::One => vec![all],
            Split::Storeys => {
                let storeys: BTreeSet<usize> = rooms.iter().map(|r| r.inner.storey).collect();
                let of = |s: usize| -> Vec<usize> {
                    let own = all.iter().copied();
                    own.filter(|i| rooms[*i].inner.storey == s).collect()
                };
                storeys.into_iter().map(of).collect()
            }
            Split::Near => {
                // In a line along the house, storey over storey, cut where half of it is.
                let mut order = all;
                let span = |i: usize| {
                    let at = rooms.iter().map(|r| r.middle()[i]);
                    let least = at.clone().fold(f64::INFINITY, f64::min);
                    at.fold(f64::NEG_INFINITY, f64::max) - least
                };
                let axis = usize::from(span(1) > span(0));
                order.sort_by(|a, b| {
                    let at = |i: &usize| rooms[*i].middle()[axis];
                    at(a).total_cmp(&at(b)).then(a.cmp(b))
                });
                let whole: f64 = rooms.iter().map(InRoom::index).sum();
                let mut sum = 0.0;
                let mut cut = order.len();
                for (k, i) in order.iter().enumerate() {
                    sum += rooms[*i].index();
                    if sum >= whole / 2.0 {
                        cut = (k + 1).min(order.len() - 1).max(1);
                        break;
                    }
                }
                let mut two = vec![order[..cut].to_vec(), order[cut..].to_vec()];
                two.iter_mut().for_each(|s| s.sort_unstable());
                two.retain(|s| !s.is_empty());
                two
            }
            Split::Bedrooms => {
                let (one, other): (Vec<usize>, Vec<usize>) =
                    all.into_iter().partition(|i| rooms[*i].sleeps());
                let mut two = vec![one, other];
                two.retain(|s| !s.is_empty());
                two
            }
        }
    }
}

/// The outdoor unit of a system: what it is made up of and where it can stand.
struct Standing<'a> {
    fits: Fits,
    modules: Vec<&'a Module>,
    places: Vec<Place>,
    /// The ground its first place takes from the next system.
    stood: Option<Rect>,
}

/// The pipes of a system before they are laid: from the outdoor unit to its boxes, or to the units
/// where there are none, and from a box to its units; along the walls and straight up, as pipes go.
struct Pipes {
    /// The boxes, or the units themselves: where, mm.
    knots: Vec<[f64; 3]>,
    /// The units of each knot: where, and the pipe of the liquid of each, mm.
    ends: Vec<Vec<([f64; 3], f64)>>,
    boxed: bool,
}

fn way(a: [f64; 3], b: [f64; 3]) -> f64 {
    across([a[0], a[1]], [b[0], b[1]]) + (a[2] - b[2]).abs()
}

impl Pipes {
    /// From an outdoor unit at `from`: the way to the farthest unit as it lies, the same with its
    /// joints as if straight, and how high the outdoor unit stands over the units, m.
    fn far(&self, from: [f64; 3], l: &Limits) -> (f64, f64, f64) {
        let mut far = 0.0f64;
        for (knot, ends) in self.knots.iter().zip(&self.ends) {
            let to = way(from, *knot);
            let last = ends.iter().map(|(q, _)| way(*knot, *q)).fold(0.0, f64::max);
            far = far.max(to + last);
        }
        let joints = self.knots.len().saturating_sub(1) as f64 * l.joint_m;
        let through = if self.boxed { l.through_box_m } else { 0.0 };
        let all = self.ends.iter().flatten().map(|(q, _)| q[2]);
        let (lo, hi) = all.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), z| {
            (lo.min(z), hi.max(z))
        });
        let (over, below) = (from[2] - lo, from[2] - hi);
        let up = if over.abs() >= below.abs() {
            over
        } else {
            below
        };
        (far / 1000.0, far / 1000.0 + joints + through, up / 1000.0)
    }

    /// The pipe of the liquid: the common one, joined to what is nearest, and the one of every
    /// unit with its size, m and mm.
    fn liquid(&self, from: [f64; 3]) -> (f64, Vec<(f64, f64)>) {
        let mut done = vec![from];
        let mut left: Vec<[f64; 3]> = self.knots.clone();
        let mut main = 0.0;
        while !left.is_empty() {
            let near = |q: &[f64; 3]| {
                done.iter()
                    .map(|d| way(*d, *q))
                    .fold(f64::INFINITY, f64::min)
            };
            let next = (0..left.len()).min_by(|a, b| near(&left[*a]).total_cmp(&near(&left[*b])));
            let q = left.remove(next.unwrap_or(0));
            main += near(&q);
            done.push(q);
        }
        let own = self.knots.iter().zip(&self.ends);
        let own = own.flat_map(|(k, ends)| ends.iter().map(|(q, mm)| (way(*k, *q) / 1000.0, *mm)));
        (main / 1000.0, own.collect())
    }
}

fn middle_of(r: &Rect, z: i64) -> [f64; 3] {
    [r.at[0], r.at[1], z as f64]
}

fn stands(r: &Rect, z: i64, front: P2) -> Stands {
    let whole = |v: f64| libm::round(v) as i64;
    Stands {
        pos_mm: Xyz::new(whole(r.at[0]), whole(r.at[1]), z),
        rot_deg: Deg(turn(front)),
    }
}

/// A system that can be built, with what is to be told of it.
type Built = (VrfSystem, Vec<Note>, f64);

impl<'a> Chooser<'a> {
    /// What the rooms of a system need together, W: the worst hour of the house for all of them,
    /// for a part of them the worst hours of each, since that of the part is not told.
    fn load_w(&self, rooms: &[&InRoom], whole: bool) -> i64 {
        match whole {
            true => self.by.loads.house.total_w,
            false => rooms.iter().map(|r| r.load.load.total_w).sum(),
        }
    }

    /// The smallest outdoor unit for a system and where it stands.
    fn outdoor(
        &self,
        f: &'a Family,
        pipes: &Pipes,
        wanted: Wanted,
        taken: &[Rect],
        notes: &mut Vec<Note>,
    ) -> Result<Standing<'a>, Refused2> {
        let none = Limits::unknown();
        let limits = f.limits.as_ref().unwrap_or(&none);
        let from = |at: P2, z: i64| [at[0], at[1], z as f64];
        let far = |at: P2, z: i64| match self.by.pipes {
            Some([equal, up]) => (equal, up),
            None => {
                let (_, equal, up) = pipes.far(from(at, z), limits);
                (equal, up)
            }
        };
        let pad = self
            .p
            .mep
            .inputs
            .plant
            .as_ref()
            .and_then(|x| x.pad.as_ref());
        // From the middle of the house for a beginning.
        let start = pipes.knots.first().copied().unwrap_or_default();
        let (mut equal_m, mut up_m) = far([start[0], start[1]], self.yard.base());
        for _ in 0..3 {
            let now = Wanted {
                equal_m,
                up_m,
                ..wanted
            };
            let fits = f.outdoor.choose(&now).map_err(Refused2::Outdoor)?;
            let Some(modules) = f.outdoor.modules(&fits.set) else {
                return Err(Refused2::Outdoor(Vec::new()));
            };
            let mut told = Vec::new();
            let mut stood: Option<Rect> = None;
            let places: Vec<Place> = match pad {
                Some(pad) => {
                    let (place, small) = self.yard.on_pad(&pad.value, &modules, &f.free, &far);
                    if let Some([w, d]) = small {
                        told.push(note("pad_small", true, None, &[("w_mm", w), ("d_mm", d)]));
                    }
                    vec![place]
                }
                None => {
                    let n = placement().outdoor_places;
                    let mut all = self.yard.places(&modules, &f.free, &far, taken, n);
                    if all.is_empty() {
                        let own = placement().outdoor_mm;
                        let less = Free {
                            front: f.free.front.min(own.front as f64),
                            back: f.free.back.min(own.back as f64),
                            side: f.free.side.min(own.side as f64),
                            ..f.free
                        };
                        all = self.yard.places(&modules, &less, &far, taken, n);
                        let ways = [("back_mm", f.free.back), ("have_mm", less.back)];
                        let what = if all.is_empty() { "no_ground" } else { "tight" };
                        told.push(note(what, true, None, &ways));
                    }
                    stood = all.first().map(|a| a.1);
                    all.into_iter().map(|a| a.0).collect()
                }
            };
            let first = places
                .first()
                .map_or((equal_m, up_m), |p| (p.equal_m, p.up_m));
            let there = Wanted {
                equal_m: first.0,
                up_m: first.1,
                ..wanted
            };
            match f.outdoor.fits(&fits.set, &there) {
                Ok(fits) => {
                    // Other places as far as they do not ask for a larger unit.
                    let ok = |mut p: Place| {
                        let there = Wanted {
                            equal_m: p.equal_m,
                            up_m: p.up_m,
                            ..wanted
                        };
                        let own = f.outdoor.fits(&fits.set, &there).ok()?;
                        p.keeps = libm::round(own.keeps * 1000.0) / 1000.0;
                        p.gives_w = libm::round(own.gives_kw() * 1000.0) as i64;
                        Some(p)
                    };
                    let places = places.into_iter().filter_map(ok).collect();
                    notes.extend(told);
                    return Ok(Standing {
                        fits,
                        modules,
                        places,
                        stood,
                    });
                }
                Err(_) => (equal_m, up_m) = first,
            }
        }
        Err(Refused2::Far(equal_m))
    }

    /// One system of these rooms, the number `number` of the house.
    fn system(
        &self,
        f: &'a Family,
        rooms: &[&InRoom<'a>],
        whole: bool,
        number: usize,
        taken: &mut Vec<Rect>,
        hung: &mut Vec<(usize, Rect)>,
    ) -> Result<Built, Refused2> {
        let mut notes: Vec<Note> = Vec::new();
        let mut units: Vec<UnitAt> = Vec::new();
        // The units of every room, as they come in `units`.
        let mut of_room: Vec<Vec<usize>> = Vec::new();
        for r in rooms {
            let from = units.len();
            for h in &r.hung {
                hung.push((r.inner.storey, h.rect));
                units.push(self.unit_at(r, h));
            }
            of_room.push((from..units.len()).collect());
        }
        let mut boxes: Vec<BoxAt> = Vec::new();
        let mut pipes = Pipes {
            knots: Vec::new(),
            ends: Vec::new(),
            boxed: f.outdoor.three_pipes,
        };
        let liquid = |r: &InRoom| r.unit.liquid_mm.unwrap_or(9.53);
        if f.outdoor.three_pipes {
            let storeys: BTreeSet<usize> = rooms.iter().map(|r| r.inner.storey).collect();
            let cooled: Vec<&SpcId> = self.by.loads.rooms.iter().map(|r| &r.id).collect();
            for storey in storeys {
                let own: Vec<usize> = (0..rooms.len())
                    .filter(|i| rooms[*i].inner.storey == storey)
                    .collect();
                let groups: Vec<Group> = own
                    .iter()
                    .map(|i| Group {
                        units: rooms[*i].n,
                        kw: rooms[*i].index() / 10.0,
                        at: rooms[*i].middle(),
                    })
                    .collect();
                let shared = share(&f.boxes, &groups).ok_or(Refused2::Ports)?;
                for s in shared {
                    let to: Vec<P2> = s.groups.iter().map(|(g, _)| groups[*g].at).collect();
                    let here = hung.iter().filter(|h| h.0 == storey).map(|h| h.1);
                    let here: Vec<Rect> = here.collect();
                    let at =
                        spot(self.h, storey, s.kind, &to, &cooled, &here).ok_or(Refused2::NoBox)?;
                    hung.push((storey, at.rect));
                    if at.loud {
                        notes.push(note("box_loud", true, Some(&at.room), &[]));
                    }
                    let knot = middle_of(&at.rect, at.under);
                    let mut ends = Vec::new();
                    let mut used = 0;
                    for (g, ports) in &s.groups {
                        let r = rooms[own[*g]];
                        used += ports.len() as u32;
                        for (k, i) in of_room[own[*g]].iter().enumerate() {
                            // Units of a room hang on its outlet one after the other; where it has
                            // more, each has its own.
                            let port = ports[k * ports.len() / r.hung.len().max(1)];
                            units[*i].on_box = Some([boxes.len() as u32 + 1, port]);
                            ends.push((middle_of(&r.hung[k].rect, r.hung[k].under), liquid(r)));
                        }
                    }
                    let near = |e: &&([f64; 3], f64)| {
                        way(knot, e.0) / 1000.0 < placement().box_quiet_m.value
                    };
                    let near = ends.iter().filter(near).count();
                    if near > 0 {
                        let numbers =
                            [("rooms", near as f64), ("m", placement().box_quiet_m.value)];
                        notes.push(note("box_near", false, Some(&at.room), &numbers));
                    }
                    boxes.push(BoxAt {
                        pack: s.kind.pack.clone(),
                        model: s.kind.model.clone(),
                        size_mm: s.kind.size_mm,
                        at: stands(&at.rect, at.under, [at.rect.along[1], -at.rect.along[0]]),
                        level: at.level,
                        room: Some(at.room),
                        ports: s.kind.ports,
                        used,
                        ceiling_mm: at.ceiling,
                    });
                    pipes.knots.push(knot);
                    pipes.ends.push(ends);
                }
            }
        } else {
            for r in rooms {
                for h in &r.hung {
                    let at = middle_of(&h.rect, h.under);
                    pipes.knots.push(at);
                    pipes.ends.push(vec![(at, liquid(r))]);
                }
            }
        }
        let index: f64 = rooms.iter().map(|r| r.index()).sum();
        let count = units.len() as u32;
        let load_w = self.load_w(rooms, whole);
        let wanted = Wanted {
            index,
            units: count,
            load_kw: load_w as f64 / 1000.0,
            out_c: self.out_c,
            inside: self.house_air,
            equal_m: 0.0,
            up_m: 0.0,
        };
        let Standing {
            fits,
            modules,
            places,
            stood,
        } = self.outdoor(f, &pipes, wanted, taken, &mut notes)?;
        taken.extend(stood);
        let place = places.first();
        let from = place.map_or_else(
            || pipes.knots.first().copied().unwrap_or_default(),
            |p| {
                let q = p.modules[0].pos_mm;
                [q.0 .0 as f64, q.1 .0 as f64, q.2 .0 as f64]
            },
        );
        if let Some(l) = f.limits.as_ref().filter(|_| self.by.pipes.is_none()) {
            self.within(l, &pipes, from)?;
        }
        let (main, own) = pipes.liquid(from);
        let liquid_m = main + own.iter().map(|o| o.0).sum::<f64>();
        self.gas(f, rooms, &fits, &modules, main, &own, &boxes, &mut notes);
        self.night(f, &fits, rooms, &mut notes);
        if let Some(p) = place {
            let limit = placement().outdoor_sound_db;
            if let (Some(db), Some(m)) = (p.window_db, p.window_m) {
                let numbers = |limit: f64| [("db", db), ("m", m), ("limit", limit)];
                if db > limit.day {
                    notes.push(note("yard_loud", true, None, &numbers(limit.day)));
                } else if db > limit.night {
                    notes.push(note("yard_night", false, None, &numbers(limit.night)));
                }
            }
        }
        let w = |kw: f64| libm::round(kw * 1000.0) as i64;
        let hundredth = |v: f64| Real(libm::round(v * 100.0) / 100.0);
        let sound = modules
            .iter()
            .map(|m| m.sound_db)
            .collect::<Option<Vec<f64>>>();
        let sound = sound.map(|all| {
            let sum: f64 = all.iter().map(|l| libm::pow(10.0, l / 10.0)).sum();
            libm::round(100.0 * libm::log10(sum)) / 10.0
        });
        let equal_m = place.map_or(0.0, |p| p.equal_m);
        let outdoor = OutdoorSet {
            pack: f.pack.clone(),
            hp: Some(fits.set.hp),
            modules: modules.iter().map(|m| m.model.clone()).collect(),
            size_mm: modules.iter().map(|m| m.size_mm).collect(),
            chosen: Chosen {
                index: Real(fits.set.index),
                need_w: load_w,
                need_sensible_w: None,
                gives_w: w(fits.gives_kw()),
                gives_sensible_w: None,
                inside_c: hundredth(self.house_air.db),
                wet_c: hundredth(self.house_air.wb),
                of_system: Some(ChosenSystem {
                    outside_c: hundredth(self.out_c),
                    ratio_pct: Real(libm::round(fits.cr_pct * 10.0) / 10.0),
                    units: count,
                    table_w: w(fits.table_kw),
                    keeps: Real(libm::round(fits.keeps * 1000.0) / 1000.0),
                    equal_m: Real(equal_m),
                    up_m: Real(place.map_or(0.0, |p| p.up_m)),
                }),
            },
            units_max: fits.set.most.unwrap_or(0),
            sound_db: sound,
            places,
        };
        let system = VrfSystem {
            name: format!("VRF-{number}"),
            load_w,
            outdoor,
            boxes,
            units,
        };
        Ok((system, notes, liquid_m))
    }

    /// The pipes are no longer and no steeper than the papers let them be.
    fn within(&self, l: &Limits, pipes: &Pipes, from: [f64; 3]) -> Result<(), Refused2> {
        let (far, equal, up) = pipes.far(from, l);
        let box_m = pipes.knots.iter().zip(&pipes.ends);
        let box_m = box_m.flat_map(|(k, ends)| ends.iter().map(|(q, _)| way(*k, *q) / 1000.0));
        let box_m = box_m.fold(0.0, f64::max);
        let asked = [
            ("farthest", far, l.far_m),
            ("farthest", equal, l.far_equal_m),
            ("ms-to-idu", box_m, l.box_m),
            ("level-diff", up, l.up_m),
            ("level-diff", -up, l.down_m),
        ];
        for (rule, value, limit) in asked {
            if let Some(limit) = limit.filter(|m| value > *m) {
                return Err(Refused2::Limit(rule, value, limit));
            }
        }
        Ok(())
    }

    /// How much refrigerant there is about, and what the smallest room with a unit would hold of it
    /// if all of it came out there.
    #[allow(clippy::too_many_arguments)]
    fn gas(
        &self,
        f: &Family,
        rooms: &[&InRoom],
        fits: &Fits,
        modules: &[&Module],
        main_m: f64,
        own: &[(f64, f64)],
        boxes: &[BoxAt],
        notes: &mut Vec<Note>,
    ) {
        let Some((l, limit)) = f.limits.as_ref().and_then(|l| Some((l, l.gas_kg_m3?))) else {
            notes.push(note("no_design", false, None, &[]));
            return;
        };
        // The common pipe is of 12.7 mm for the small units, of 15.9 and more for the others.
        let main_mm = match fits.set.index {
            i if i <= 340.0 => 12.7,
            i if i <= 680.0 => 15.9,
            _ => 19.1,
        };
        let in_pipe = |m: f64, mm: f64| m * l.holds_kg_m(mm).unwrap_or(0.0);
        let charge: f64 = modules.iter().map(|m| m.charge_kg).sum::<f64>()
            + l.adds_kg(&fits.set.modules)
            + in_pipe(main_m, main_mm)
            + own.iter().map(|(m, mm)| in_pipe(*m, *mm)).sum::<f64>()
            + boxes
                .iter()
                .filter_map(|b| f.boxes.iter().find(|k| k.model == b.model))
                .map(|k| k.charge_kg)
                .sum::<f64>();
        let volume = |r: &&InRoom| {
            let at = Rect {
                at: r.inner.middle(),
                along: [1.0, 0.0],
                half: [1.0, 1.0],
            };
            let over = self.h.under(r.inner.storey, &at);
            let high = over.map_or(2700, |z| z - r.inner.floor - placement().wall_mm.ceiling);
            r.inner.space.net_area_m2.0 * high.min(3000) as f64 / 1000.0
        };
        let least = rooms.iter().map(|r| (volume(r), r));
        let least = least.min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((m3, r)) = least {
            let has = charge / m3.max(1.0);
            if has > limit {
                let numbers = [("kg", charge), ("m3", m3), ("kg_m3", has), ("limit", limit)];
                notes.push(note("gas", true, Some(&r.load.id), &numbers));
            }
        }
    }

    /// Whether the outdoor unit can work as weakly as the bedrooms ask at night. One that cannot
    /// runs and stops by turns, and they get now cooler, now warmer and damper. That is reckoned
    /// for the hottest night there is: a usual one asks for still less.
    fn night(&self, f: &Family, fits: &Fits, rooms: &[&InRoom], notes: &mut Vec<Note>) {
        let most_kw = |all: bool| {
            let month = |m: usize| {
                let own = rooms.iter().filter(|r| all || r.sleeps());
                own.filter_map(|r| r.load.night_w.get(m)).sum::<i64>()
            };
            (0..12).map(month).max().unwrap_or(0) as f64 / 1000.0
        };
        let (need, all) = (most_kw(false), most_kw(true));
        let Some(low) = f.outdoor.lowest(&fits.set).filter(|_| need > 0.0) else {
            return;
        };
        let run = |kw: f64| (100.0 * kw / low.kw).min(100.0);
        if run(need) >= 100.0 {
            return;
        }
        if run(need) >= odu_rules().night_pct.value {
            let numbers = [("need", need), ("low", low.kw), ("run_pct", run(need))];
            notes.push(note("night_mild", false, None, &numbers));
            return;
        }
        let mut numbers = vec![("need", need), ("low", low.kw), ("run_pct", run(need))];
        if !low.told {
            numbers.push(("about", 1.0));
        }
        if all > need {
            numbers.push(("all_pct", run(all)));
        }
        notes.push(note("night", true, None, &numbers));
        notes.push(note("night_help", false, None, &[]));
    }

    fn unit_at(&self, r: &InRoom, h: &Hung) -> UnitAt {
        let hundredth = |v: f64| Real(libm::round(v * 100.0) / 100.0);
        let each = |w: i64| libm::round(w as f64 / f64::from(r.n)) as i64;
        UnitAt {
            room: r.load.id.clone(),
            form: r.unit.form,
            kind: r.unit.kind.clone(),
            pack: r.unit.pack.clone(),
            model: r.unit.model.clone(),
            size_mm: r.unit.size_mm,
            at: stands(&h.rect, h.under, h.front),
            chosen: Chosen {
                index: Real(r.unit.index),
                need_w: each(r.load.load.total_w),
                need_sensible_w: Some(each(r.load.load.sensible_w)),
                gives_w: r.gives_w[0],
                gives_sensible_w: Some(r.gives_w[1]),
                inside_c: hundredth(r.airs.inside.db),
                wet_c: hundredth(r.airs.inside.wb),
                of_system: None,
            },
            sound_db: r.unit.sound_db,
            ceiling_mm: h.ceiling,
            on_box: None,
        }
    }

    /// What is to be told of the units of the rooms.
    fn about(&self, rooms: &[InRoom], notes: &mut Vec<Note>) {
        let rules = idu_rules();
        for r in rooms {
            let id = Some(&r.load.id);
            let night = rules.room(r.inner.space.kind).night;
            let limit = match night {
                true => rules.sound_db.night,
                false => rules.sound_db.day,
            };
            // Several of them are louder than one.
            let more = 10.0 * libm::log10(f64::from(r.n));
            if let Some([low, _]) = r.unit.sound_db {
                if low + more > limit + 0.05 {
                    let what = if night { "noise_night" } else { "noise_day" };
                    let numbers = [("db", low + more), ("limit", limit)];
                    notes.push(note(what, true, id, &numbers));
                }
            }
            let over = r.over() * 100.0;
            if over > rules.oversized_pct.value + 0.5 {
                // There is nothing to be done about it: a weaker one is not enough or not made.
                let numbers = [("pct", over), ("limit", rules.oversized_pct.value)];
                notes.push(note("oversized", false, id, &numbers));
            }
        }
    }

    /// The candidate of one look and one way to share out the rooms; else why there is none, with
    /// the findings of the rooms no unit is for. `papers` are those of all the systems, or of the
    /// bedrooms and of the other rooms.
    fn candidate(
        &self,
        papers: &[&'a Family],
        look: Look,
        split: Split,
    ) -> Result<Candidate, NoWay> {
        let of = |system: usize| papers[system.min(papers.len() - 1)];
        let mut notes: Vec<Note> = Vec::new();
        let mut issues: Vec<Issue> = Vec::new();
        let mut rooms: Vec<InRoom<'a>> = Vec::new();
        let loads = self.by.loads.rooms.iter();
        for load in loads.filter(|r| r.load.total_w > 0) {
            match self.for_room(of(usize::from(!sleeps(load))), load, look) {
                Some(Ok((r, told))) => {
                    notes.extend(told);
                    rooms.push(r);
                }
                Some(Err(reasons)) => issues.push(no_indoor(load, &reasons)),
                None => {}
            }
        }
        if rooms.is_empty() {
            return Err((Refused2::NoUnits, issues));
        }
        let systems = self.split(&rooms, split);
        if split != Split::One && systems.len() < 2 {
            return Err((Refused2::OneSystem, issues));
        }
        for (k, own) in systems.iter().enumerate() {
            let least = of(k).outdoor.least_index();
            let sum: f64 = own.iter().map(|i| rooms[*i].index()).sum();
            if sum >= least {
                continue;
            }
            let mut mine: Vec<&mut InRoom<'a>> = Vec::new();
            for (i, r) in rooms.iter_mut().enumerate() {
                if own.contains(&i) {
                    mine.push(r);
                }
            }
            if !self.raise(of(k), &mut mine, least) {
                return Err((Refused2::Small(sum, least), issues));
            }
            notes.push(note(
                "raised",
                false,
                None,
                &[("index", sum), ("least", least)],
            ));
        }
        self.about(&rooms, &mut notes);
        if systems.len() > 1 {
            notes.push(note("by_rooms", false, None, &[]));
        }
        let mut out: Vec<VrfSystem> = Vec::new();
        let (mut taken, mut hung) = (Vec::new(), Vec::new());
        let mut liquid_m = 0.0;
        for (k, own) in systems.iter().enumerate() {
            let own: Vec<&InRoom> = own.iter().map(|i| &rooms[*i]).collect();
            let whole = systems.len() == 1;
            let built = self.system(of(k), &own, whole, k + 1, &mut taken, &mut hung);
            let (system, told, liquid) = match built {
                Ok(b) => b,
                Err(why) => return Err((why, issues)),
            };
            notes.extend(told);
            liquid_m += liquid;
            out.push(system);
        }
        // Nobody has said how much room the outdoor unit needs round it, so it has what is usual.
        if let Some(f) = (0..systems.len()).map(of).find(|f| f.free_usual) {
            let left = [("front_mm", f.free.front), ("back_mm", f.free.back)];
            notes.push(note("free_usual", false, None, &left));
        }
        // What the user may want and the papers have not.
        for (other, what) in [(Look::Hidden, "no_hidden"), (Look::Wall, "no_wall")] {
            if !papers.iter().any(|f| has(f, other)) {
                notes.push(note(what, false, None, &[]));
            }
        }
        // It is called by what hangs there: where nothing could be hidden, nothing is.
        let forms = || out.iter().flat_map(|s| &s.units).map(|u| u.form);
        let of_look = |l: Look| {
            let own = idu_rules().look(l).first();
            own.is_some_and(|own| forms().any(|f| own.contains(&f)))
        };
        let other = match look {
            Look::Hidden => Look::Wall,
            Look::Wall => Look::Hidden,
        };
        let look = if !of_look(look) && of_look(other) {
            other
        } else {
            look
        };
        let reserve = |s: &VrfSystem| {
            100.0 * (s.outdoor.chosen.gives_w - s.load_w) as f64 / s.load_w.max(1) as f64
        };
        let reserve = out.iter().map(reserve).fold(f64::INFINITY, f64::min);
        if reserve > 100.0 {
            notes.push(note("much", false, None, &[("pct", reserve)]));
        }
        let errors = issues
            .iter()
            .filter(|i| i.severity == Severity::Error)
            .count();
        let warnings = issues.len() - errors + notes.iter().filter(|n| n.warns).count();
        let scores = Scores {
            errors: errors as u32,
            warnings: warnings as u32,
            outdoor_index: out.iter().map(|s| s.outdoor.chosen.index.0).sum(),
            indoor_index: rooms.iter().map(InRoom::index).sum(),
            liquid_m: libm::round(liquid_m * 10.0) / 10.0,
            boxes: out.iter().map(|s| s.boxes.len() as u32).sum(),
            reserve_pct: libm::round(reserve),
        };
        Ok(Candidate {
            id: String::new(),
            look,
            split,
            scores,
            issues,
            notes,
            systems: out,
        })
    }
}

/// Why there is no candidate, with the findings of the rooms no unit is for.
type NoWay = (Refused2, Vec<Issue>);

/// Why a way came to nothing.
#[derive(Debug)]
enum Refused2 {
    /// No outdoor unit fits: what each of them says.
    Outdoor(Vec<(super::outdoor::Set, Unfit)>),
    /// The indexes come to so much, and the smallest outdoor unit asks for so much.
    Small(f64, f64),
    /// No unit goes into any room.
    NoUnits,
    OneSystem,
    /// No box takes a room, or none has a place.
    Ports,
    NoBox,
    /// With the pipes this long nothing is strong enough.
    Far(f64),
    Limit(&'static str, f64, f64),
}

impl Refused2 {
    fn told(self, look: Look, split: Split, wanted: (f64, u32, f64)) -> Refused {
        let (index, units, load_kw) = wanted;
        let of = |rule: &str, numbers: &[(&str, f64)]| Refused {
            look,
            split,
            rule: rule.to_string(),
            numbers: note("", false, None, numbers).numbers,
        };
        match self {
            Refused2::Small(sum, least) => of("combination", &[("index", sum), ("least", least)]),
            Refused2::Outdoor(all) => {
                let best = all.iter().filter_map(|(_, u)| match u {
                    Unfit::Weak(kw) => Some(*kw),
                    _ => None,
                });
                if let Some(kw) = best.max_by(f64::total_cmp) {
                    return of("capacity", &[("need_kw", load_kw), ("best_kw", kw)]);
                }
                let most = all.iter().filter_map(|(_, u)| match u {
                    Unfit::Units(n) => Some(*n),
                    _ => None,
                });
                if let Some(n) = most.max() {
                    return of(
                        "idu-count",
                        &[("units", f64::from(units)), ("most", f64::from(n))],
                    );
                }
                if all.iter().any(|(_, u)| *u == Unfit::Beyond) {
                    return of("beyond", &[]);
                }
                let most = all.iter().map(|(s, _)| s.indoor[1]).fold(0.0, f64::max);
                of("combination", &[("index", index), ("most", most)])
            }
            Refused2::NoUnits => of("no-units", &[]),
            Refused2::OneSystem => of("one-storey", &[]),
            Refused2::Ports => of("ports", &[]),
            Refused2::NoBox => of("no-box", &[]),
            Refused2::Far(m) => of("capacity", &[("need_kw", load_kw), ("m", m)]),
            Refused2::Limit(rule, value, limit) => of(rule, &[("value", value), ("limit", limit)]),
        }
    }
}

/// Whether there are units of a look in the papers.
fn has(f: &Family, look: Look) -> bool {
    let own = idu_rules().look(look).first();
    own.is_some_and(|forms| f.units.iter().any(|u| forms.contains(&u.form)))
}

/// The looks these papers have units for: with the document of wall units alone nothing can be
/// hidden, and no way says so.
fn looks(papers: &[&Family]) -> Vec<Look> {
    let all = [Look::Hidden, Look::Wall];
    let own = all
        .into_iter()
        .filter(|l| papers.iter().any(|f| has(f, *l)));
    let own: Vec<Look> = own.collect();
    if own.is_empty() {
        all.to_vec()
    } else {
        own
    }
}

/// The finding of a room no unit is for.
fn no_indoor(r: &RoomLoad, reasons: &[serde_json::Value]) -> Issue {
    let kinds = super::told::reasons(reasons);
    let words = [("name", r.name.clone()), ("detail", kinds)];
    Issue::new(Code::VrfNoIndoor, vec![r.id.to_string()], &words)
        .with_data("room", json!(r.id))
        .with_data("need_w", json!(r.load.total_w))
        .with_data("reasons", json!(reasons))
}

/// Chooses: up to three ways to cool the house, the best one first.
pub fn select(p: &Project, packs: &[Pack], by: &By) -> Result<VrfChoice, NoChoice> {
    let loads = by.loads;
    if !loads.rooms.iter().any(|r| r.load.total_w > 0) {
        return Err(NoChoice::NoLoad);
    }
    let families = families(packs).map_err(NoChoice::Papers)?;
    let house = basis(p).map_err(|e| NoChoice::Basis(e.to_string()))?;
    let h = House::of(p);
    let yard = Yard::of(&h);
    let out_c = loads.climate.as_ref().map_or(RATED_C, |c| c.outside_c);
    let house_air = Inside::of(loads.t_c, loads.rh_pct, by.pressure_pa);
    let c = Chooser {
        p,
        h: &h,
        yard: &yard,
        by: *by,
        house_air,
        out_c,
    };
    let mut found: Vec<Candidate> = Vec::new();
    let mut refused: Vec<Refused> = Vec::new();
    let mut issues: Vec<Issue> = Vec::new();
    let splits: Vec<Split> = match by.split {
        Some(s) => vec![s],
        None => vec![Split::One, Split::Storeys],
    };
    // The least that would be asked of an outdoor unit.
    let units = loads.rooms.iter().filter(|r| r.load.total_w > 0).count() as u32;
    let wanted = (0.0, units, loads.house.total_w as f64 / 1000.0);
    // Whether it came to something, or to nothing for want of units: then more systems are worse.
    let mut try_one = |papers: &[&Family], look: Look, split: Split| -> bool {
        match c.candidate(papers, look, split) {
            Ok(one) => {
                // Where nothing of a look fits, both looks come to the same units.
                if !found.iter().any(|x| x.systems == one.systems) {
                    found.push(one);
                }
                true
            }
            Err((why, all)) => {
                for i in all {
                    if !issues.contains(&i) {
                        issues.push(i);
                    }
                }
                let one = why.told(look, split, wanted);
                let small = one.rule == "no-units" || one.numbers.contains_key("least");
                if one.rule != "one-storey" && !refused.contains(&one) {
                    refused.push(one);
                }
                small
            }
        }
    };
    for f in &families {
        for look in looks(&[f]) {
            let mut any = false;
            for split in splits.iter().filter(|s| **s != Split::Bedrooms) {
                any |= try_one(&[f], look, *split);
            }
            if !any && by.split.is_none() {
                try_one(&[f], look, Split::Near);
            }
        }
    }
    // Where a machine for the whole house would stop and start all night, the bedrooms get one of
    // their own, of whichever papers it can be the smallest.
    let restless = |c: &Candidate| c.notes.iter().any(|n| n.what == "night");
    let asked = by.split == Some(Split::Bedrooms);
    if asked || by.split.is_none() && found.iter().any(restless) {
        for night in &families {
            for day in &families {
                for look in looks(&[night, day]) {
                    match c.candidate(&[night, day], look, Split::Bedrooms) {
                        Ok(one) if !found.iter().any(|x| x.systems == one.systems) => {
                            found.push(one);
                        }
                        Err((why, all)) if asked => {
                            issues.extend(all);
                            refused.push(why.told(look, Split::Bedrooms, wanted));
                        }
                        // Nobody has asked for it.
                        _ => {}
                    }
                }
            }
        }
    }
    // What came to nothing by the papers of one series and to something by those of another.
    refused.retain(|r| !found.iter().any(|c| (c.look, c.split) == (r.look, r.split)));
    if found.is_empty() {
        return Err(NoChoice::None(refused, issues));
    }
    let of = |v: f64, w: f64| v.total_cmp(&w);
    found.sort_by(|a, b| {
        let (x, y) = (&a.scores, &b.scores);
        let index = |s: &Scores| s.outdoor_index + s.indoor_index;
        (x.errors, x.warnings)
            .cmp(&(y.errors, y.warnings))
            .then(of(index(x), index(y)))
            .then(of(x.liquid_m, y.liquid_m))
            .then(x.boxes.cmp(&y.boxes))
            .then(of(y.reserve_pct, x.reserve_pct))
            .then((a.look, a.split).cmp(&(b.look, b.split)))
    });
    // The user is to have something to choose between: a way that differs from the first in its
    // look goes before one that differs only in how the pipes go.
    let first = found[0].look;
    let other = found.iter().position(|c| c.look != first);
    if let Some(i) = other.filter(|i| *i >= by.variants && by.variants > 1) {
        let one = found.remove(i);
        found.insert(by.variants - 1, one);
    }
    found.truncate(by.variants.clamp(1, CANDIDATES));
    for (i, c) in found.iter_mut().enumerate() {
        c.id = format!("c{}", i + 1);
    }
    let tenth = |v: f64| libm::round(v * 10.0) / 10.0;
    Ok(VrfChoice {
        loads: OfLoads {
            run: by.run.to_string(),
            made_from: loads.made_from.clone(),
            preliminary: by.preliminary,
        },
        house,
        airs: Told {
            inside_c: loads.t_c,
            rh_pct: loads.rh_pct,
            wet_c: tenth(house_air.wb),
            outside_c: tenth(out_c),
        },
        candidates: found,
        refused,
    })
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::rooms::tests::project;
    use super::super::tables::tests::{changed, pack};
    use super::super::told;
    use super::*;
    use crate::cooling::specific;
    use crate::heat::house::Given;
    use std::num::NonZeroU64;

    use sikkatu_model::lang::{num, with, Lang};
    use sikkatu_model::mep::CoolRoom;
    use sikkatu_model::{Fact, Source};

    const SEA: f64 = 101_325.0;

    pub fn midea(indoor: &[&str]) -> Vec<Pack> {
        let own = ["v6r-vrf-outdoor", "v6r-vrf-ms", "v6r-vrf-design"].map(str::to_string);
        let indoor = indoor.iter().map(|n| format!("mi2-{n}-vrf-indoor"));
        let all = own.into_iter().chain(indoor);
        all.map(|n| pack(&format!("midea-{n}"))).collect()
    }

    fn by(loads: &CoolingLoads) -> By<'_> {
        By {
            loads,
            run: "mep-000000000000",
            preliminary: true,
            pressure_pa: SEA,
            pipes: None,
            split: None,
            variants: 3,
        }
    }

    pub fn choice(p: &Project, packs: &[Pack]) -> Result<VrfChoice, NoChoice> {
        select(p, packs, &by(&specific(p, &Given::default()).unwrap()))
    }

    const ALL: [&str; 4] = ["t2", "g", "q4", "q4c"];

    /// What the user says of a room: whether it is cooled, and by which unit.
    fn wish(p: &mut Project, room: &str, cool: bool, unit: Option<UnitForm>) {
        let by_user = || Source::User {
            op: NonZeroU64::MIN,
            quote: "so".into(),
        };
        p.mep.inputs.cool_rooms.push(CoolRoom {
            room: serde_json::from_value(json!(room)).unwrap(),
            cool: Fact::new(cool, by_user()),
            t_c: None,
            unit: unit.map(|u| Fact::new(u, by_user())),
        });
    }

    /// The numbers of a note.
    fn said<'a>(c: &'a Candidate, what: &str) -> Vec<&'a Note> {
        c.notes.iter().filter(|n| n.what == what).collect()
    }

    /// Whatever comes out is enough for every room and stands where it can: that is asked of every
    /// way of both houses.
    #[test]
    fn every_way_is_enough_and_every_machine_has_its_place() {
        for name in ["house-a", "house-b"] {
            let p = project(name);
            let loads = specific(&p, &Given::default()).unwrap();
            let got = choice(&p, &midea(&ALL)).unwrap();
            assert!(got.candidates.len() >= 2, "{name}");
            let h = House::of(&p);
            for c in &got.candidates {
                assert_eq!(c.scores.errors, 0);
                let units = || c.systems.iter().flat_map(|s| &s.units);
                for r in loads.rooms.iter().filter(|r| r.load.total_w > 0) {
                    let own: Vec<&UnitAt> = units().filter(|u| u.room == r.id).collect();
                    let gives: i64 = own.iter().map(|u| u.chosen.gives_w).sum();
                    let dry: Option<i64> = own.iter().map(|u| u.chosen.gives_sensible_w).sum();
                    let (need, need_dry) = (r.load.total_w as f64, r.load.sensible_w as f64);
                    assert!(
                        gives as f64 >= 1.1 * need,
                        "{name} {}: {gives} for {need}",
                        r.id
                    );
                    assert!(dry.unwrap() as f64 >= 1.1 * need_dry, "{name} {}", r.id);
                    // All of it over the floor of its room.
                    for u in own {
                        let at = [u.at.pos_mm.0 .0 as f64, u.at.pos_mm.1 .0 as f64];
                        let turn = u.at.rot_deg.0.to_radians();
                        let [w, d, _] = u.size_mm.map(|v| v as f64 / 2.0);
                        let own = Rect {
                            at,
                            along: [libm::cos(turn), libm::sin(turn)],
                            half: [w, d],
                        };
                        assert!(h.room(&u.room).unwrap().holds(&own), "{name} {}", r.id);
                    }
                }
                for s in &c.systems {
                    let of = s.outdoor.chosen.of_system.as_ref().unwrap();
                    assert!(s.outdoor.chosen.gives_w >= s.load_w);
                    let sum: f64 = s.units.iter().map(|u| u.chosen.index.0).sum();
                    let ratio = 100.0 * sum / s.outdoor.chosen.index.0;
                    assert!((ratio - of.ratio_pct.0).abs() < 0.06);
                    assert!((50.0..=130.0).contains(&ratio), "{ratio}");
                    // Every unit has an outlet of its own.
                    let outlets: BTreeSet<_> = s.units.iter().map(|u| u.on_box.unwrap()).collect();
                    assert_eq!(outlets.len(), s.units.len());
                    for [b, port] in outlets {
                        assert!((1..=s.boxes[b as usize - 1].ports).contains(&port));
                    }
                }
            }
            // The best first, and no two alike.
            let by = |c: &Candidate| (c.scores.errors, c.scores.warnings);
            assert!(got.candidates.windows(2).all(|w| by(&w[0]) <= by(&w[1])));
            for (i, c) in got.candidates.iter().enumerate() {
                assert_eq!(c.id, format!("c{}", i + 1));
                assert!(got.candidates[..i].iter().all(|x| x.systems != c.systems));
            }
        }
    }

    /// Two rooms are too few for the smallest outdoor unit: nobody makes them stronger than twice
    /// what they need, and it is told how much is missing.
    #[test]
    fn a_house_too_small_for_the_smallest_unit_is_told_so() {
        let mut p = project("house-a");
        for room in ["spc-1", "spc-3", "spc-5"] {
            wish(&mut p, room, false, None);
        }
        let Err(NoChoice::None(refused, issues)) = choice(&p, &midea(&ALL)) else {
            panic!("a way for two bedrooms")
        };
        assert!(issues.is_empty(), "{issues:?}");
        assert!(!refused.is_empty());
        for r in &refused {
            assert_eq!(r.rule, "combination");
            assert_eq!(r.numbers["least"], 112.0);
            assert_eq!(r.numbers["index"], 44.0);
            assert!(told::why(r).contains(&num(11.2)), "{}", told::why(r));
        }
        // Where no room needs any there is nothing to look for.
        let mut loads = specific(&p, &Given::default()).unwrap();
        loads.rooms.iter_mut().for_each(|r| r.load.total_w = 0);
        let none = select(&p, &midea(&ALL), &by(&loads));
        assert_eq!(none.unwrap_err(), NoChoice::NoLoad);
    }

    /// Units are taken stronger where the outdoor one would not run by them, as little as that
    /// takes, and it is told.
    #[test]
    fn units_are_taken_stronger_where_the_outdoor_one_asks_for_it() {
        let mut p = project("house-b");
        wish(&mut p, "spc-15", false, None);
        wish(&mut p, "spc-10", false, None);
        wish(&mut p, "spc-9", false, None);
        let got = choice(&p, &midea(&ALL)).unwrap();
        let c = &got.candidates[0];
        let raised = said(c, "raised");
        assert_eq!(raised.len(), 1, "{:?}", c.notes);
        assert!(raised[0].numbers["index"] < 112.0 && raised[0].numbers["least"] == 112.0);
        let sum: f64 = c.scores.indoor_index;
        assert!((112.0..=125.0).contains(&sum), "{sum}");
        for u in &c.systems[0].units {
            assert!(u.chosen.gives_w as f64 <= RAISED * u.chosen.need_w as f64 + 1.0);
        }
    }

    /// The word of the user goes before the look; where it cannot be had, that is told and speaks
    /// against the way.
    #[test]
    fn the_unit_the_user_wants_goes_first() {
        let mut p = project("house-b");
        wish(&mut p, "spc-8", true, Some(UnitForm::Wall));
        // Nobody has given the paper of a unit for the floor.
        wish(&mut p, "spc-9", true, Some(UnitForm::Floor));
        let got = choice(&p, &midea(&ALL)).unwrap();
        let hidden = got
            .candidates
            .iter()
            .find(|c| c.look == Look::Hidden)
            .unwrap();
        let form = |id: &str| {
            let all = hidden.systems.iter().flat_map(|s| &s.units);
            all.filter(|u| u.room.as_str() == id)
                .map(|u| u.form)
                .collect::<Vec<_>>()
        };
        assert_eq!(form("spc-8"), [UnitForm::Wall]);
        assert_ne!(form("spc-9"), [UnitForm::Floor]);
        let unmet = said(hidden, "wish_unmet");
        assert_eq!(unmet.len(), 1);
        assert_eq!(unmet[0].room.as_ref().unwrap().as_str(), "spc-9");
        assert!(unmet[0].warns);
    }

    /// Two systems, each for its part of the house: every room is in one of them, and those of one
    /// lie on one side of those of the other.
    #[test]
    fn a_house_can_be_parted_in_two() {
        let p = project("house-b");
        let mut loads = specific(&p, &Given::default()).unwrap();
        for r in &mut loads.rooms {
            r.load.total_w *= 2;
            r.load.sensible_w *= 2;
        }
        let near = By {
            split: Some(Split::Near),
            ..by(&loads)
        };
        let got = select(&p, &midea(&ALL), &near).unwrap();
        for c in &got.candidates {
            assert_eq!((c.split, c.systems.len()), (Split::Near, 2));
            let span = |s: &VrfSystem, i: usize| {
                let at = s
                    .units
                    .iter()
                    .map(|u| [u.at.pos_mm.0 .0, u.at.pos_mm.1 .0][i]);
                (at.clone().min().unwrap(), at.max().unwrap())
            };
            let apart = |i: usize| {
                let (a, b) = (span(&c.systems[0], i), span(&c.systems[1], i));
                a.1 <= b.0 || b.1 <= a.0
            };
            assert!(apart(0) || apart(1));
            let rooms = |s: &VrfSystem| {
                s.units
                    .iter()
                    .map(|u| u.room.clone())
                    .collect::<BTreeSet<_>>()
            };
            let (a, b) = (rooms(&c.systems[0]), rooms(&c.systems[1]));
            assert!(a.is_disjoint(&b));
            assert_eq!(a.len() + b.len(), 7);
            // A part of the house is reckoned by the worst hour of each of its rooms.
            let load = |s: &VrfSystem| -> i64 {
                let own = rooms(s);
                let all = loads.rooms.iter().filter(|r| own.contains(&r.id));
                all.map(|r| r.load.total_w).sum()
            };
            for s in &c.systems {
                assert_eq!(s.load_w, load(s));
            }
        }
    }

    /// The refrigerant of a system in its smallest room: a guess before the pipes are laid, by the
    /// charge the maker gives for the unit, the boxes and every metre.
    #[test]
    fn a_small_room_with_much_refrigerant_is_told() {
        let p = project("house-a");
        let got = choice(&p, &midea(&ALL)).unwrap();
        let c = &got.candidates[0];
        let gas = said(c, "gas");
        assert_eq!(gas.len(), 1);
        let n = &gas[0].numbers;
        assert_eq!(n["limit"], 0.44);
        assert!((n["kg"] / n["m3"] - n["kg_m3"]).abs() < 0.01, "{n:?}");
        assert!(n["kg_m3"] > 0.44);
        // The outdoor unit comes with 8 kg, 2 more are added for it at the site.
        assert!(n["kg"] > 10.0 + 0.5 * f64::from(c.scores.boxes), "{n:?}");
        let area = p
            .arch
            .spaces
            .iter()
            .filter(|s| gas[0].room.as_ref() == Some(&s.id));
        let area: f64 = area.map(|s| s.net_area_m2.0).sum();
        assert!((2.3..=3.0).contains(&(n["m3"] / area)), "{n:?} in {area}");
        // Without the paper of the pipes nothing can be said of it, and that is said.
        let bare: Vec<Pack> = midea(&ALL)
            .into_iter()
            .filter(|p| p.kind != sikkatu_vendor::kinds::Kind::VrfDesign)
            .collect();
        let got = choice(&p, &bare).unwrap();
        assert!(said(&got.candidates[0], "gas").is_empty());
        assert_eq!(said(&got.candidates[0], "no_design").len(), 1);
    }

    /// A small series made up for the tests: one unit of 12 kW with two pipes, its tables those of
    /// the smallest V6R made smaller in the same proportion, which can work as weakly as 4.8 kW.
    fn small() -> Pack {
        changed("midea-v6r-vrf-outdoor", |p| {
            let part = 120.0 / 224.0;
            p["pack"] = "small-vrf-outdoor".into();
            p["series"] = "Small".into();
            let set = |r: &mut serde_json::Value, field: &str, v: serde_json::Value| {
                r[field]["v"] = v;
            };
            let mut unit = p["items"][0].take();
            unit["low_kw"] = unit["cooling_kw"].clone();
            for (field, v) in [
                ("cooling_kw", 12.0),
                ("low_kw", 4.8),
                ("hp", 4.0),
                ("charge_kg", 3.0),
            ] {
                set(&mut unit, field, v.into());
            }
            set(&mut unit, "model", "SMALL-120".into());
            let own = unit.as_object_mut().unwrap();
            let low = own.remove("gas_low_mm").unwrap();
            own.remove("gas_high_mm");
            own.insert("gas_mm".into(), low);
            p["items"] = json!([unit]);
            let mut alone = p["combinations"][0].take();
            for (field, v) in [("cooling_kw", 12.0), ("index", 120.0), ("hp", 4.0)] {
                set(&mut alone, field, v.into());
            }
            set(&mut alone, "model", "SMALL-120".into());
            alone["indoor_index"]["min"]["v"] = 60.into();
            alone["indoor_index"]["max"]["v"] = 156.into();
            p["combinations"] = json!([alone]);
            let mut tables = p["cooling"].take();
            let own = tables.as_array_mut().unwrap();
            own.retain(|t| t["hp"]["v"] == 8);
            for t in own.iter_mut() {
                set(t, "hp", 4.0.into());
                for row in t["tc_kw"]["v"].as_array_mut().unwrap() {
                    for v in row.as_array_mut().unwrap() {
                        *v = (libm::round(v.as_f64().unwrap() * part * 100.0) / 100.0).into();
                    }
                }
            }
            p["cooling"] = tables;
            p.as_object_mut().unwrap().remove("heating");
        })
    }

    /// With the document of the wall units alone nothing is hidden: every way says that it is on the
    /// walls, and that the papers have no others; with that of the ducts alone it is the other way
    /// round.
    #[test]
    fn a_way_is_called_by_what_hangs_there() {
        let p = project("house-b");
        let loads = specific(&p, &Given::default()).unwrap();
        for (indoor, look, lacks) in [
            ("g", Look::Wall, "no_hidden"),
            ("t2", Look::Hidden, "no_wall"),
        ] {
            let all = select(&p, &midea(&[indoor]), &by(&loads)).unwrap();
            assert!(!all.candidates.is_empty());
            for c in all.candidates {
                assert_eq!(c.look, look, "{indoor}");
                assert_eq!(said(&c, lacks).len(), 1);
                assert!(said(&c, "other_form").is_empty());
            }
        }
    }

    /// The loads of the rooms by their area, and at night so much of them.
    fn with_nights(p: &Project, share: f64) -> CoolingLoads {
        let mut loads = specific(p, &Given::default()).unwrap();
        for r in &mut loads.rooms {
            let night = |m: i64| (r.load.total_w as f64 * share) as i64 - 10 * (m - 3).abs();
            r.night_w = (0..12).map(night).collect();
        }
        loads
    }

    /// A machine that cannot work as weakly as the bedrooms ask at night runs and stops by turns:
    /// it is told, and it speaks against the way. With the papers of a small series the bedrooms
    /// get a system of their own, and that way goes first.
    #[test]
    fn the_bedrooms_get_a_machine_that_can_work_at_night() {
        let p = project("house-b");
        let loads = with_nights(&p, 0.7);
        let big = select(&p, &midea(&ALL), &by(&loads)).unwrap();
        let slept = |r: &&RoomLoad| r.kind == sikkatu_model::RoomKind::Bedroom;
        let need = |all: bool| {
            let own = loads.rooms.iter().filter(|r| all || slept(r));
            own.map(|r| r.night_w[3]).sum::<i64>() as f64 / 1000.0
        };
        for c in &big.candidates {
            let night = said(c, "night");
            assert_eq!(night.len(), 1, "{:?}", c.notes);
            let n = &night[0].numbers;
            assert!(night[0].warns && n.contains_key("about"));
            assert!((n["need"] - need(false)).abs() < 0.006, "{n:?}");
            assert!((n["low"] - 7.17).abs() < 1e-9);
            assert!(
                (n["run_pct"] - 100.0 * need(false) / 7.168).abs() < 0.2,
                "{n:?}"
            );
            assert_eq!(said(c, "night_help").len(), 1);
            let all = n["all_pct"];
            assert!((all - 100.0 * need(true) / 7.168).abs() < 0.2, "{all}");
        }
        // Nobody is told of a way that nobody has asked for and that came to nothing.
        assert!(big.refused.iter().all(|r| r.split != Split::Bedrooms));

        let mut packs = midea(&ALL);
        packs.push(small());
        let got = select(&p, &packs, &by(&loads)).unwrap();
        let first = &got.candidates[0];
        assert_eq!((first.split, first.systems.len()), (Split::Bedrooms, 2));
        let bedrooms = &first.systems[0];
        assert_eq!(bedrooms.outdoor.modules, ["SMALL-120"]);
        assert!(bedrooms.boxes.is_empty(), "two pipes need no boxes");
        assert_eq!(bedrooms.units.len(), 5);
        assert!(said(first, "night").is_empty() && said(first, "night_help").is_empty());
        // What is left of the stops is not worth a warning.
        let left = said(first, "night_mild");
        assert_eq!(left.len(), 1);
        assert!(!left[0].warns && left[0].numbers["run_pct"] >= 75.0);
        assert!(got.candidates[1..]
            .iter()
            .any(|c| c.split != Split::Bedrooms));

        // Asked for by the user where there is no small one, it is refused with the reason.
        let apart = By {
            split: Some(Split::Bedrooms),
            ..by(&loads)
        };
        let Err(NoChoice::None(refused, _)) = select(&p, &midea(&ALL), &apart) else {
            panic!("a big one for two rooms")
        };
        assert!(refused
            .iter()
            .all(|r| (&r.rule[..], r.split) == ("combination", Split::Bedrooms)));
        assert!(select(&p, &packs, &apart).is_ok());

        // Loads that say nothing of the nights say nothing of this either.
        let silent = choice(&p, &midea(&ALL)).unwrap();
        assert!(silent
            .candidates
            .iter()
            .all(|c| said(c, "night").is_empty()));
    }

    /// In every language the whole of a choice is words: no name of a text is left in them, every
    /// room and every way is named.
    #[test]
    fn a_choice_is_told_in_every_language() {
        let mut p = project("house-a");
        wish(&mut p, "spc-8", true, Some(UnitForm::Floor));
        let got = select(&p, &midea(&ALL), &by(&with_nights(&p, 0.7))).unwrap();
        for lang in Lang::ALL {
            with(lang, || {
                let all = told::whole(&p, &got, 6_100);
                let text = all.join("\n");
                assert!(!text.contains(['{', '}']), "{lang:?}: {text}");
                assert!(text.contains(&num(6.1)));
                for c in &got.candidates {
                    let own = told::candidate(&p, c);
                    assert!(text.contains(&own.title), "{lang:?}");
                    assert_eq!(own.places, 3);
                    assert_eq!(own.rooms.len(), 5);
                    for line in own.lines.iter().chain(own.notes.iter().map(|n| &n.text)) {
                        assert!(text.contains(line.as_str()), "{lang:?}: {line}");
                    }
                    for (line, id) in own.rooms.iter().zip(["spc-1", "spc-3"]) {
                        let room = p.arch.spaces.iter().find(|s| s.id.as_str() == id).unwrap();
                        assert!(
                            line.contains(&room.name) && text.contains(&room.name),
                            "{line}"
                        );
                    }
                    // The rooms that have the same against them are named together.
                    let both = |n: &&told::Said| {
                        let name = |id: &str| {
                            let room = p.arch.spaces.iter().find(|s| s.id.as_str() == id);
                            n.text.contains(&room.unwrap().name)
                        };
                        name("spc-1") && name("spc-3")
                    };
                    let over = own.notes.iter().filter(both).count();
                    assert_eq!(over, 1, "{lang:?}: {:?}", own.notes);
                }
                // What did not work out is told with what was missing.
                assert_eq!(got.refused.len(), 2);
                for r in &got.refused {
                    assert!(text.contains(&told::refused(r)));
                }
            });
        }
    }
}
