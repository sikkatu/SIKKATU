// SPDX-License-Identifier: AGPL-3.0-or-later
//! The program and the zoning: the program becomes the rooms the planner places, with
//! their storeys. A storey given in the brief stays; the rest come from the zoning of
//! the agent (`zoning` of `plan.generate`) or from the fallback rules:
//!
//! - one storey: everything on it;
//! - the common rooms, the kitchen, the toilet, the laundry, the storage, the terrace
//!   and the carport on the ground storey; bedrooms upstairs, spread over the upper
//!   storeys; an ensuite bathroom with its bedroom; of two or more other bathrooms one
//!   stays on the ground storey for guests, the rest go where the bedrooms are; a study
//!   and the rest to the storey with the least area so far;
//! - a room the brief binds to another (`must`, an ensuite and its bedroom) goes where
//!   that one is, as soon as it has a storey (PR 3.15).
//!
//! The planner then adds a room of the stair on every storey of a house of two or more,
//! and, when the brief names neither a hall nor a corridor, a hall: on the ground storey
//! from `hall.from_rooms` rooms on, on every upper storey always (the landing the stair
//! arrives at). These are rooms of the plan, not facts of the brief.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sikkatu_model::lang::{self, Lang};
use sikkatu_model::program::{kind_data, may_grow, plan_rules, room_min_width_mm, stair_shapes};
use sikkatu_model::{
    AdjacencyRule, Facade, FootprintShape, ProgramLevel, Project, RoomKind, Side, SpcId,
};
use sikkatu_verify::plan::plan_texts;

/// The storeys an outside agent chose for the rooms of the program.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Zoning {
    pub rooms: Vec<ZoneRoom>,
}

/// One room of a zoning: its `spc` id and its storey, 0 for the ground one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ZoneRoom {
    pub id: SpcId,
    pub level: u8,
}

/// A room the planner places.
#[derive(Clone, Debug)]
pub struct Room {
    pub id: SpcId,
    pub kind: RoomKind,
    pub name: String,
    pub level: usize,
    /// Net areas, m².
    pub target: f64,
    pub min: f64,
    pub max: f64,
    /// The smallest side by the inner faces, mm.
    pub min_w: i64,
    /// Added by the planner (a stair, a hall), not in the program.
    pub added: bool,
    pub open: bool,
    pub wet: bool,
    pub public: bool,
    pub private: bool,
    pub circulation: bool,
    /// Needs daylight: as the brief says, else when its kind needs it (the habitable
    /// rooms and the kitchen).
    pub daylight: bool,
    /// The room the entrance leads into.
    pub entry: bool,
    /// An added hall that may run through its storey as a corridor (`corridor_share`).
    pub corridor: bool,
    /// The bedroom of an ensuite bathroom.
    pub ensuite_of: Option<usize>,
    /// May grow past its area when the house is larger than its rooms
    /// ([`sikkatu_model::program::may_grow`], PR 3.15).
    pub grow: bool,
    /// Not a room: the opening in the floor over the room of the storey below that is
    /// two storeys high (a second light, PR 3.15). The search cuts it out of its storey
    /// inside the rectangle of that room, over `open_share` of it at least; the model
    /// gets no room for it, only the walls round it (the guard of the gallery where a
    /// room one passes through meets it).
    pub void_of: Option<usize>,
    /// The side of the outline the user wants its windows on (`glazing.side`; the front
    /// is the side of the entrance): the search would have the room reach it (PR 3.15).
    pub facade: Option<Side>,
    /// How many sides of the outline the user wants its windows on (`glazing.sides`): the
    /// search would have the room reach as many, a corner for two (PR 3.15).
    pub sides: u8,
    /// A terrace on the roof of the storey below, open to the sky (PR 5.7).
    pub sky: bool,
}

/// A wish about two rooms.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Link {
    pub a: usize,
    pub b: usize,
    pub rel: AdjacencyRule,
}

