// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the generator of plans builds from and the check `plan` judges by, besides the
//! rules of `program`: the types of walls (`data/walls.json`), the doors and the rules
//! of openings, windows sized to the project (`data/openings.json`), the roofs
//! (`data/roof.json`), the plan from a sketch (`data/sketch_plan.json`), and how a stair
//! splits into flights. Read once; the same numbers everywhere. The thresholds of the norms are the rules of the norm package
//! (`data/rules/<package>.json`); a test of `sikkatu-verify` holds these numbers to them.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::Deserialize;

use crate::lang::{object, ByLang, TextFile};
use crate::model::{Masonry, OpeningKind, OpeningMaterial, Operation, RoofKind, StairKind};
use crate::program::stair_rules;
use crate::walls::{Facing, FrameOf, Insulation};

/// One type of wall of `data/walls.json`.
#[derive(Clone, Debug, Deserialize)]
pub struct WallData {
    /// `external` or `internal`.
    pub key: String,
    /// `{t}` stands for the thickness.
    pub name_ru: String,
    pub name_en: String,
    pub thickness_mm: i64,
    /// What it is taken to be built of until the user says.
    pub material: Masonry,
    pub infill_gap: bool,
}

/// What a wall may be built of (`data/walls.json`).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WallMaterial {
    /// Of the whole wall with its plaster: for its weight.
    pub density_kg_m3: f64,
    /// The heat it conducts as it stands in a wall, W/(m K).
    pub lambda_w_mk: f64,
    /// No wall is thinner or thicker: such a number is a slip or another unit.
    pub least_mm: i64,
    pub most_mm: i64,
    /// How thick it is where nobody has said it; none: as the type of the wall has it.
    #[serde(default)]
    pub usual_mm: Option<i64>,
    /// How thick it is usually made, for the user to choose from.
    #[serde(default)]
    pub made_mm: Vec<i64>,
}

/// What a kind of insulation weighs and conducts, where nobody has named a product (PR 4.9).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InsulationData {
    pub density_kg_m3: f64,
    pub lambda_w_mk: f64,
    /// How thick its slabs usually are; every product has sizes of its own.
    pub made_mm: Vec<i64>,
    /// Whether it burns: then it has no place in the draught behind a facing on a frame.
    #[serde(default)]
    pub burns: bool,
}

/// How thick the insulation of a wall is.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InsulationMm {
    pub least: i64,
    pub most: i64,
    pub usual: InsulationUsual,
    /// What is left of it in front of the columns, where nobody has said how thick it is.
    pub over_columns: i64,
}

/// Half the size of the smallest column and half the width of the narrowest beam.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FrameHalf {
    pub column: i64,
    pub beam: i64,
}

/// Where nobody has said it: where it never snows and where it does.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InsulationUsual {
    pub warm: i64,
    pub snow: i64,
}

/// The air behind a facing: how much of it there usually is, and how much there has to be for it
/// to move. It goes by the facing and not by how thick the wall and its insulation are.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GapData {
    pub mm: i64,
    pub least_mm: i64,
}

/// No gap is narrower or wider: such a number is a slip or another unit.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GapLimits {
    pub least: i64,
    pub most: i64,
}

/// What holds a facing that hangs in front of a wall: rails, and brackets that reach through the
/// insulation to the wall.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FrameData {
    /// All of it by the square metre of the facade.
    pub kg_m2: f64,
    /// The lengths its brackets are usually sold in; none where it is of battens.
    pub brackets_mm: Vec<i64>,
    /// Brackets by the square metre.
    pub per_m2: f64,
    /// What a bracket is of times its section: how it conducts along itself, W m/K.
    pub bar_w_m_k: f64,
    /// Over the conductivity of the wall it stands on: how hard the heat comes together at it.
    pub spread: f64,
    /// All other resistance to the heat on its way out by a bracket, K/W.
    pub rest_k_w: f64,
}

/// What the rails and the brackets of such a frame need.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BracketData {
    /// The thinnest concrete common anchors are put into, and the thinnest there are plugs for.
    pub concrete_mm: i64,
    pub plugs_mm: i64,
    /// How far they reach without a check of their own.
    pub reach_mm: i64,
    /// How deep the usual rails are, the thinnest first.
    pub rails_mm: Vec<i64>,
    /// A rail stays this far off the insulation.
    pub free_mm: i64,
    /// A rail slides in its bracket: by so much of its depth it stays in, and so far it comes
    /// out of it at least.
    pub in_mm: i64,
    pub out_mm: i64,
}

