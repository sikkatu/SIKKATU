// SPDX-License-Identifier: AGPL-3.0-or-later
//! How much air a house needs (PR 8.4): what is drawn out of the kitchen and of the bathrooms and
//! what comes into the rooms people live in, by `data/norms/sp-ru/mep/vent.json`.
//!
//! There are fans only where air is drawn out; it comes in by openings in the walls of the living
//! rooms. So as much comes in as is drawn out, and the rooms share it as the norm shares it
//! ([`coming_in`]). The devices and their places are not chosen here.

use std::sync::OnceLock;

use serde::Deserialize;
use serde_json::Value;
use sikkatu_model::mep::FixtureKind;
use sikkatu_model::{Project, RoomKind, Space, SpcId};

use crate::heat::data::{cited, Number};

#[derive(Clone, Copy, Debug, Deserialize)]
struct Extract {
    kitchen: Number,
    kitchen_gas: Number,
    one: Number,
    combined: Number,
}

#[derive(Clone, Copy, Debug, Deserialize)]
struct Idle {
    lived: Number,
    other: Number,
}

#[derive(Clone, Copy, Debug, Deserialize)]
struct Supply {
    per_h: f64,
    person_m3_h: f64,
    crowded_m2: f64,
    m3_h_m2: f64,
}

#[derive(Clone, Copy, Debug, Deserialize)]
struct Norm {
    extract_m3_h: Extract,
    idle_per_h: Idle,
    supply: Supply,
}

fn norm() -> &'static Norm {
    static N: OnceLock<Norm> = OnceLock::new();
    N.get_or_init(|| {
        let read = |text: &str| -> Result<Norm, String> {
            let v: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
            cited(&v)?;
            serde_json::from_value(v).map_err(|e| e.to_string())
        };
        read(include_str!("../../data/norms/sp-ru/mep/vent.json"))
            .unwrap_or_else(|e| panic!("data/norms/sp-ru/mep/vent.json: {e}"))
    })
}

/// Whether a room is one with walls round it that air is kept in.
pub fn indoors(kind: RoomKind) -> bool {
    !matches!(kind, RoomKind::Terrace | RoomKind::Carport)
}

/// How many people live in the house and whether the user has said it: else one in every
/// bedroom and one more.
pub fn people(p: &Project) -> (u32, bool) {
    if let Some(n) = &p.brief.occupants {
        return (u32::from(n.value), true);
    }
    let bedrooms = p.arch.spaces.iter();
    let bedrooms = bedrooms.filter(|s| s.kind == RoomKind::Bedroom).count();
    (bedrooms as u32 + 1, false)
}