/// The rooms of the plan and the wishes between them.
#[derive(Clone, Debug)]
pub struct Program {
    pub rooms: Vec<Room>,
    pub links: Vec<Link>,
    pub levels: usize,
    /// How far an outside wall and a partition come into the rooms from their axes, mm (PR 4.9).
    pub half: [i64; 2],
    /// How far an outside wall goes out from its axis with all that covers it, mm.
    pub out: i64,
    /// How the storeys were chosen: `rules`, `agent`.
    pub zoned_by: &'static str,
    /// The terrace that waits for the yard of an L (PR 5.7): on no storey while the rooms
    /// are cut.
    pub yard_terrace: Option<usize>,
    /// The terraces on the roofs of the wings of a U (PR 5.7), beside its upper storey: on no
    /// storey while the rooms are cut.
    pub wing_terraces: Vec<usize>,
}

impl Program {
    /// With a corridor beside the hall on every storey that has `corridor_from` rooms to
    /// enter or more and no corridor (PR 5.7): of a storey cut in two parts it serves the one
    /// the hall does not reach.
    pub fn with_corridors(mut self, w: &crate::weights::Parts) -> Program {
        let d = kind_data(RoomKind::Corridor);
        for l in 0..self.levels {
            let on: Vec<&Room> = self.rooms.iter().filter(|r| r.level == l).collect();
            let doors = on.iter().filter(|r| !r.circulation && !r.open).count();
            if doors < w.corridor_from || on.iter().any(|r| r.kind == RoomKind::Corridor) {
                continue;
            }
            let sum: f64 = on.iter().map(|r| r.target).sum();
            let next = self.rooms.iter().map(|r| r.id.number() + 1).max();
            let [least, most] = w.corridor_share;
            self.rooms.push(Room {
                id: SpcId::new(next.unwrap_or(1)),
                kind: RoomKind::Corridor,
                name: d.name(sikkatu_model::lang::current()).to_string(),
                level: l,
                target: (least * sum).max(d.area_m2.target),
                min: d.area_m2.min,
                max: (most * sum).max(d.area_m2.max),
                min_w: w.corridor_mm.max(d.min_width_mm),
                added: true,
                open: false,
                wet: false,
                public: false,
                private: false,
                circulation: true,
                daylight: false,
                entry: false,
                corridor: false,
                ensuite_of: None,
                grow: true,
                void_of: None,
                facade: None,
                sides: 0,
                sky: false,
            });
        }
        self
    }

    /// With the first terrace of a one-storey house kept for its yard (PR 5.7).
    pub fn with_yard(mut self) -> Program {
        if self.levels == 1 {
            let open = |r: &Room| r.kind == RoomKind::Terrace;
            self.yard_terrace = self.rooms.iter().position(open);
            if let Some(t) = self.yard_terrace {
                self.rooms[t].level = usize::MAX;
            }
        }
        self
    }

    /// With the two terraces on the roofs of the wings of a U (PR 5.7): those of the brief of `p`
    /// that are not to be on the lowest storey, and added ones; and with so many rooms on its
    /// lower storey that they fill the wings.
    pub fn with_wings(mut self, p: &Project, w: &crate::weights::Weights) -> Program {
        let low = |i: usize| {
            let r = p.brief.program.get(i);
            r.is_some_and(|r| r.level == ProgramLevel::Index(0))
        };
        let of = (0..self.rooms.len()).filter(|&i| self.rooms[i].kind == RoomKind::Terrace);
        self.wing_terraces = of.filter(|&i| !low(i)).take(2).collect();
        let d = kind_data(RoomKind::Terrace);
        while self.wing_terraces.len() < 2 {
            let next = self.rooms.iter().map(|r| r.id.number() + 1).max();
            self.wing_terraces.push(self.rooms.len());
            self.rooms.push(Room {
                id: SpcId::new(next.unwrap_or(1)),
                kind: RoomKind::Terrace,
                name: d.name(sikkatu_model::lang::current()).to_string(),
                level: usize::MAX,
                target: d.area_m2.target,
                min: 0.0,
                max: 1e6,
                min_w: 0,
                added: true,
                open: true,
                wet: false,
                public: false,
                private: false,
                circulation: false,
                daylight: false,
                entry: false,
                corridor: false,
                ensuite_of: None,
                grow: false,
                void_of: None,
                facade: None,
                sides: 0,
                sky: true,
            });
        }
        for &t in &self.wing_terraces.clone() {
            self.rooms[t].level = usize::MAX;
            self.rooms[t].sky = true;
        }
        self.fill_wings(p, w);
        self
    }

