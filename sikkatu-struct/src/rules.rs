// SPDX-License-Identifier: AGPL-3.0-or-later
//! The numbers the frame starts from (`data/struct_rules.json`). They are practice, not a
//! norm: the analysis changes the sizes afterwards. The spans at the top of the file are
//! also read by `sikkatu_model::frame`, which the generator of plans and the check `plan`
//! share.

use std::sync::OnceLock;

use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StructRules {
    #[allow(dead_code)]
    note: String,
    pub span_soft_mm: i64,
    pub span_hard_mm: i64,
    pub span_near_mm: i64,
    pub concrete: ConcreteRules,
    pub column: ColumnRules,
    pub beam: BeamRules,
    pub slab: SlabRules,
    pub roof: RoofRules,
    pub ground_floor: GroundFloorRules,
    pub grade_beam: BeamRules,
    pub cap: CapRules,
    pub raft: RaftRules,
    pub pile: PileRules,
    pub choice: ChoiceRules,
    pub loads: LoadRules,
    pub sizes: SizeRules,
}

/// The least classes of the package for the frame.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConcreteRules {
    pub class: String,
    pub rebar_class: String,
    pub density_kg_m3: f64,
    pub rebar_density_kg_m3: f64,
}

/// A square column: its side, its share of the design strength of the concrete under the
/// preliminary load, its free height in sides.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ColumnRules {
    pub side_min_mm: i64,
    pub step_mm: i64,
    pub stress_share: f64,
    pub free_height_sides: i64,
}

/// A beam: its depth is its span by `span_share`, its width its depth by `depth_to_width`
/// or the wall on it.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BeamRules {
    pub span_share: i64,
    pub step_mm: i64,
    pub h_min_mm: i64,
    pub b_min_mm: i64,
    pub depth_to_width: f64,
    /// How far a beam goes on through the air of a room two storeys high to a column.
    #[serde(default)]
    pub over_air_mm: i64,
    /// The longest end of a beam that hangs beyond its column.
    #[serde(default)]
    pub hang_mm: i64,
    /// So much is left under a beam over the floor, for people to walk there; none for the beams
    /// of a foundation.
    #[serde(default)]
    pub head_mm: i64,
}

/// A slab between beams: `one_way` by its short span without, with one and with two
/// continuous ends; `two_way` by its long clear span and the ratio of the spans.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SlabRules {
    pub one_way: [i64; 3],
    pub cantilever: i64,
    pub two_way: TwoWay,
    pub min_mm: i64,
    pub step_mm: i64,
    /// The widest strip left without a beam beside an opening.
    pub strip_mm: i64,
    /// The longest span of a slab along an edge of an opening without a beam.
    pub beside_mm: i64,
}

/// `ln (0.8 + fy / 1400) / (base + beta * ratio)`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TwoWay {
    pub base: f64,
    pub beta: f64,
    pub fy_mpa: f64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoofRules {
    /// Columns rise to a pitched roof that is at least so far above the storey.
    pub post_mm: i64,
    pub round_mm: i64,
}

/// The floor of the lowest storey: what lies on the concrete, and the slab on the ground
/// between separate caps.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GroundFloorRules {
    pub build_up_mm: i64,
    pub slab_mm: i64,
    pub bedding_mm: i64,
    /// The ground when the project does not say it.
    pub ground_z_mm: i64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CapRules {
    pub thickness_min_mm: i64,
    /// What the cap is thicker by than half the distance of its piles.
    pub over_half_spacing_mm: i64,
    pub overhang_min_mm: i64,
    pub overhang_sides: f64,
    /// How far it goes beyond the faces of its column.
    pub ledge_mm: i64,
    pub step_mm: i64,
    pub under_ground_mm: i64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RaftRules {
    pub thickness_mm: i64,
    pub overhang_mm: i64,
    /// The largest distance of two piles along an outside wall.
    pub pile_span_mm: i64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PileRules {
    /// The head of the pile in the concrete of the cap.
    pub into_cap_mm: i64,
    pub count_max: usize,
    pub length_max_mm: i64,
    pub length_min_mm: i64,
    /// What is cut off the head of a driven pile.
    pub cut_mm: i64,
    pub settlement_mm: f64,
    pub borehole_far_mm: i64,
}

/// When a raft is taken.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChoiceRules {
    pub weak_depth_mm: i64,
    /// The soil taken off the site before anything is built.
    pub strip_mm: i64,
    pub weak_il: f64,
    pub caps_share: f64,
    pub caps_gap_mm: i64,
    /// Words of a report about a raft, about a foundation without piles, and those that turn
    /// a sentence with them over.
    pub raft_words: Vec<String>,
    pub shallow_words: Vec<String>,
    pub not_words: Vec<String>,
}

/// The preliminary loads: the weights are those of `data/loads.json`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LoadRules {
    /// The inner supports of beams over several spans take more than their share.
    pub margin: f64,
}

/// The sizes a person may fix and the cycle of design may come to (PR 5.3); the least ones are
/// those of the rules of each part.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SizeRules {
    /// What a fixed size is a multiple of.
    pub step_mm: i64,
    pub column_max_mm: i64,
    /// The width and the depth of a beam.
    pub beam_max_mm: [i64; 2],
    pub grade_beam_max_mm: [i64; 2],
    pub slab_max_mm: i64,
    pub cap_max_mm: i64,
    pub raft_min_mm: i64,
    pub raft_max_mm: i64,
    /// How far a column may reach into the opening of a stair.
    pub into_stair_mm: i64,
}

/// The numbers, read once.
pub fn struct_rules() -> &'static StructRules {
    static R: OnceLock<StructRules> = OnceLock::new();
    R.get_or_init(|| {
        serde_json::from_str(include_str!("../../data/struct_rules.json"))
            .expect("data/struct_rules.json has every number of the frame")
    })
}

/// `v` rounded up to a multiple of `step`.
pub(crate) fn up(v: i64, step: i64) -> i64 {
    (v + step - 1).div_euclid(step) * step
}

/// `v` rounded down to a multiple of `step`.
pub(crate) fn down_to(v: i64, step: i64) -> i64 {
    v.div_euclid(step) * step
}
