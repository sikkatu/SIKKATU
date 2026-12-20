// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the generator of plans (`sikkatu-plan`) and the check `plan` (`sikkatu-verify`)
//! both read about the program: the kinds of rooms (`data/room_kinds.json`), the rules
//! of a plan (`data/plan_rules.json`), the smallest width of a room of the program and
//! the fair share of a room on its storey. Pure functions of the model and the data, so
//! the generator scores a variant with the same numbers the check judges it by.
//!
//! The fair share: the targets of the rooms of a storey, scaled together so they add up
//! to the area the rooms of that storey actually have, then held inside each room's
//! `min…max`. A room far from its fair share is out of proportion with the program (the
//! warning `room-area-off-target`), whatever the size the whole house came out.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::Deserialize;

use crate::model::{ProgramRoom, RoomKind, StairKind};

/// One kind of room of `data/room_kinds.json`.
#[derive(Clone, Debug, Deserialize)]
pub struct KindData {
    pub name_ru: String,
    pub name_en: String,
    pub habitable: bool,
    pub wet: bool,
    pub needs_daylight: bool,
    pub area_m2: AreaBand,
    pub min_width_mm: i64,
    pub door_width_mm: Option<i64>,
}

/// Areas of a kind, m².
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct AreaBand {
    pub min: f64,
    pub target: f64,
    pub max: f64,
}

#[derive(Deserialize)]
struct KindsFile {
    kinds: BTreeMap<String, KindData>,
}

/// The kinds of rooms by their name in JSON (`living`, `bedroom`).
pub fn kinds() -> &'static BTreeMap<String, KindData> {
    static K: OnceLock<BTreeMap<String, KindData>> = OnceLock::new();
    K.get_or_init(|| {
        let f: KindsFile = serde_json::from_str(include_str!("../../data/room_kinds.json"))
            .expect("data/room_kinds.json has kinds");
        f.kinds
    })
}

/// The name of a kind in JSON.
pub fn kind_name(k: RoomKind) -> &'static str {
    match k {
        RoomKind::Living => "living",
        RoomKind::Dining => "dining",
        RoomKind::Kitchen => "kitchen",
        RoomKind::Bedroom => "bedroom",
        RoomKind::Bathroom => "bathroom",
        RoomKind::Toilet => "toilet",
        RoomKind::Hall => "hall",
        RoomKind::Corridor => "corridor",
        RoomKind::Stair => "stair",
        RoomKind::Terrace => "terrace",
        RoomKind::Carport => "carport",
        RoomKind::Storage => "storage",
        RoomKind::Utility => "utility",
        RoomKind::Office => "office",
        RoomKind::Other => "other",
    }
}

/// The data of a kind.
pub fn kind_data(k: RoomKind) -> &'static KindData {
    kinds()
        .get(kind_name(k))
        .unwrap_or_else(|| panic!("data/room_kinds.json has no kind {}", kind_name(k)))
}

/// The smallest width of a room of the program by the inner faces of its walls: the
/// fact of the brief when there is one, else the kind's.
pub fn room_min_width_mm(r: &ProgramRoom) -> i64 {
    r.min_width_mm
        .as_ref()
        .map_or(kind_data(r.kind).min_width_mm, |f| f.value.0)
}

/// Areas of the added hall as shares of the floor area of its storey.
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Shares {
    pub min: f64,
    pub target: f64,
    pub max: f64,
}

/// When the planner adds a hall and how big.
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct HallRule {
    /// A storey with this many rooms or more gets a hall when the brief has neither a
    /// hall nor a corridor.
    pub from_rooms: usize,
    pub share: Shares,
    /// With four rooms or more to enter, the hall may take up to this share of the floor
    /// to run through the storey as a corridor.
    pub corridor_share: f64,
}

/// The numbers of the stairs the generator builds (`data/stairs.json`), within the
/// rules of the norm package that the check `plan` holds a stair to.
#[derive(Clone, Debug, Deserialize)]
pub struct StairRule {
    pub riser_max_mm: i64,
    pub tread_min_mm: i64,
    pub tread_step_mm: i64,
    /// The step of a person: `2 riser + tread` within these, for comfort.
    pub step_rule_mm: [i64; 2],
    /// Rise over tread at most.
    pub slope_max: f64,
    /// A flight rises at most this much; a landing then.
    pub flight_rise_max_mm: i64,
    /// Risers of a flight at most; of a stair of one flight.
    pub flight_risers_max: u32,
    pub flight_risers_max_single: u32,
    pub flight_width_mm: i64,
    /// Between the two flights of a U-shaped stair.
    pub gap_mm: i64,
    pub target_m2: f64,
    pub max_m2: f64,
}