/// How many people a room is for: a bedroom by its beds, two in the largest and then one in each
/// until all have one, a study for one, a living room for all of them; without one they sit
/// where they eat, and at last in the kitchen.
pub fn places(p: &Project) -> Vec<(SpcId, u32)> {
    let (all, _) = people(p);
    let mut beds: Vec<(&Space, u32)> = p
        .arch
        .spaces
        .iter()
        .filter(|s| s.kind == RoomKind::Bedroom)
        .map(|s| (s, 0))
        .collect();
    beds.sort_by(|(a, _), (b, _)| {
        let by_area = b.net_area_m2.0.total_cmp(&a.net_area_m2.0);
        by_area.then_with(|| a.id.cmp(&b.id))
    });
    let mut left = all;
    let count = beds.len();
    let mut at = 0;
    while left > 0 && count > 0 {
        // The largest one takes two at once.
        let take = if at == 0 { left.min(2) } else { 1 };
        beds[at % count].1 += take;
        left -= take;
        at += 1;
    }
    let sits = [RoomKind::Living, RoomKind::Dining, RoomKind::Kitchen];
    let sits = sits
        .into_iter()
        .find(|k| p.arch.spaces.iter().any(|s| s.kind == *k));
    let lived = p.arch.spaces.iter().filter_map(|s| match s.kind {
        RoomKind::Office => Some((s.id.clone(), 1)),
        k if Some(k) == sits => Some((s.id.clone(), all)),
        _ => None,
    });
    let mut out: Vec<(SpcId, u32)> = beds.into_iter().map(|(s, n)| (s.id.clone(), n)).collect();
    out.extend(lived);
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// The air of a room, m³/h.
#[derive(Clone, Debug, PartialEq)]
pub struct Flow {
    pub room: SpcId,
    /// Comes in from outside.
    pub supply: f64,
    /// Is drawn out while the fan works.
    pub extract: f64,
    /// Goes through it when no fan does.
    pub idle: f64,
}

/// How high the air of a room stands, m: its storey less the floor and the ceiling.
fn high_m(p: &Project, s: &Space) -> f64 {
    let level = p.levels.iter().find(|l| l.id == s.level);
    level.map_or(2.7, |l| (l.height_mm.0 as f64 / 1000.0 - 0.3).max(2.0))
}

/// What the norm asks for every room, in the order of the model.
pub fn required_flows(p: &Project) -> Vec<Flow> {
    let n = norm();
    let inside: Vec<&Space> = p.arch.spaces.iter().filter(|s| indoors(s.kind)).collect();
    let area: f64 = inside.iter().map(|s| s.net_area_m2.0).sum();
    let (all, _) = people(p);
    let crowded = area < n.supply.crowded_m2 * f64::from(all);
    let places = places(p);
    let gas = p.mep.inputs.gas_hob.as_ref().is_some_and(|g| g.value);
    let kinds_in = |s: &Space| {
        let said = p.mep.inputs.fixtures.iter().find(|f| f.room == s.id);
        said.map(|f| f.kinds.value.clone())
    };
    let one = |s: &&Space| {
        let m2 = s.net_area_m2.0;
        let m3 = m2 * high_m(p, s);
        let washes = |k: &FixtureKind| matches!(k, FixtureKind::Bath | FixtureKind::Shower);
        let extract = match s.kind {
            RoomKind::Kitchen if gas => n.extract_m3_h.kitchen_gas.v,
            RoomKind::Kitchen => n.extract_m3_h.kitchen.v,
            RoomKind::Toilet => n.extract_m3_h.one.v,
            // One with a toilet and a bath, unless the user has said what stands there.
            RoomKind::Bathroom => match kinds_in(s) {
                Some(k) if !(k.contains(&FixtureKind::Wc) && k.iter().any(washes)) => {
                    n.extract_m3_h.one.v
                }
                _ => n.extract_m3_h.combined.v,
            },
            _ => 0.0,
        };
        let supply = if !s.kind.habitable() {
            0.0
        } else if crowded {
            n.supply.m3_h_m2 * m2
        } else {
            let of = places.iter().find(|(id, _)| *id == s.id);
            let people = of.map_or(0.0, |(_, n)| f64::from(*n));
            (n.supply.per_h * m3).max(n.supply.person_m3_h * people)
        };
        let idle = match s.kind.habitable() {
            true => n.idle_per_h.lived.v,
            false => n.idle_per_h.other.v,
        };
        Flow {
            room: s.id.clone(),
            supply,
            extract,
            idle: idle * m3,
        }
    };
    inside.iter().map(one).collect()
}

/// What comes into every room from outside, m³/h, in the order of `flows`: as much in all as the
/// fans draw out or the people of the house need, whichever is more, shared as the norm shares it.
pub fn coming_in(p: &Project, flows: &[Flow]) -> Vec<f64> {
    let (all, _) = people(p);
    let need = f64::from(all) * norm().supply.person_m3_h;
    let out: f64 = flows.iter().map(|f| f.extract).sum();
    let asked: f64 = flows.iter().map(|f| f.supply).sum();
    if asked <= 0.0 {
        return vec![0.0; flows.len()];
    }
    let times = out.max(need) / asked;
    flows.iter().map(|f| f.supply * times).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sikkatu_model::mep::RoomFixtures;
    use sikkatu_model::{from_json_str, Fact, Real, Source};

    fn flat() -> Project {
        from_json_str(include_str!("../../tests/mep/loads/ld04/project.json")).unwrap()
    }

    fn fact<T>(value: T) -> Fact<T> {
        let reason = "test".to_string();
        Fact::new(value, Source::Assumption { reason })
    }

    fn room<'a>(p: &'a mut Project, name: &str) -> &'a mut Space {
        let of = p.arch.spaces.iter_mut();
        of.into_iter().find(|s| s.name == name).unwrap()
    }

    fn flow(p: &Project, name: &str) -> Flow {
        let at = p.arch.spaces.iter().position(|s| s.name == name).unwrap();
        let id = &p.arch.spaces[at].id;
        required_flows(p)
            .into_iter()
            .find(|f| &f.room == id)
            .unwrap()
    }

    /// The rows of the norm, each by its number.
    #[test]
    fn every_room_has_the_air_of_its_row() {
        let mut p = flat();
        assert_eq!(flow(&p, "Kitchen").extract, 100.0, "gas");
        p.mep.inputs.gas_hob = Some(fact(false));
        assert_eq!(flow(&p, "Kitchen").extract, 60.0);
        p.mep.inputs.gas_hob = None;
        assert_eq!(flow(&p, "Kitchen").extract, 60.0);
        // A bathroom has a toilet in it unless the user has said what stands there.
        assert_eq!(flow(&p, "Bathroom").extract, 50.0);
        let id = room(&mut p, "Bathroom").id.clone();
        for (kinds, air) in [
            (vec![FixtureKind::Washbasin, FixtureKind::Shower], 25.0),
            (vec![FixtureKind::Wc, FixtureKind::Washbasin], 25.0),
            (vec![FixtureKind::Wc, FixtureKind::Bath], 50.0),
        ] {
            p.mep.inputs.fixtures = vec![RoomFixtures {
                room: id.clone(),
                kinds: fact(kinds.clone()),
            }];
            assert_eq!(flow(&p, "Bathroom").extract, air, "{kinds:?}");
        }
        room(&mut p, "Bathroom").kind = RoomKind::Toilet;
        assert_eq!(flow(&p, "Bathroom").extract, 25.0);
        // 42 m2 for two: thirty for each of them, by their beds.
        assert_eq!(flow(&p, "Bedroom").supply, 60.0);
        assert_eq!(flow(&p, "Hall").supply, 0.0);
        // For three it is less than twenty each: three for a square metre.
        p.brief.occupants = Some(fact(3));
        assert!((flow(&p, "Bedroom").supply - 3.0 * 12.81375).abs() < 1e-9);
        // A large room for one changes a third of its air in an hour: 2.5 m high under a ceiling.
        p.brief.occupants = Some(fact(1));
        let living = room(&mut p, "Kitchen");
        (living.kind, living.net_area_m2) = (RoomKind::Living, Real(100.0));
        assert!((flow(&p, "Kitchen").supply - 0.35 * 100.0 * 2.5).abs() < 1e-9);
        // While no fan works.
        assert!((flow(&p, "Kitchen").idle - 0.2 * 250.0).abs() < 1e-9);
        assert!((flow(&p, "Hall").idle - 0.5 * 6.23125 * 2.5).abs() < 1e-9);
    }

    /// Nothing blows the air in: as much of it comes as is drawn out, or as the people need.
    #[test]
    fn as_much_comes_in_as_goes_out() {
        let mut p = flat();
        let sum = |p: &Project| coming_in(p, &required_flows(p)).iter().sum::<f64>();
        assert!((sum(&p) - 150.0).abs() < 1e-9);
        p.arch.spaces.retain(|s| s.kind == RoomKind::Bedroom);
        assert!((sum(&p) - 60.0).abs() < 1e-9);
        // A store alone has nowhere to take it in.
        p.arch.spaces[0].kind = RoomKind::Storage;
        assert_eq!(sum(&p), 0.0);
    }

    #[test]
    fn people_have_beds_and_a_place_to_sit() {
        let mut p = flat();
        let of = |p: &Project| -> Vec<(String, u32)> {
            let name = |id: &SpcId| {
                p.arch
                    .spaces
                    .iter()
                    .find(|s| &s.id == id)
                    .unwrap()
                    .name
                    .clone()
            };
            places(p).iter().map(|(id, n)| (name(id), *n)).collect()
        };
        let both = |a: u32, b: u32| vec![("Bedroom".to_string(), a), ("Kitchen".to_string(), b)];
        // Without a living room they sit in the kitchen.
        assert_eq!(of(&p), both(2, 2));
        p.brief.occupants = Some(fact(5));
        assert_eq!(of(&p), both(5, 5));
        p.brief.occupants = None;
        assert_eq!(people(&p), (2, false));
        room(&mut p, "Hall").kind = RoomKind::Living;
        assert_eq!(of(&p), [("Bedroom".into(), 2), ("Hall".into(), 2)]);
        // Two in the largest bedroom, and one in each of the others in turn.
        room(&mut p, "Hall").kind = RoomKind::Bedroom;
        room(&mut p, "Kitchen").kind = RoomKind::Bedroom;
        p.brief.occupants = Some(fact(5));
        let beds = of(&p);
        assert_eq!(
            beds,
            [
                ("Bedroom".into(), 1),
                ("Hall".into(), 1),
                ("Kitchen".into(), 3)
            ]
        );
    }
}