/// A facing (PR 4.9).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FacingData {
    /// `self`: it carries its own weight down to the foundation; `core`: it hangs on the wall.
    pub stands: String,
    pub mm: i64,
    pub least_mm: i64,
    pub most_mm: i64,
    pub density_kg_m3: f64,
    /// By the square metre where that is how it is sold, without what holds it.
    #[serde(default)]
    pub kg_m2: Option<f64>,
    pub lambda_w_mk: f64,
    /// None where it lies on what is behind it.
    #[serde(default)]
    pub gap: Option<GapData>,
    /// What it hangs on where nobody has said it; none where it needs nothing.
    #[serde(default)]
    pub frame: Option<FrameOf>,
}

/// An insulation of a known maker, by the maker's sheet.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Product {
    pub key: String,
    pub brand: String,
    pub name: String,
    pub of: Insulation,
    /// None where the sheet does not say it.
    pub density_kg_m3: Option<f64>,
    pub lambda_w_mk: f64,
    /// The thicknesses it is sold in.
    pub mm: Vec<i64>,
    /// Countries, by two letters.
    pub sold_in: Vec<String>,
    pub source: ProductSheet,
}

/// The sheet the numbers of a product are from.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProductSheet {
    pub doc: String,
    pub url: String,
    pub edition: String,
}

/// `data/walls.json`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WallsFile {
    #[allow(dead_code)]
    note: String,
    pub types: Vec<WallData>,
    pub materials: BTreeMap<Masonry, WallMaterial>,
    pub insulation: BTreeMap<Insulation, InsulationData>,
    pub insulation_mm: InsulationMm,
    pub gap_mm: GapLimits,
    pub frame_half_mm: FrameHalf,
    /// The widest opening a steel angle holds the facing over.
    pub facing_span_mm: i64,
    /// How high a facing stands without a joint and a support on every floor.
    pub facing_height_mm: i64,
    /// What carries a facing sags no more than by this part of its span: bricks crack.
    pub facing_sag_part: i64,
    /// How far beyond a facing the raft goes that it stands on.
    pub raft_beyond_mm: i64,
    pub frames: BTreeMap<FrameOf, FrameData>,
    pub brackets: BracketData,
    pub facings: BTreeMap<Facing, FacingData>,
    pub products: Vec<Product>,
}

/// The types of walls, read once.
pub fn wall_data() -> &'static WallsFile {
    static W: OnceLock<WallsFile> = OnceLock::new();
    W.get_or_init(|| {
        serde_json::from_str(include_str!("../../data/walls.json"))
            .expect("data/walls.json holds the types of walls")
    })
}

/// What the walls are taken to be built of until the user says.
pub fn default_masonry() -> Masonry {
    wall_data().types[0].material
}

/// The density of a wall of `kind` with its plaster, kg/m³ (PR 4.3).
pub fn wall_density(kind: Masonry) -> f64 {
    wall_data().materials[&kind].density_kg_m3
}

/// The word for `kind` in the current language: the grade of the material of the walls.
pub fn masonry_name(kind: Masonry) -> &'static str {
    static N: ByLang<BTreeMap<Masonry, String>> = ByLang::new();
    &object(TextFile::Texts, "masonry", &N)[&kind]
}

/// The word for a part of a wall in the current language (`wall_parts` of the texts): a kind of
/// insulation, `air`, `facing_brick`, the names of the two types of wall.
pub fn part_name(key: &str) -> &'static str {
    static N: ByLang<BTreeMap<String, String>> = ByLang::new();
    object(TextFile::Texts, "wall_parts", &N)
        .get(key)
        .unwrap_or_else(|| panic!("wall_parts has no {key}"))
}

/// One door or window of `data/openings.json`.
#[derive(Clone, Debug, Deserialize)]
pub struct OpeningData {
    pub key: String,
    pub kind: OpeningKind,
    pub width_mm: i64,
    pub height_mm: i64,
    pub sill_mm: i64,
    pub material: OpeningMaterial,
    pub operation: Operation,
    pub name_ru: String,
    pub name_en: String,
    #[serde(rename = "name_zh-CN")]
    pub name_zh_cn: String,
    pub name_th: String,
    #[serde(rename = "name_es-MX")]
    pub name_es_mx: String,
}