    /// Moves rooms the brief leaves on no storey of its own to the lower one of a U while the
    /// rooms there cannot fill the bar and the least wings: a room to work in, a store room, a
    /// bathroom where the lower storey has none, a bedroom while two are left upstairs.
    fn fill_wings(&mut self, p: &Project, w: &crate::weights::Weights) {
        let k = w.search.k;
        let [bar, wings] = crate::wings::least_m2(w);
        let free = |r: &Room, i: usize| {
            let said = p.brief.program.get(i).map(|x| &x.level);
            let fixed = matches!(said, None | Some(ProgramLevel::Index(_)));
            !r.added && r.ensuite_of.is_none() && !fixed
        };
        loop {
            let sum = |l: usize, f: &dyn Fn(&Room) -> f64| -> f64 {
                let on = self
                    .rooms
                    .iter()
                    .filter(|r| r.level == l && r.void_of.is_none());
                on.map(f).sum()
            };
            let grown = |r: &Room| if r.grow { r.target * 1.35 } else { r.target }.max(r.min);
            let need = (sum(1, &|r| r.target) * k).max(bar) + wings;
            if sum(0, &|r| grown(r).min(r.max.max(r.target))) * k >= need {
                return;
            }
            let on = |k: RoomKind, l: usize| {
                let of = self.rooms.iter().filter(|r| r.kind == k && r.level == l);
                of.count()
            };
            let washes = on(RoomKind::Bathroom, 0) + on(RoomKind::Toilet, 0) > 0;
            let bound = |i: usize| {
                let of = |l: &&Link| l.rel == AdjacencyRule::Must && (l.a == i || l.b == i);
                self.links.iter().any(|l| of(&l))
            };
            let owned = |i: usize| self.rooms.iter().any(|r| r.ensuite_of == Some(i));
            let worth = |i: &usize| {
                let r = &self.rooms[*i];
                if r.level != 1 || !free(r, *i) || bound(*i) || owned(*i) {
                    return None;
                }
                match r.kind {
                    RoomKind::Bedroom if on(RoomKind::Bedroom, 1) > 2 => Some(3),
                    RoomKind::Bedroom => None,
                    RoomKind::Bathroom if !washes && on(RoomKind::Bathroom, 1) > 1 => Some(2),
                    RoomKind::Bathroom => None,
                    RoomKind::Utility | RoomKind::Storage | RoomKind::Toilet => Some(1),
                    k if self.rooms[*i].void_of.is_none() && k != RoomKind::Stair => Some(0),
                    _ => None,
                }
            };
            let next = (0..self.rooms.len()).filter_map(|i| Some((worth(&i)?, i)));
            let Some((_, i)) = next.min() else {
                return;
            };
            self.rooms[i].level = 0;
        }
    }

    /// The band a room takes part in the sharing of a floor with: its own, except the
    /// stair, which keeps its target (a stair does not grow with the house).
    pub fn band(&self, i: usize) -> (f64, f64, f64) {
        let r = &self.rooms[i];
        if r.kind == RoomKind::Stair || r.void_of.is_some() {
            (r.target, r.target, r.target)
        } else {
            (r.target, r.min, r.max)
        }
    }

    /// Two rooms with no wall between them: the stair and a room one passes through
    /// (`hub_kinds` of `data/plan_rules.json`), into which the stair opens.
    pub fn merged(&self, a: usize, b: usize) -> bool {
        plan_rules().merged(self.rooms[a].kind, self.rooms[b].kind)
    }

    pub fn on_level(&self, l: usize) -> Vec<usize> {
        (0..self.rooms.len())
            .filter(|&i| self.rooms[i].level == l && self.rooms[i].void_of.is_none())
            .collect()
    }

    /// The rooms of storey `l` with the openings over the rooms two storeys high below
    /// it ([`Room::void_of`]): what the search cuts the storey into.
    pub fn cut_on_level(&self, l: usize) -> Vec<usize> {
        (0..self.rooms.len())
            .filter(|&i| self.rooms[i].level == l)
            .collect()
    }