/// The rules of a plan: `data/plan_rules.json` with the thicknesses of the walls the
/// generator builds (`data/walls.json`) and the numbers of a stair (`data/stairs.json`).
#[derive(Clone, Debug)]
pub struct PlanRules {
    pub lattice_mm: i64,
    pub storey_height_mm: i64,
    pub wall_external_mm: i64,
    pub wall_internal_mm: i64,
    pub open_space_share: f64,
    pub off_target_share: f64,
    pub door_mm: i64,
    pub room_aspect_ok: f64,
    pub circulation_max_share: f64,
    pub hall: HallRule,
    pub stair: StairRule,
    pub open_kinds: Vec<RoomKind>,
    pub circulation_kinds: Vec<RoomKind>,
    pub public_kinds: Vec<RoomKind>,
    pub private_kinds: Vec<RoomKind>,
    pub hub_kinds: Vec<RoomKind>,
    pub entered_from: Vec<EnteredFrom>,
}

/// A room of `kind` may be entered from a room of one of the kinds `from` that one does
/// not pass through (a pantry from the kitchen, a dressing room from the bedroom).
#[derive(Clone, Debug, Deserialize)]
pub struct EnteredFrom {
    pub kind: RoomKind,
    pub from: Vec<RoomKind>,
}

#[derive(Deserialize)]
struct PlanRulesFile {
    #[allow(dead_code)]
    note: String,
    lattice_mm: i64,
    storey_height_mm: i64,
    open_space_share: f64,
    off_target_share: f64,
    door_mm: i64,
    room_aspect_ok: f64,
    circulation_max_share: f64,
    hall: HallRule,
    open_kinds: Vec<RoomKind>,
    circulation_kinds: Vec<RoomKind>,
    public_kinds: Vec<RoomKind>,
    private_kinds: Vec<RoomKind>,
    hub_kinds: Vec<RoomKind>,
    entered_from: Vec<EnteredFrom>,
}

impl PlanRules {
    /// A terrace or a carport: a room without outside walls.
    pub fn is_open(&self, k: RoomKind) -> bool {
        self.open_kinds.contains(&k)
    }

    pub fn is_circulation(&self, k: RoomKind) -> bool {
        self.circulation_kinds.contains(&k)
    }

    /// A room one passes through: doors lead out of it, a stair opens into it.
    pub fn is_hub(&self, k: RoomKind) -> bool {
        self.hub_kinds.contains(&k)
    }

    /// Two rooms with no wall between them: a stair and a room one passes through, into
    /// which the stair opens. The generator, the edits and the check `plan` hold to it.
    pub fn merged(&self, a: RoomKind, b: RoomKind) -> bool {
        (a == RoomKind::Stair && self.is_hub(b)) || (b == RoomKind::Stair && self.is_hub(a))
    }

    /// A room the way to other rooms may run through: a hub, a hall, a corridor, a
    /// stair, a terrace or a carport. Every other room is entered from one of them, never
    /// through a bedroom, a bathroom or a kitchen; but for the rooms of
    /// [`PlanRules::enters_from`] and an ensuite bathroom from its bedroom.
    pub fn is_transit(&self, k: RoomKind) -> bool {
        self.is_hub(k) || self.is_circulation(k) || self.is_open(k)
    }

    /// A room of kind `to` may be entered from a room of kind `from` that one does not
    /// pass through (`entered_from` of `data/plan_rules.json`).
    pub fn enters_from(&self, from: RoomKind, to: RoomKind) -> bool {
        self.entered_from
            .iter()
            .any(|e| e.kind == to && e.from.contains(&from))
    }
}