impl OpeningData {
    /// The name in the language `l` (PR 3.16).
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

/// `data/openings.json`: the rules of openings and the types the generator takes.
#[derive(Clone, Debug, Deserialize)]
pub struct OpeningRules {
    #[allow(dead_code)]
    note: String,
    /// The windows of a room that needs daylight, against the net area of its floor.
    pub daylight_ratio: f64,
    /// An opening keeps this far from the end of its wall and from every column on it.
    pub node_clear_mm: i64,
    /// A door outside keeps this far from an inward corner of the house: the end of a valley
    /// of the roof is above it (PR 5.7).
    pub valley_clear_mm: i64,
    /// Before the frame, the head of an opening keeps this far under the storey height.
    pub head_margin_mm: i64,
    pub door_head_mm: i64,
    /// A window of a room: its sill and head, and its least width.
    pub window_sill_mm: i64,
    pub window_head_mm: i64,
    pub window_min_mm: i64,
    /// The window of a wet or service room for the air: its area against the floor,
    /// and its height under the head.
    pub vent_ratio: f64,
    pub vent_height_mm: i64,
    /// The step of the sizes of a window, made to the size of the project.
    pub custom_step_mm: i64,
    /// The shortest side two rooms share without a wall that one can walk through.
    pub passage_min_mm: i64,
    /// Rooms no norm asks daylight for (PR 3.16): a room of kind `other` of this area or
    /// more has the windows of a living room where it has an outside wall; a hall or a
    /// corridor of this area or more one window of this width.
    pub other_lit_from_m2: f64,
    pub hall_lit_from_m2: f64,
    pub hall_window_mm: i64,
    pub types: Vec<OpeningData>,
}

impl OpeningRules {
    /// The type of `key`.
    pub fn by_key(&self, key: &str) -> &OpeningData {
        self.types
            .iter()
            .find(|t| t.key == key)
            .unwrap_or_else(|| panic!("data/openings.json has no type {key}"))
    }

    /// The door of `width` mm, else the narrowest wider one, else the widest.
    pub fn door(&self, width: i64) -> &OpeningData {
        let mut doors: Vec<&OpeningData> = self
            .types
            .iter()
            .filter(|t| t.kind == OpeningKind::Door && t.key.starts_with("door-"))
            .collect();
        doors.sort_by_key(|t| t.width_mm);
        doors
            .iter()
            .find(|t| t.width_mm >= width)
            .or(doors.last())
            .copied()
            .expect("data/openings.json has doors")
    }
}

/// The rules of openings, read once.
pub fn opening_rules() -> &'static OpeningRules {
    static O: OnceLock<OpeningRules> = OnceLock::new();
    O.get_or_init(|| {
        serde_json::from_str(include_str!("../../data/openings.json"))
            .expect("data/openings.json holds the doors, the windows and their rules")
    })
}

/// One kind of roof of `data/roof.json`.
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct RoofData {
    pub slope_deg: f64,
    pub overhang_mm: i64,
    pub thickness_mm: i64,
}

/// Where the eaves stop short of their usual overhang (PR 5.7).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EavesRules {
    pub step_mm: i64,
    /// The edge of a gable or hip roof keeps this far from the boundary of the plot.
    pub to_boundary_mm: i64,
    /// By country: how far from the wall the eaves may go without the setback being
    /// measured from them.
    pub into_setback_mm: BTreeMap<String, i64>,
    /// The underside of the eaves is at least so far above the openings of the storey.
    pub over_openings_mm: i64,
    /// The overhangs of the wishes for short and for long eaves without a number.
    pub short_mm: i64,
    pub long_mm: i64,
    /// The eye of a man at a window, above the floor: how much sky the eaves leave him.
    pub eye_mm: i64,
}

/// The band along the eaves with a slope of its own, where the user names no number for it.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EdgeRules {
    /// So much gentler than the middle, but not below `least_deg`: then half of the slope.
    pub less_deg: f64,
    pub least_deg: f64,
    /// Its width as a share of the way from the edge of the roof to its top, and the
    /// largest share of the way from the wall to the top it may take.
    pub width_share: f64,
    pub most_share: f64,
    /// The slope bends no nearer to the axis of the wall than that, whatever the user names: right
    /// beside what holds a rafter or a hip on the wall there is no room to join its two pieces.
    pub from_wall_mm: i64,
}

/// A family of coverings and the least slope it is laid on.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cover {
    pub key: String,
    pub from_deg: f64,
}

/// `data/roof.json`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoofRules {
    #[allow(dead_code)]
    note: String,
    pub default_kind: RoofKind,
    /// Over an outline that is no rectangle (PR 5.7).
    pub outline_kind: RoofKind,
    /// It goes over a slit in the outline narrower than this (PR 5.7).
    pub slit_mm: i64,
    pub kinds: BTreeMap<String, RoofData>,
    /// The sides of a house that differ by less than this share are taken as equal.
    pub square_share: f64,
    pub eaves: EavesRules,
    pub edge: EdgeRules,
    /// How far a slope the user has not named is lowered for the height he has, by whole
    /// degrees.
    pub least_deg: f64,
    /// The coverings, those for the steepest slopes first.
    pub covers: Vec<Cover>,
}