    /// The opening of storey `l` over a room two storeys high below it, if any.
    pub fn voids_on(&self, l: usize) -> Vec<usize> {
        (0..self.rooms.len())
            .filter(|&i| self.rooms[i].level == l && self.rooms[i].void_of.is_some())
            .collect()
    }

    /// The index of the stair room of storey `l`.
    pub fn stair_on(&self, l: usize) -> Option<usize> {
        self.on_level(l)
            .into_iter()
            .find(|&i| self.rooms[i].kind == RoomKind::Stair)
    }
}

/// The height from floor to floor of the storeys of a new plan: the one the brief names,
/// else `storey_height_mm` of `data/plan_rules.json` (PR 3.15); in a U more where the rooms under
/// its terraces, whose slabs lie lower, would be too low (PR 5.7).
pub fn storey_height_mm(p: &Project) -> i64 {
    if let Some(h) = &p.brief.storey_height_mm {
        return h.value.0;
    }
    let usual = plan_rules().storey_height_mm;
    let shape = p.brief.footprint.as_ref().map(|f| f.value.shape);
    if shape != Some(FootprintShape::U) {
        return usual;
    }
    usual.max(crate::terrace::storey_mm(p))
}

/// The side of the outline a facade of the brief is: the front is the side of the
/// entrance `entry`, the back the one opposite.
pub fn facade_side(f: Facade, entry: Side) -> Side {
    let opposite = |s: Side| match s {
        Side::N => Side::S,
        Side::S => Side::N,
        Side::E => Side::W,
        Side::W => Side::E,
    };
    match f {
        Facade::N => Side::N,
        Facade::E => Side::E,
        Facade::S => Side::S,
        Facade::W => Side::W,
        Facade::Front => entry,
        Facade::Back => opposite(entry),
    }
}

/// Why the program cannot be zoned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ZoningError {
    pub reason: &'static str,
    pub detail: String,
}

fn ground_kind(k: RoomKind) -> bool {
    matches!(
        k,
        RoomKind::Living
            | RoomKind::Dining
            | RoomKind::Kitchen
            | RoomKind::Toilet
            | RoomKind::Utility
            | RoomKind::Storage
            | RoomKind::Terrace
            | RoomKind::Carport
            | RoomKind::Hall
            | RoomKind::Corridor
    )
}

/// The language of the names a plan adds (halls, storeys, types of walls and openings):
/// that of the project, or of the rooms of its model when it has no brief (PR 3.16).
pub fn lang_of(p: &Project) -> Lang {
    let said = p.brief.lang.is_some() || !p.brief.program.is_empty();
    let names: String = p.arch.spaces.iter().map(|s| s.name.as_str()).collect();
    if said || !names.chars().any(char::is_alphabetic) {
        lang::of_project(p)
    } else {
        Lang::of(&names)
    }
}

