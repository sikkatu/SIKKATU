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
#[serde(deny_unknown_fields)]
pub struct KindData {
    pub name_ru: String,
    pub name_en: String,
    #[serde(rename = "name_zh-CN")]
    pub name_zh_cn: String,
    pub name_th: String,
    #[serde(rename = "name_es-MX")]
    pub name_es_mx: String,
    pub habitable: bool,
    pub wet: bool,
    pub needs_daylight: bool,
    pub area_m2: AreaBand,
    pub min_width_mm: i64,
    pub door_width_mm: Option<i64>,
    pub use_class: UseClass,
}

/// Which part of the area of a house a room is in (PR 5.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UseClass {
    /// Rooms to live in.
    Living,
    /// The kitchen, bathrooms, storage.
    Service,
    /// What one passes through.
    Circulation,
    /// Under the sky or without walls.
    Open,
    Other,
}

impl UseClass {
    pub const ALL: [UseClass; 5] = [
        UseClass::Living,
        UseClass::Service,
        UseClass::Circulation,
        UseClass::Open,
        UseClass::Other,
    ];

    /// Its name in the data.
    pub fn as_str(self) -> &'static str {
        match self {
            UseClass::Living => "living",
            UseClass::Service => "service",
            UseClass::Circulation => "circulation",
            UseClass::Open => "open",
            UseClass::Other => "other",
        }
    }
}

impl KindData {
    /// The name in the language `l` (PR 3.17).
    pub fn name(&self, l: crate::Lang) -> &str {
        match l {
            crate::Lang::Ru => &self.name_ru,
            crate::Lang::En => &self.name_en,
            crate::Lang::ZhCn => &self.name_zh_cn,
            crate::Lang::Th => &self.name_th,
            crate::Lang::EsMx => &self.name_es_mx,
        }
    }
}