/// The rules of a plan, read once.
pub fn plan_rules() -> &'static PlanRules {
    static R: OnceLock<PlanRules> = OnceLock::new();
    R.get_or_init(|| {
        let f: PlanRulesFile = serde_json::from_str(include_str!("../../data/plan_rules.json"))
            .expect("data/plan_rules.json holds the rules of a plan");
        let walls = crate::catalog::wall_data();
        let thick = |key: &str| {
            walls
                .types
                .iter()
                .find(|t| t.key == key)
                .map(|t| t.thickness_mm)
                .unwrap_or_else(|| panic!("data/walls.json has no type {key}"))
        };
        PlanRules {
            lattice_mm: f.lattice_mm,
            storey_height_mm: f.storey_height_mm,
            wall_external_mm: thick("external"),
            wall_internal_mm: thick("internal"),
            open_space_share: f.open_space_share,
            off_target_share: f.off_target_share,
            door_mm: f.door_mm,
            room_aspect_ok: f.room_aspect_ok,
            circulation_max_share: f.circulation_max_share,
            hall: f.hall,
            stair: stair_rules().clone(),
            open_kinds: f.open_kinds,
            circulation_kinds: f.circulation_kinds,
            public_kinds: f.public_kinds,
            private_kinds: f.private_kinds,
            hub_kinds: f.hub_kinds,
            entered_from: f.entered_from,
        }
    })
}

/// The numbers of a stair, read once.
pub fn stair_rules() -> &'static StairRule {
    #[derive(Deserialize)]
    struct File {
        #[allow(dead_code)]
        note: String,
        #[serde(flatten)]
        rule: StairRule,
    }
    static R: OnceLock<StairRule> = OnceLock::new();
    R.get_or_init(|| {
        let f: File = serde_json::from_str(include_str!("../../data/stairs.json"))
            .expect("data/stairs.json holds the numbers of a stair");
        f.rule
    })
}

/// The sizes a room of a stair must hold for a storey of `height_mm`: the straight
/// stair with a landing halfway and the U-shaped one, each as (short side, long side) by
/// the inner faces, and the tread. Risers: the fewest from the height over the highest
/// riser up; the tread is the smallest multiple of the step from the shortest tread that
/// keeps 2·riser + tread inside the rule, checked in whole numbers as `600 n <= 2 H + b n
/// <= 640 n`, and the stair no steeper than `slope_max`. The flights by
/// [`crate::catalog::flights`]; a landing is as long as the flight is wide.
pub fn stair_shapes(height_mm: i64) -> StairShapes {
    let s = stair_rules();
    // The fewest risers no higher than the most, with a tread of the step of a person
    // (2 rise + tread within the rule) no shorter than the least and not steeper than
    // the slope; whole millimetres: the tread in steps.
    let mut n = ((height_mm + s.riser_max_mm - 1) / s.riser_max_mm).max(1);
    let mut b = s.tread_min_mm;
    'risers: for _ in 0..40 {
        b = s.tread_min_mm;
        while 2 * height_mm + b * n <= s.step_rule_mm[1] * n {
            let steep = height_mm as f64 > s.slope_max * (b * n) as f64;
            if s.step_rule_mm[0] * n <= 2 * height_mm + b * n && !steep {
                break 'risers;
            }
            b += s.tread_step_mm;
        }
        n += 1;
    }
    let w = s.flight_width_mm;
    let ext = |k| crate::catalog::stair_extent(k, n as u32, b, w, height_mm);
    let (straight_len, straight_w) = ext(StairKind::Straight);
    let (u_len, u_w) = ext(StairKind::UShape);
    StairShapes {
        risers: n,
        tread_mm: b,
        straight: (straight_w, straight_len),
        u_shape: (u_w, u_len),
    }
}

/// See [`stair_shapes`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StairShapes {
    pub risers: i64,
    pub tread_mm: i64,
    pub straight: (i64, i64),
    pub u_shape: (i64, i64),
}

impl StairShapes {
    /// A room of `a` by `b` (inner faces) holds one of the two stairs and leaves no
    /// more than a landing of the flight's width at each end of it: the room of a stair
    /// is not a corridor.
    pub fn fits(&self, a: i64, b: i64) -> bool {
        let (s, l) = (a.min(b), a.max(b));
        let spare = 3 * self.straight.0;
        (s >= self.straight.0 && l >= self.straight.1 && l <= self.straight.1 + spare)
            || (s >= self.u_shape.0 && l >= self.u_shape.1 && l <= self.u_shape.1 + spare)
    }

    /// The smaller of the two areas, m².
    pub fn min_m2(&self) -> f64 {
        let a = self.straight.0 * self.straight.1;
        let b = self.u_shape.0 * self.u_shape.1;
        a.min(b) as f64 / 1e6
    }
}