impl RoofRules {
    pub fn of(&self, k: RoofKind) -> RoofData {
        let key = match k {
            RoofKind::Flat => "flat",
            RoofKind::Shed => "shed",
            RoofKind::Gable => "gable",
            RoofKind::Hip => "hip",
        };
        *self
            .kinds
            .get(key)
            .unwrap_or_else(|| panic!("data/roof.json has no kind {key}"))
    }

    /// The coverings for a slope: the first that may be laid on it, `rolls` where only a
    /// rolled one may.
    pub fn cover(&self, slope_deg: f64) -> &str {
        let fits = |c: &&Cover| slope_deg >= c.from_deg;
        self.covers.iter().find(fits).map_or("rolls", |c| &c.key)
    }
}

/// The words of the plan from a sketch (Russian).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SketchPlanTexts {
    /// Why a change was made: `lattice`, `align`, `merge`, `added`, `clear`, `type`,
    /// `dropped`, `lengthen`.
    pub reasons: BTreeMap<String, String>,
    pub wall: String,
    pub opening: String,
    pub added_door: String,
    pub added_entry: String,
    pub added_window: String,
    pub dropped: String,
    pub dropped_far: String,
    pub dropped_narrow: String,
    pub stair: String,
    pub door: String,
    pub window: String,
    pub outside: String,
    pub explain: String,
    pub shift_line: String,
    pub shift_angle: String,
    pub shift_collapsed: String,
    pub way_move: String,
    pub way_split: String,
    pub way_tolerance: String,
    pub way_straighten: String,
    pub way_redraw: String,
    pub stair_named: String,
    pub stair_unnamed: String,
    pub stair_missing: String,
    pub stair_shape: String,
    pub stair_room: String,
    pub stair_short: String,
    pub way_longer: String,
    pub way_u: String,
    pub way_straight: String,
    pub way_stair_draw: String,
    pub way_stair_rect: String,
    pub way_stair_inside: String,
}

/// The plan from a sketch (`data/sketch_plan.json`): the tolerance of decision 23 and the
/// steps the sides, the openings and the areas of the brief keep to.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SketchPlanRules {
    #[allow(dead_code)]
    note: String,
    /// No side of the sketch moves farther.
    pub tolerance_mm: i64,
    pub lattice_mm: i64,
    /// Sides nearer to each other are one line of walls.
    pub merge_mm: i64,
    /// A side off an axis by no more than this is along it.
    pub ortho_deg: f64,
    /// A door or a window goes onto a wall of its storey no farther than this.
    pub opening_reach_mm: i64,
    pub opening_snap_mm: i64,
    /// An opening that would have to be narrower by more than this is not carried over.
    pub opening_max_resize_mm: i64,
}

/// The texts of the plan from a sketch (`data/texts_<lang>.json`, object `sketch_plan`)
/// in the language of the call (PR 3.17).
pub fn sketch_plan_texts() -> &'static SketchPlanTexts {
    static T: crate::lang::ByLang<SketchPlanTexts> = crate::lang::ByLang::new();
    crate::lang::object(crate::lang::TextFile::Texts, "sketch_plan", &T)
}

/// The plan from a sketch, read once.
pub fn sketch_plan_rules() -> &'static SketchPlanRules {
    static S: OnceLock<SketchPlanRules> = OnceLock::new();
    S.get_or_init(|| {
        serde_json::from_str(include_str!("../../data/sketch_plan.json"))
            .expect("data/sketch_plan.json fits SketchPlanRules")
    })
}

/// The kinds of roofs, read once.
pub fn roof_rules() -> &'static RoofRules {
    static R: OnceLock<RoofRules> = OnceLock::new();
    R.get_or_init(|| {
        serde_json::from_str(include_str!("../../data/roof.json"))
            .expect("data/roof.json holds the kinds of roofs")
    })
}