/// Areas of a kind, m².
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AreaBand {
    pub min: f64,
    pub target: f64,
    pub max: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct KindsFile {
    #[allow(dead_code)]
    note: String,
    kinds: BTreeMap<String, KindData>,
}

/// The kinds of rooms by their name in JSON (`living`, `bedroom`).
pub fn kinds() -> &'static BTreeMap<String, KindData> {
    static K: OnceLock<BTreeMap<String, KindData>> = OnceLock::new();
    K.get_or_init(|| {
        let f: KindsFile = serde_json::from_str(include_str!("../../data/room_kinds.json"))
            .expect("data/room_kinds.json: note and kinds");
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

/// Rooms too long for their width, which the generator does not make (PR 3.16): one drawn
/// by the user in a sketch stays as drawn.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TunnelRule {
    /// The most widths a room may be long.
    pub aspect: f64,
    /// The same for a storeroom, a wardrobe or a laundry, used along one side.
    pub store_aspect: f64,
    /// A bathroom longer than `bath_mm` may be this many of its widths long.
    pub bath_aspect: f64,
    pub bath_mm: i64,
}

impl TunnelRule {
    /// Whether a room of `kind`, `w` by `d` mm between its walls, is a tunnel. Halls,
    /// corridors and stairs may be long.
    pub fn is(&self, kind: RoomKind, w: i64, d: i64) -> bool {
        let long = w.max(d);
        let ratio = long as f64 / w.min(d).max(1) as f64;
        match kind {
            RoomKind::Hall | RoomKind::Corridor | RoomKind::Stair => false,
            RoomKind::Storage | RoomKind::Utility => ratio > self.store_aspect,
            RoomKind::Bathroom | RoomKind::Toilet => {
                ratio > self.aspect || long > self.bath_mm && ratio > self.bath_aspect
            }
            _ => ratio > self.aspect,
        }
    }
}

/// The shapes of the opening over a room two storeys high (PR 3.16).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SecondLight {
    /// The share of the room below the storey above is reckoned to leave open before the
    /// search: the floors of a house of a given area grow by it.
    pub expected_share: f64,
    /// A gallery or a balcony leaves at least this share of the opening.
    pub least_share: f64,
    /// The width of a gallery between the lines of its walls.
    pub gallery_mm: i64,
    /// How much deeper than a gallery a deep one is at least.
    pub deeper_mm: i64,
    /// The sides of a balcony in a corner, as shares of those of the opening at most.
    pub corner_share: f64,
    /// The least side of a balcony in a corner.
    pub balcony_mm: i64,
    /// The least side of each part of the opening.
    pub least_side_mm: i64,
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
    /// A one-storey house of so much is worth two wings round a yard: the user is asked
    /// about its shape, and one of the variants is an L (PR 5.7).
    pub yard_from_m2: f64,
    /// A house of two storeys of so much is worth two wings of one storey with terraces on their
    /// roofs: a U (PR 5.7).
    pub wings_from_m2: f64,
    pub off_target_share: f64,
    pub door_mm: i64,
    /// The height of the wall that guards a gallery along the opening over a room two
    /// storeys high (PR 3.15; SP 55.13330.2016, clause 8.3: not below 0.9 m).
    pub gallery_guard_mm: i64,
    pub second_light: SecondLight,
    pub room_aspect_ok: f64,
    pub tunnel: TunnelRule,
    pub circulation_max_share: f64,
    pub hall: HallRule,
    pub stair: StairRule,
    pub open_kinds: Vec<RoomKind>,
    pub circulation_kinds: Vec<RoomKind>,
    pub public_kinds: Vec<RoomKind>,
    pub private_kinds: Vec<RoomKind>,
    pub hub_kinds: Vec<RoomKind>,
    pub entered_from: Vec<EnteredFrom>,
    pub area_fill: AreaFill,
}

/// How the rooms grow when the house of the brief is larger than its rooms (PR 3.15):
/// each room that may grow by `1 + g * weight` of its kind, at most `cap` times.
#[derive(Clone, Debug, Deserialize)]
pub struct AreaFill {
    pub kinds: Vec<KindGrowth>,
}

/// How a kind of room grows in [`AreaFill`]; a kind not listed does not grow.
#[derive(Clone, Debug, Deserialize)]
pub struct KindGrowth {
    pub kind: RoomKind,
    pub weight: f64,
    pub cap: f64,
}

impl AreaFill {
    fn of(&self, k: RoomKind) -> Option<&KindGrowth> {
        self.kinds.iter().find(|g| g.kind == k)
    }

    /// At most how many times its area a room of kind `k` may grow: one for a kind that
    /// does not grow.
    pub fn cap(&self, k: RoomKind) -> f64 {
        self.of(k).map_or(1.0, |g| g.cap.max(1.0))
    }

    /// The factor each room grows by so that the targets of the rooms reach `need_m2`:
    /// `1 + g * weight` of its kind, at most its `cap`, one `g` for all; the rooms are
    /// (kind, target, whether it may grow). Ones when the targets reach `need_m2`
    /// already; every room that may grow at its cap when even that is not enough.
    pub fn factors(&self, rooms: &[(RoomKind, f64, bool)], need_m2: f64) -> Vec<f64> {
        let at = |g: f64| -> Vec<f64> {
            rooms
                .iter()
                .map(|&(k, _, grow)| match self.of(k) {
                    Some(kg) if grow => (1.0 + g * kg.weight).min(kg.cap.max(1.0)),
                    _ => 1.0,
                })
                .collect()
        };
        let total = |f: &[f64]| -> f64 { rooms.iter().zip(f).map(|(r, f)| r.1 * f).sum() };
        if total(&at(0.0)) >= need_m2 {
            return at(0.0);
        }
        let (mut lo, mut hi) = (0.0f64, 1.0f64);
        while total(&at(hi)) < need_m2 && hi < 1e6 {
            lo = hi;
            hi *= 2.0;
        }
        if total(&at(hi)) < need_m2 {
            return at(hi);
        }
        for _ in 0..60 {
            let mid = 0.5 * (lo + hi);
            if total(&at(mid)) < need_m2 {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        at(hi)
    }
}

/// Whether room `r` of the brief may grow past its area when the house is larger than
/// its rooms ([`AreaFill`]): not when the user named its area "about" or "at most" (the
/// least area below the target) or it came from a sketch or a file; "at least" may.
pub fn may_grow(r: &crate::ProgramRoom) -> bool {
    let a = &r.area_m2.value;
    match r.area_m2.source {
        crate::Source::User { .. } => a.min.0 >= a.target.0,
        crate::Source::Sketch { .. } | crate::Source::File { .. } => false,
        _ => true,
    }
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
    yard_from_m2: f64,
    wings_from_m2: f64,
    off_target_share: f64,
    door_mm: i64,
    gallery_guard_mm: i64,
    second_light: SecondLight,
    room_aspect_ok: f64,
    tunnel: TunnelRule,
    circulation_max_share: f64,
    hall: HallRule,
    open_kinds: Vec<RoomKind>,
    circulation_kinds: Vec<RoomKind>,
    public_kinds: Vec<RoomKind>,
    private_kinds: Vec<RoomKind>,
    hub_kinds: Vec<RoomKind>,
    entered_from: Vec<EnteredFrom>,
    area_fill: AreaFill,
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
            yard_from_m2: f.yard_from_m2,
            wings_from_m2: f.wings_from_m2,
            off_target_share: f.off_target_share,
            door_mm: f.door_mm,
            gallery_guard_mm: f.gallery_guard_mm,
            second_light: f.second_light,
            room_aspect_ok: f.room_aspect_ok,
            tunnel: f.tunnel,
            circulation_max_share: f.circulation_max_share,
            hall: f.hall,
            stair: stair_rules().clone(),
            open_kinds: f.open_kinds,
            circulation_kinds: f.circulation_kinds,
            public_kinds: f.public_kinds,
            private_kinds: f.private_kinds,
            hub_kinds: f.hub_kinds,
            entered_from: f.entered_from,
            area_fill: f.area_fill,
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
/// maximum. The factor is the middle of the two numbers next to each other between which the sum
/// passes `actual_m2`, so the same rooms give the same bits everywhere, whatever the way to them.
/// The generator of plans asks for it a million times: nothing is allocated on the way.
pub fn fair_targets(rooms: &[(f64, f64, f64)], actual_m2: f64) -> Vec<f64> {
    let share = |s: f64, &(t, lo, hi): &(f64, f64, f64)| (t * s).max(lo).min(hi);
    let at = |s: f64| -> Vec<f64> { rooms.iter().map(|r| share(s, r)).collect() };
    let total = |s: f64| -> f64 { rooms.iter().map(|r| share(s, r)).sum() };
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
    // Between two bends of the sum it is a straight line: the point where that line passes the
    // area, a few times over, is within a hair of the factor.
    let mut near = 1.0f64.min(hi);
    for _ in 0..2 * rooms.len() {
        let (mut bound, mut free) = (0.0, 0.0);
        for r in rooms {
            let v = r.0 * near;
            if v > r.1 && v < r.2 {
                free += r.0;
            } else {
                bound += share(near, r);
            }
        }
        let next = (actual_m2 - bound) / free;
        if free <= 0.0 || next <= lo || next >= hi || next == near {
            break;
        }
        near = next;
    }
    // So much of it on both sides; where the area is not between them, the whole way.
    const HAIR: f64 = 1e-13;
    let (a, b) = (near * (1.0 - HAIR), near * (1.0 + HAIR));
    if near > top * 1e-6 && lo < a && total(a) < actual_m2 {
        lo = a;
    }
    if near > top * 1e-6 && b < hi && total(b) >= actual_m2 {
        hi = b;
    }
    for _ in 0..80 {
        let mid = 0.5 * (lo + hi);
        let was = if total(mid) < actual_m2 {
            core::mem::replace(&mut lo, mid)
        } else {
            core::mem::replace(&mut hi, mid)
        };
        if was == mid {
            break;
        }
    }
    at(0.5 * (lo + hi))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A bathroom of 1.7 by 11 m is a tunnel, one of 1.7 by 4.8 m is not; a long hall and
    /// a wardrobe along a wall may be.
    #[test]
    fn a_long_narrow_bathroom_is_a_tunnel() {
        let t = plan_rules().tunnel;
        assert!(t.is(RoomKind::Bathroom, 1700, 11_000));
        assert!(t.is(RoomKind::Bathroom, 8000, 2100));
        assert!(t.is(RoomKind::Bathroom, 2500, 7000));
        assert!(!t.is(RoomKind::Bathroom, 1550, 4600));
        assert!(!t.is(RoomKind::Bathroom, 5200, 2600));
        assert!(t.is(RoomKind::Bedroom, 2600, 9800));
        assert!(!t.is(RoomKind::Storage, 7300, 1600));
        assert!(!t.is(RoomKind::Corridor, 1200, 9000));
    }

    /// The quick way to the factor gives the bits of the slow one, that halves its interval eighty
    /// times.
    #[test]
    fn the_shares_are_those_of_the_slow_way() {
        let slow = |rooms: &[(f64, f64, f64)], actual: f64| -> Vec<f64> {
            let at = |s: f64| -> Vec<f64> {
                let share = |&(t, lo, hi): &(f64, f64, f64)| (t * s).max(lo).min(hi);
                rooms.iter().map(share).collect()
            };
            let total = |s: f64| -> f64 { at(s).iter().sum() };
            let of = rooms.iter().filter(|r| r.0 > 0.0).map(|r| r.2 / r.0);
            let (mut lo, mut hi) = (0.0f64, of.fold(1.0, f64::max));
            if total(hi) <= actual {
                return at(hi);
            }
            if total(lo) >= actual {
                return at(lo);
            }
            for _ in 0..80 {
                let mid = 0.5 * (lo + hi);
                if total(mid) < actual {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            at(0.5 * (lo + hi))
        };
        let mut seed = 7u64;
        let mut any = |lo: f64, hi: f64| {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            lo + (hi - lo) * (seed >> 11) as f64 / (1u64 << 53) as f64
        };
        for k in 0..20_000 {
            let n = 1 + k % 9;
            let rooms: Vec<(f64, f64, f64)> = (0..n)
                .map(|_| {
                    let t = any(1.0, 60.0);
                    // Some are bound to their own size, as a stair is.
                    match any(0.0, 1.0) < 0.15 {
                        true => (t, t, t),
                        false => (t, t * any(0.2, 1.0), t * any(1.0, 2.6)),
                    }
                })
                .collect();
            let least: f64 = rooms.iter().map(|r| r.1).sum();
            let most: f64 = rooms.iter().map(|r| r.2).sum();
            let mut areas = vec![any(least * 0.9, most * 1.1), any(least, most)];
            // Where a room comes to its bound, and where all have their targets.
            areas.push(rooms.iter().map(|r| r.0).sum());
            let bend = rooms[0].2 / rooms[0].0;
            areas.push(rooms.iter().map(|r| (r.0 * bend).max(r.1).min(r.2)).sum());
            for area in areas {
                let (a, b) = (fair_targets(&rooms, area), slow(&rooms, area));
                let bits = |v: &[f64]| v.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
                assert_eq!(bits(&a), bits(&b), "{rooms:?} in {area}");
            }
        }
    }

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

    /// A house larger than its rooms: the rooms that may grow do, each by its weight and
    /// no more than the cap of its kind (`area_fill`, PR 3.15).
    #[test]
    fn the_rooms_grow_to_the_house_within_their_caps() {
        let fill = &plan_rules().area_fill;
        assert_eq!(fill.cap(RoomKind::Living), 2.0);
        assert_eq!(fill.cap(RoomKind::Bathroom), 1.5);
        // Kinds that do not grow: the stair, the toilet, the open rooms.
        for k in [RoomKind::Stair, RoomKind::Toilet, RoomKind::Terrace] {
            assert_eq!(fill.cap(k), 1.0, "{k:?}");
        }
        let rooms = [
            (RoomKind::Living, 20.0, true),
            (RoomKind::Bedroom, 14.0, true),
            (RoomKind::Bathroom, 5.0, true),
            (RoomKind::Stair, 8.0, false),
            (RoomKind::Bedroom, 14.0, false),
        ];
        let total = |f: &[f64]| -> f64 { rooms.iter().zip(f).map(|(r, f)| r.1 * f).sum() };
        // Enough already: nothing grows.
        assert_eq!(fill.factors(&rooms, 50.0), vec![1.0; 5]);
        // 61 to 75: one g for all, the living room by 1 + g, the bedroom by 1 + 0.8 g,
        // the bathroom by 1 + 0.25 g; the stair and the bedroom that may not grow stay.
        let f = fill.factors(&rooms, 75.0);
        assert!((total(&f) - 75.0).abs() < 1e-6, "{f:?}");
        let g = f[0] - 1.0;
        assert!((f[1] - (1.0 + 0.8 * g)).abs() < 1e-9 && (f[2] - (1.0 + 0.25 * g)).abs() < 1e-9);
        assert_eq!((f[3], f[4]), (1.0, 1.0));
        // Far too little: every room that may grow at its cap.
        assert_eq!(fill.factors(&rooms, 500.0), vec![2.0, 2.0, 1.5, 1.0, 1.0]);
    }

    /// A room the user named "about" or "at most" keeps its area; one named "at least"
    /// may grow, and so does one of the defaults; one of a sketch keeps its own.
    #[test]
    fn what_the_user_named_does_not_grow() {
        let room = |min: f64, target: f64, source: crate::Source| crate::ProgramRoom {
            id: crate::SpcId::new(1),
            kind: RoomKind::Bedroom,
            name: "bedroom".into(),
            level: crate::ProgramLevel::Any(crate::AnyLevel::Any),
            area_m2: crate::Fact::new(
                crate::AreaRange {
                    min: crate::Real(min),
                    target: crate::Real(target),
                    max: crate::Real(target * 1.5),
                },
                source,
            ),
            min_width_mm: None,
            adjacent: Vec::new(),
            daylight: None,
            glazing: None,
            ensuite_of: None,
            double_height: None,
            contour: None,
        };
        let user = || crate::Source::User {
            op: std::num::NonZeroU64::new(1).unwrap(),
            quote: "about 14 m2".into(),
        };
        assert!(!may_grow(&room(12.0, 14.0, user())));
        assert!(may_grow(&room(14.0, 14.0, user())));
        let default = crate::Source::Default {
            rule: "room_kinds".into(),
        };
        assert!(may_grow(&room(8.0, 14.0, default)));
        let sketch = crate::Source::Sketch {
            file: "a.dxf".into(),
            handle: "1F".into(),
        };
        assert!(!may_grow(&room(14.0, 14.0, sketch)));
    }
}