/// The fair shares of the rooms of a storey: each target `(target, min, max)` scaled by
/// one factor and held inside its `min…max`, the factor chosen so the shares add up to
/// `actual_m2` (water filling: a room at its bound gives the rest to the others). Below
/// the sum of the minima every share is its minimum, above the sum of the maxima its
/// maximum. The factor is found by halving its interval a fixed number of times, so the
/// same numbers give the same bits everywhere.
pub fn fair_targets(rooms: &[(f64, f64, f64)], actual_m2: f64) -> Vec<f64> {
    let at = |s: f64| -> Vec<f64> {
        rooms
            .iter()
            .map(|&(t, lo, hi)| (t * s).max(lo).min(hi))
            .collect()
    };
    let total = |s: f64| -> f64 { at(s).iter().sum() };
    let (mut lo, mut hi) = (0.0f64, 1.0f64);
    let top: f64 = rooms
        .iter()
        .filter(|r| r.0 > 0.0)
        .map(|r| r.2 / r.0)
        .fold(1.0, f64::max);
    hi = hi.max(top);
    if total(hi) <= actual_m2 {
        return at(hi);
    }
    if total(lo) >= actual_m2 {
        return at(lo);
    }
    for _ in 0..80 {
        let mid = 0.5 * (lo + hi);
        if total(mid) < actual_m2 {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    at(0.5 * (lo + hi))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_has_its_data_and_the_rules_load() {
        for k in [
            RoomKind::Living,
            RoomKind::Dining,
            RoomKind::Kitchen,
            RoomKind::Bedroom,
            RoomKind::Bathroom,
            RoomKind::Toilet,
            RoomKind::Hall,
            RoomKind::Corridor,
            RoomKind::Stair,
            RoomKind::Terrace,
            RoomKind::Carport,
            RoomKind::Storage,
            RoomKind::Utility,
            RoomKind::Office,
            RoomKind::Other,
        ] {
            let d = kind_data(k);
            assert!(d.min_width_mm > 0 && d.area_m2.min <= d.area_m2.target);
            assert_eq!(d.habitable, k.habitable(), "{k:?}");
        }
        // The Thai widths of a bedroom and a corridor.
        assert_eq!(kind_data(RoomKind::Bedroom).min_width_mm, 2500);
        assert_eq!(kind_data(RoomKind::Corridor).min_width_mm, 1000);
        let r = plan_rules();
        assert!(r.is_open(RoomKind::Carport) && !r.is_open(RoomKind::Hall));
        assert!(r.is_circulation(RoomKind::Stair));
    }

    #[test]
    fn a_stair_of_3200() {
        // 16 risers of 200 mm leave 2 x 200 + 250 over 640: 17 risers of 188.2 mm,
        // 2 x 188.2 + 250 = 626.5 within the step of a person, the tread 250 (not steeper
        // than 1:1.25).
        let s = stair_shapes(3200);
        assert_eq!((s.risers, s.tread_mm), (17, 250));
        // Over 3 m: two flights of 9 and 8 risers and a landing; 15 treads.
        assert_eq!(s.straight, (900, 15 * 250 + 900));
        assert_eq!(s.u_shape, (1900, 8 * 250 + 900));
        assert!(s.fits(1900, 3000) && s.fits(5600, 900) && !s.fits(1800, 3400));
        // A strip along a whole house is a corridor, not the room of a stair.
        assert!(!s.fits(1200, 8000) && s.fits(1200, 7300));
        // A storey under 3 m has one flight.
        let low = stair_shapes(2800);
        assert_eq!((low.risers, low.tread_mm), (15, 250));
        assert_eq!(low.straight.1, (low.risers - 1) * low.tread_mm);
    }

    #[test]
    fn fair_shares_follow_the_floor() {
        let f = fair_targets(&[(20.0, 16.0, 40.0), (10.0, 8.0, 12.0)], 45.0);
        // The second stops at its maximum of 12; the first takes the rest, 33.
        assert!((f[0] - 33.0).abs() < 1e-9 && f[1] == 12.0, "{f:?}");
        let one = fair_targets(&[(10.0, 5.0, 20.0)], 10.0);
        assert!((one[0] - 10.0).abs() < 1e-9);
        // Beyond the bounds: every room at its minimum, or at its maximum.
        assert_eq!(fair_targets(&[(10.0, 5.0, 20.0)], 1.0), vec![5.0]);
        assert_eq!(fair_targets(&[(10.0, 5.0, 20.0)], 99.0), vec![20.0]);
    }
}