/// The risers of each flight of a stair of `kind` with `risers` risers over a storey of
/// `height_mm`: a U-shaped stair has two flights, the first the larger half; a straight
/// one as many flights in line as it takes to rise no more than `flight_rise_max_mm`
/// each and to have no more than `flight_risers_max` risers each (a stair of one flight
/// up to `flight_risers_max_single`), the risers shared as evenly as can be, the first
/// ones larger.
pub fn flights(kind: StairKind, risers: u32, height_mm: i64) -> Vec<u32> {
    let n = risers.max(1);
    let r = stair_rules();
    let parts = match kind {
        StairKind::UShape => 2,
        StairKind::Straight => {
            let max = r.flight_rise_max_mm.max(1);
            let by_rise = ((height_mm + max - 1) / max).max(1) as u32;
            let by_count = if n <= r.flight_risers_max_single {
                1
            } else {
                n.div_ceil(r.flight_risers_max.max(1))
            };
            by_rise.max(by_count).min(n)
        }
    };
    let base = n / parts;
    let extra = n % parts;
    (0..parts).map(|k| base + u32::from(k < extra)).collect()
}

/// How thick the concrete under the steps of a flight is, measured straight down, and a
/// landing: the IFC draws it and the loads weigh it.
pub const STAIR_WAIST_MM: i64 = 200;

/// How far the landing of a U-shaped stair goes into the wall that bears it.
pub const STAIR_BEARING_MM: i64 = 100;

/// The thinnest wall that bears it: 50 mm of the wall are left behind the landing.
pub const STAIR_WALL_LEAST_MM: i64 = STAIR_BEARING_MM + 50;

/// The length a stair takes along its run, and across it: a straight stair is its
/// treads (one less than the risers of each flight) and a landing as long as the stair
/// is wide between two flights; a U-shaped one is the treads of its longer flight and
/// the landing, and across it two flights and the gap between them.
pub fn stair_extent(
    kind: StairKind,
    risers: u32,
    tread_mm: i64,
    width_mm: i64,
    height_mm: i64,
) -> (i64, i64) {
    let f = flights(kind, risers, height_mm);
    match kind {
        StairKind::Straight => {
            let treads: i64 = f.iter().map(|&k| i64::from(k) - 1).sum();
            let landings = f.len() as i64 - 1;
            (treads * tread_mm + landings * width_mm, width_mm)
        }
        StairKind::UShape => {
            let longest = f.iter().map(|&k| i64::from(k) - 1).max().unwrap_or(0);
            (
                longest * tread_mm + width_mm,
                2 * width_mm + stair_rules().gap_mm,
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_data_loads() {
        let o = opening_rules();
        assert_eq!(o.daylight_ratio, 0.125);
        assert_eq!(o.door(700).width_mm, 700);
        assert_eq!(o.door(800).width_mm, 900);
        assert_eq!(o.window_head_mm - o.window_sill_mm, 1200);
        assert_eq!(o.by_key("entry").width_mm, 1000);
        let w = wall_data();
        assert_eq!(w.types[0].material, w.types[1].material);
        assert_eq!(wall_density(default_masonry()), 1200.0);
        for kind in Masonry::ALL {
            assert!(wall_density(kind) > 0.0);
            for l in crate::Lang::ALL {
                crate::lang::with(l, || assert!(!masonry_name(kind).is_empty()));
            }
        }
        let r = roof_rules();
        assert_eq!(r.of(RoofKind::Shed).slope_deg, 12.0);
        // The slopes the generator takes by itself bear what the weights say lies on them:
        // a sheet on a shed, concrete tiles on a gable and a hip.
        let cover = |k| r.cover(r.of(k).slope_deg);
        assert_eq!(cover(RoofKind::Shed), "sheets");
        assert_eq!(cover(RoofKind::Gable), "tiles");
        assert_eq!(cover(RoofKind::Hip), "tiles");
        assert_eq!((r.cover(8.0), r.cover(3.0)), ("seams", "rolls"));
    }

    #[test]
    fn flights_of_a_storey_of_3200() {
        // 17 risers: a U-shaped stair 9 + 8, a straight one two flights in line (it
        // rises over 3 m).
        assert_eq!(flights(StairKind::UShape, 17, 3200), vec![9, 8]);
        assert_eq!(flights(StairKind::Straight, 17, 3200), vec![9, 8]);
        assert_eq!(flights(StairKind::Straight, 15, 2900), vec![15]);
        assert_eq!(flights(StairKind::Straight, 20, 2900), vec![10, 10]);
        // 15 treads of 250 and a landing of 900; U: 8 treads and the landing, two
        // flights and the gap.
        assert_eq!(
            stair_extent(StairKind::Straight, 17, 250, 900, 3200),
            (4650, 900)
        );
        assert_eq!(
            stair_extent(StairKind::UShape, 17, 250, 900, 3200),
            (2900, 1900)
        );
        let s = crate::program::stair_shapes(3200);
        assert_eq!((s.risers, s.tread_mm), (17, 250));
    }
}