/// The rooms, their storeys and the wishes of the brief of `p`, with the stair and the
/// hall the planner adds.
pub fn program(p: &Project, agent: Option<&Zoning>) -> Result<Program, ZoningError> {
    let rules = plan_rules();
    let n = p
        .brief
        .levels_count
        .as_ref()
        .map_or(1, |l| usize::from(l.value))
        .max(1);
    let ids: BTreeMap<&str, usize> = p
        .brief
        .program
        .iter()
        .enumerate()
        .map(|(i, r)| (r.id.as_str(), i))
        .collect();
    let mut chosen: BTreeMap<usize, usize> = BTreeMap::new();
    if let Some(z) = agent {
        for zr in &z.rooms {
            let Some(&i) = ids.get(zr.id.as_str()) else {
                return Err(ZoningError {
                    reason: "zoning-room-unknown",
                    detail: zr.id.to_string(),
                });
            };
            if usize::from(zr.level) >= n {
                return Err(ZoningError {
                    reason: "zoning-level-out",
                    detail: zr.id.to_string(),
                });
            }
            chosen.insert(i, usize::from(zr.level));
        }
    }
    let entry = crate::footprint::entry_side(p);
    let mut rooms: Vec<Room> = p
        .brief
        .program
        .iter()
        .map(|r| {
            let a = &r.area_m2.value;
            let d = kind_data(r.kind);
            Room {
                id: r.id.clone(),
                kind: r.kind,
                name: r.name.clone(),
                level: usize::MAX,
                target: a.target.0,
                min: a.min.0,
                max: a.max.0,
                min_w: room_min_width_mm(r),
                added: false,
                open: rules.is_open(r.kind),
                wet: d.wet,
                public: rules.public_kinds.contains(&r.kind),
                private: rules.private_kinds.contains(&r.kind),
                circulation: rules.is_circulation(r.kind),
                daylight: r
                    .daylight
                    .as_ref()
                    .map_or(kind_data(r.kind).needs_daylight, |d| d.value),
                entry: false,
                corridor: false,
                ensuite_of: r
                    .ensuite_of
                    .as_ref()
                    .and_then(|e| ids.get(e.as_str()).copied()),
                grow: may_grow(r),
                void_of: None,
                facade: r
                    .glazing
                    .as_ref()
                    .and_then(|g| g.value.side)
                    .map(|f| facade_side(f, entry)),
                sides: r.glazing.as_ref().and_then(|g| g.value.sides).unwrap_or(0),
                sky: false,
            }
        })
        .collect();
    // Storeys: the brief, then the agent, then the rules.
    for (i, r) in p.brief.program.iter().enumerate() {
        if let ProgramLevel::Index(l) = r.level {
            rooms[i].level = usize::from(l);
        } else if let Some(&l) = chosen.get(&i) {
            rooms[i].level = l;
        }
    }
    let zoned_by = if chosen.is_empty() { "rules" } else { "agent" };
    let open = |rooms: &Vec<Room>, i: usize| rooms[i].level == usize::MAX;
    let free: Vec<usize> = (0..rooms.len()).filter(|&i| open(&rooms, i)).collect();
    // The rooms the brief binds (`must`, an ensuite and its bedroom) share a wall, so a
    // storey: a room with no storey yet follows the one it is bound to (PR 3.15).
    let musts: Vec<(usize, usize)> = p
        .brief
        .program
        .iter()
        .enumerate()
        .flat_map(|(i, r)| {
            r.adjacent
                .iter()
                .filter(|a| a.rel == AdjacencyRule::Must)
                .filter_map(|a| ids.get(a.to.as_str()).copied())
                .chain(rooms[i].ensuite_of)
                .map(move |j| (i, j))
                .collect::<Vec<_>>()
        })
        .collect();
    let follow = |rooms: &mut Vec<Room>| loop {
        let mut moved = false;
        for &(a, b) in &musts {
            for (x, y) in [(a, b), (b, a)] {
                if rooms[y].level == usize::MAX && rooms[x].level != usize::MAX {
                    rooms[y].level = rooms[x].level;
                    moved = true;
                }
            }
        }
        if !moved {
            break;
        }
    };
    if n == 1 {
        for &i in &free {
            rooms[i].level = 0;
        }
    } else {
        follow(&mut rooms);
        for &i in &free {
            if ground_kind(rooms[i].kind) && open(&rooms, i) {
                rooms[i].level = 0;
            }
        }
        follow(&mut rooms);
        // Bedrooms upstairs, to the upper storey with the fewest so far.
        for &i in &free {
            if rooms[i].kind == RoomKind::Bedroom && open(&rooms, i) {
                let l = (1..n)
                    .min_by_key(|&l| {
                        let beds = rooms
                            .iter()
                            .filter(|r| r.level == l && r.kind == RoomKind::Bedroom)
                            .count();
                        (beds, l)
                    })
                    .unwrap_or(1);
                rooms[i].level = l;
                follow(&mut rooms);
            }
        }
        // Ensuite bathrooms with their bedrooms.
        for &i in &free {
            if let Some(b) = rooms[i].ensuite_of {
                if open(&rooms, i) && !open(&rooms, b) {
                    rooms[i].level = rooms[b].level;
                }
            }
        }
        // Other bathrooms: one downstairs for guests when there are two or more and
        // the ground storey has none, the rest where the bedrooms are.
        let baths: Vec<usize> = free
            .iter()
            .copied()
            .filter(|&i| rooms[i].kind == RoomKind::Bathroom && open(&rooms, i))
            .collect();
        let ground_wet = rooms
            .iter()
            .any(|r| r.level == 0 && matches!(r.kind, RoomKind::Bathroom | RoomKind::Toilet));
        let mut rest = baths.as_slice();
        if baths.len() >= 2 && !ground_wet {
            rooms[baths[0]].level = 0;
            follow(&mut rooms);
            rest = &baths[1..];
        }
        for &i in rest {
            if !open(&rooms, i) {
                continue;
            }
            let l = (0..n)
                .max_by_key(|&l| {
                    let beds = rooms
                        .iter()
                        .filter(|r| r.level == l && r.kind == RoomKind::Bedroom)
                        .count();
                    let have = rooms
                        .iter()
                        .filter(|r| r.level == l && r.kind == RoomKind::Bathroom)
                        .count();
                    // Most bedrooms per bathroom; the lower storey on a tie.
                    (beds * 100 / (have + 1), n - l)
                })
                .unwrap_or(0);
            rooms[i].level = l;
            follow(&mut rooms);
        }
        // The rest to the storey with the least area so far.
        for &i in &free {
            if open(&rooms, i) {
                let l = (0..n)
                    .min_by(|&a, &b| {
                        let s = |l| -> f64 {
                            rooms
                                .iter()
                                .filter(|r| r.level == l)
                                .map(|r| r.target)
                                .sum()
                        };
                        s(a).total_cmp(&s(b)).then(a.cmp(&b))
                    })
                    .unwrap_or(0);
                rooms[i].level = l;
                follow(&mut rooms);
            }
        }
    }
    let mut links: Vec<Link> = Vec::new();
    for (i, r) in p.brief.program.iter().enumerate() {
        for a in &r.adjacent {
            if let Some(&j) = ids.get(a.to.as_str()) {
                links.push(Link {
                    a: i.min(j),
                    b: i.max(j),
                    rel: a.rel,
                });
            }
        }
        if let Some(b) = rooms[i].ensuite_of {
            links.push(Link {
                a: i.min(b),
                b: i.max(b),
                rel: AdjacencyRule::Must,
            });
        }
    }
    // Added rooms: their ids follow the counter of the model.
    let mut next = p
        .meta
        .next_id
        .get("spc")
        .copied()
        .unwrap_or(1)
        .max(rooms.iter().map(|r| r.id.number() + 1).max().unwrap_or(1));
    let t = plan_texts();
    if n >= 2 {
        let shapes = stair_shapes(storey_height_mm(p));
        let s = &rules.stair;
        for l in 0..n {
            rooms.push(Room {
                id: SpcId::new(next),
                kind: RoomKind::Stair,
                name: t.stair_name.clone(),
                level: l,
                target: s.target_m2.max(shapes.min_m2()),
                min: shapes.min_m2(),
                max: s.max_m2,
                min_w: shapes.straight.0,
                added: true,
                open: false,
                wet: false,
                public: false,
                private: false,
                circulation: true,
                daylight: false,
                entry: false,
                corridor: false,
                ensuite_of: None,
                grow: true,
                void_of: None,
                facade: None,
                sides: 0,
                sky: false,
            });
            next += 1;
        }
    }
    let named_hall = rooms
        .iter()
        .any(|r| matches!(r.kind, RoomKind::Hall | RoomKind::Corridor));
    if !named_hall {
        let h = &rules.hall;
        let hd = kind_data(RoomKind::Hall);
        for l in 0..n {
            let on: Vec<&Room> = rooms.iter().filter(|r| r.level == l).collect();
            // A storey of a house with a stair always gets a hall at its stair (a
            // landing upstairs, the entrance hall below); the one storey of a house
            // without a stair from `from_rooms` rooms on.
            if n < 2 && on.len() < h.from_rooms {
                continue;
            }
            let sum: f64 = on.iter().map(|r| r.target).sum();
            let part = |share: f64| share / (1.0 - share) * sum;
            // The shares of the floor, but never below the smallest hall of its kind and
            // with play up to its usual size on a small storey.
            let min = part(h.share.min).max(hd.area_m2.min);
            let target = part(h.share.target).max(min);
            // With four rooms or more to enter, the hall may run through the storey as a
            // corridor: up to `corridor_share` of the floor.
            let doors = on.iter().filter(|r| !r.circulation && !r.open).count();
            let corridor = doors >= 4;
            let max = part(h.share.max).max(hd.area_m2.max).max(target);
            rooms.push(Room {
                id: SpcId::new(next),
                kind: RoomKind::Hall,
                name: if l == 0 {
                    t.hall_name.clone()
                } else {
                    t.hall_up_name.clone()
                },
                level: l,
                target,
                min,
                max,
                min_w: hd.min_width_mm,
                added: true,
                open: false,
                wet: false,
                public: true,
                private: false,
                circulation: true,
                daylight: false,
                entry: false,
                corridor,
                ensuite_of: None,
                grow: true,
                void_of: None,
                facade: None,
                sides: 0,
                sky: false,
            });
            next += 1;
        }
    }
    // The entrance: into the hall of the ground storey, else the living room, else the
    // first common room.
    let ground: Vec<usize> = (0..rooms.len()).filter(|&i| rooms[i].level == 0).collect();
    let pick = [
        RoomKind::Hall,
        RoomKind::Corridor,
        RoomKind::Living,
        RoomKind::Dining,
    ]
    .iter()
    .find_map(|k| ground.iter().copied().find(|&i| rooms[i].kind == *k))
    .or_else(|| {
        ground
            .iter()
            .copied()
            .find(|&i| rooms[i].public && !rooms[i].open)
    })
    .or_else(|| ground.iter().copied().find(|&i| !rooms[i].open));
    if let Some(i) = pick {
        rooms[i].entry = true;
    }
    // Wishes of good practice: the kitchen by the dining room or the living room, the
    // stair by the hall.
    let find = |rooms: &Vec<Room>, k: RoomKind, l: usize| {
        (0..rooms.len()).find(|&i| rooms[i].kind == k && rooms[i].level == l)
    };
    for l in 0..n {
        let kitchen = find(&rooms, RoomKind::Kitchen, l);
        let dining = find(&rooms, RoomKind::Dining, l);
        let living = find(&rooms, RoomKind::Living, l);
        let hall = find(&rooms, RoomKind::Hall, l).or(find(&rooms, RoomKind::Corridor, l));
        let stair = find(&rooms, RoomKind::Stair, l);
        let mut add = |a: Option<usize>, b: Option<usize>| {
            if let (Some(a), Some(b)) = (a, b) {
                let (a, b) = (a.min(b), a.max(b));
                if !links.iter().any(|k| k.a == a && k.b == b) {
                    links.push(Link {
                        a,
                        b,
                        rel: AdjacencyRule::Prefer,
                    });
                }
            }
        };
        add(kitchen, dining.or(living));
        add(dining, living);
        add(stair, hall.or(living));
    }
    // A room two storeys high (a second light) on a storey with one above: the floor
    // above it stays open (PR 3.15).
    for (i, r) in p.brief.program.iter().enumerate() {
        let high = r.double_height.as_ref().is_some_and(|d| d.value);
        let l = rooms[i].level;
        if high && l + 1 < n {
            rooms.push(Room {
                // Never a room of the model: an id no model reaches.
                id: SpcId::new(u64::from(u32::MAX)),
                kind: RoomKind::Other,
                name: String::new(),
                level: l + 1,
                target: rooms[i].target,
                min: 0.0,
                max: 1e6,
                min_w: 0,
                added: true,
                open: false,
                wet: false,
                public: false,
                private: false,
                circulation: false,
                daylight: false,
                entry: false,
                corridor: false,
                ensuite_of: None,
                grow: false,
                void_of: Some(i),
                facade: None,
                sides: 0,
                sky: false,
            });
        }
    }
    links.sort_by_key(|l| (l.a, l.b, l.rel as u8));
    links.dedup();
    let made = sikkatu_model::walls::made(p);
    Ok(Program {
        rooms,
        links,
        levels: n,
        half: made.inside_mm(),
        out: made.out_mm(),
        zoned_by,
        yard_terrace: None,
        wing_terraces: Vec::new(),
    })
}
