// SPDX-License-Identifier: AGPL-3.0-or-later
//! `data/plan_weights.json`: the weights of the criteria and the numbers of the search.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::Deserialize;

use crate::rng::SplitMix64;

/// The numbers of the search.
#[derive(Clone, Debug, Deserialize)]
pub struct Search {
    pub k: f64,
    pub footprint_step_mm: i64,
    pub footprint_aspect_max: f64,
    /// How long for its width the house of a narrow plot may be, tried when no house of
    /// the usual proportions holds (PR 3.19).
    pub footprint_aspect_narrow: f64,
    pub footprint_area_band: f64,
    pub footprints: usize,
    pub beam: usize,
    pub budget: u64,
    pub ground_keep: usize,
    /// How many finished layouts of the first storey, and of each one after it, the
    /// search looks for before it stops while its budget lasts (PR 3.16).
    pub finished: usize,
    pub finished_next: usize,
    /// How many rooms a part has at most when the search works out beforehand whether and
    /// at what cost they can be cut out of it (PR 3.16).
    pub look: usize,
    /// How many states of one depth with the rooms in the same groups go on together: the
    /// same layout with its lines moved is one idea, and others take the places left (PR
    /// 3.16).
    pub alike: usize,
    pub seed_jitter: f64,
    /// Two variants differ when the centre of a room moved farther than this.
    pub distinct_mm: i64,
    /// A room whose area misses its fair share by this share or more scores nothing in
    /// `area_fit`; one on its share scores 1 (PR 3.15).
    pub area_fit_zero: f64,
    /// When a seed gives no variant, so many next seeds try before the refusal.
    pub seeds_more: u64,
    /// Two variants with one outline differ when the rooms that moved hold at least this
    /// share of the floor (PR 3.15).
    pub distinct_share: f64,
    /// Two outlines are of one size when their longer sides and their shorter ones differ by
    /// no more than this share: the same rooms in them are the same house (PR 3.19).
    pub alike_size: f64,
    /// A plan this much under the score of the best one comes after the same plans in
    /// other outlines (PR 3.16).
    pub distinct_drop: f64,
    /// A variant whose house is off the area the brief names by more than this share comes
    /// after those that are nearer (PR 3.16).
    pub area_near: f64,
    /// Where every variant has columns in its rooms, those with this many more than the
    /// fewest leave (PR 3.16).
    pub columns_slack: usize,
}

/// Penalties of a partial state of the cuts.
#[derive(Clone, Debug, Deserialize)]
pub struct Penalties {
    pub must_cut: f64,
    pub prefer_cut: f64,
    pub avoid_kept: f64,
    pub zone: f64,
    pub entry: f64,
    pub aspect: f64,
    /// Each of the two ways a room two storeys high makes the storey above hard to cut:
    /// neither in a corner of the outline nor across it, no stair beside it (PR 3.15).
    pub gallery: f64,
    /// A room that does not reach the facade the user wants its windows on, or as many
    /// sides of the outline as the user wants its windows on (PR 3.15).
    pub facade: f64,
}

/// The waste pipes of the wet rooms ([`crate::wet`], PR 5.7).
#[derive(Clone, Debug, Deserialize)]
pub struct Wet {
    /// What a metre of pipe from a riser weighs: to a bathroom or a toilet, to a laundry, to
    /// a kitchen.
    pub closet: f64,
    pub laundry: f64,
    pub kitchen: f64,
    /// What such a metre costs in the search.
    pub metre: f64,
    /// A cut that parts wet rooms while others are with them: of a storey cut whole, and of
    /// a part cut alone.
    pub cut: [f64; 2],
    /// A wet room that stands whole over a room one lives in, in the search and in metres of
    /// pipe for the score.
    pub over: f64,
    pub over_metres: f64,
    /// What a second riser costs, in metres, and the share of the way between the two that
    /// it adds: for two bathrooms and toilets at the most, and for more.
    pub second_metres: [f64; 2],
    pub between: [f64; 2],
    /// What it adds that the only two bathrooms or toilets of a storey share no wall.
    pub split_metres: f64,
    /// How many metres of pipe a metre is worth between a riser and the nearest wall of the
    /// storey below, where the riser is given its place in a finished plan.
    pub aside: f64,
    /// So many metres make the criterion `wet_grouping` zero.
    pub worst_metres: f64,
}

/// A storey cut in two parts ([`crate::search`], PR 5.7).
#[derive(Clone, Debug, Deserialize)]
pub struct Parts {
    pub budget: u64,
    /// How many ways to share the rooms between the parts are tried.
    pub shares: usize,
    /// How many finished cuts of a part are kept.
    pub halves: usize,
    /// How many pairs of them are weighed, and how many of those are looked at whole.
    pub pairs_looked: usize,
    pub pairs: usize,
    /// Where a rectangle is parted, shares of its side.
    pub across: Vec<f64>,
    /// A storey with so many rooms to enter gets a corridor beside its hall.
    pub corridor_from: usize,
    /// The share of the storey such a corridor takes, as a rule and at the most, and its
    /// width.
    pub corridor_share: [f64; 2],
    pub corridor_mm: i64,
    /// How much an L may grow over the area the brief names.
    pub grow: Vec<f64>,
    pub day_night: f64,
    pub no_bath: f64,
    /// Bedrooms the brief does not tell apart, one of them smaller than `twins_near` of
    /// another.
    pub twins: f64,
    pub twins_near: f64,
    /// With less than this a plan is offered only where there are too few others.
    pub twins_least: f64,
    pub no_day_bath: f64,
    pub split_closets: f64,
    pub two_halls: f64,
    pub entry: f64,
    /// A bathroom and a bedroom no hall leads to, and what each takes off the criterion
    /// `access`; coming in past the hall counts for so many of them.
    pub past_bath: f64,
    pub past_bed: f64,
    pub past_score: f64,
    pub past_entry: u32,
    /// A hall and a corridor side by side for longer than this.
    pub halls_beside: f64,
    pub halls_beside_mm: i64,
    /// A corridor fewer rooms than this open onto, for each that is missing.
    pub idle: f64,
    pub idle_rooms: usize,
    /// Walls of the two parts nearer to each other than this and not in line.
    pub close: f64,
    pub close_mm: i64,
    /// Two columns nearer than this: their piles would touch.
    pub piles_mm: i64,
}

/// An L-shaped house ([`crate::corner`], PR 5.7).
#[derive(Clone, Debug, Deserialize)]
pub struct Corner {
    pub wing_mm: i64,
    pub yard_mm: i64,
    pub step_mm: i64,
    /// Wings as wide as a row of rooms with a corridor and as two rows, and what a metre off
    /// them costs.
    pub one_row_m: [f64; 2],
    pub two_rows_m: [f64; 2],
    pub wide: f64,
    pub yard_good_m: f64,
    pub yard_near: f64,
    /// The share of the whole a good yard takes, and what being off it costs.
    pub yard_share: [f64; 2],
    pub yard_off: f64,
    pub area_off: f64,
    pub walls: f64,
    /// Where the yard looks, a yard at the road, a house away from its entrance.
    pub look: f64,
    pub road: f64,
    pub aside: f64,
    /// An outline turned like one taken already, or of nearly its sizes.
    pub same_turn: f64,
    pub same_size: f64,
    /// How many sizes are tried on the plot.
    pub looked: usize,
    /// The wall of the living room at the yard, long enough for a glazed door.
    pub yard_wall_mm: i64,
    pub yard_missed: f64,
    pub yard_other: f64,
    /// How deep the terrace in the yard is, and what must be left of the yard past it.
    pub terrace_mm: [i64; 2],
    pub yard_left_mm: i64,
}

/// A U-shaped house of two storeys ([`crate::wings`], PR 5.7): what is not here is as for an L.
#[derive(Clone, Debug, Deserialize)]
pub struct Wings {
    /// The least and the most a wing is wide and goes out from the bar, and the bar is deep.
    pub wing_mm: [i64; 2],
    pub deep_mm: [i64; 2],
    pub bar_mm: [i64; 2],
    /// The least width of the yard, and the step of the widths of the wings.
    pub yard_mm: i64,
    pub step_mm: i64,
    /// The most the wings take of the area of the bar.
    pub most: f64,
    pub area_off: f64,
    /// A bar as deep as a row of rooms with a corridor and as two rows, and what a metre off
    /// them costs.
    pub one_row_m: [f64; 2],
    pub two_rows_m: [f64; 2],
    pub wide: f64,
    /// The yard is to be so many times as wide as it is deep, and what a metre less costs.
    pub yard_wide: f64,
    pub shade: f64,
    /// How many times its depth the bar may be long, from where on that costs, and how much.
    pub aspect: f64,
    pub aspect_good: f64,
    pub long: f64,
    /// Wings long for their width, and wings of unlike widths.
    pub slender: f64,
    pub uneven: f64,
    pub looked: usize,
    /// The states the search may build, as `budget` of the parts.
    pub budget: u64,
    /// How many ways to share the rooms between the three parts are tried, and how many cuts of
    /// a wing are put to each cut of the bar.
    pub shares: usize,
    pub each: usize,
    /// How many layouts of the storey cut first go on to the other.
    pub keep: usize,
    /// How much of its area the house may take over the area the brief names.
    pub grow: Vec<f64>,
    /// What it costs that no room one may go out of stands by a terrace, and that a bathroom, a
    /// toilet or a laundry stands under one, far from the risers of the bar.
    pub no_way_out: f64,
    pub wet_wing: f64,
}

/// The whole file.
#[derive(Clone, Debug, Deserialize)]
pub struct Weights {
    pub weights: BTreeMap<String, f64>,
    pub search: Search,
    pub wet: Wet,
    pub parts: Parts,
    pub corner: Corner,
    pub wings: Wings,
    /// The search for what to change after a refusal (PR 3.19).
    pub ways: crate::ways::Limits,
    pub penalties: Penalties,
}

/// The names of the criteria: the ten first ones, then the two PR 3.4 adds.
pub const CRITERIA: [&str; 12] = [
    "area_fit",
    "aspect",
    "compactness",
    "adjacency",
    "wet_grouping",
    "orientation",
    "cross_vent",
    "circulation",
    "structure",
    "cost_proxy",
    "zoning",
    "access",
];

/// The file as given.
pub fn base() -> &'static Weights {
    static W: OnceLock<Weights> = OnceLock::new();
    W.get_or_init(|| {
        let w: Weights = serde_json::from_str(include_str!("../../data/plan_weights.json"))
            .expect("data/plan_weights.json has weights, search and penalties");
        for c in CRITERIA {
            assert!(
                w.weights.contains_key(c),
                "data/plan_weights.json: no weight {c}"
            );
        }
        w
    })
}

impl Weights {
    /// The weights of a run: each weight and penalty times `1 + j u`, `u` in [-1, 1)
    /// from the stream of `seed`, `j` the jitter of the file. One seed, one set.
    pub fn for_seed(seed: u64) -> Weights {
        let mut w = base().clone();
        let mut rng = SplitMix64::new(seed);
        let j = w.search.seed_jitter;
        let mut f = || 1.0 + j * (2.0 * rng.next_f64() - 1.0);
        for c in CRITERIA {
            if let Some(v) = w.weights.get_mut(c) {
                *v *= f();
            }
        }
        let p = &mut w.penalties;
        for v in [
            &mut p.must_cut,
            &mut p.prefer_cut,
            &mut p.avoid_kept,
            &mut p.zone,
            &mut p.entry,
            &mut p.aspect,
            &mut p.gallery,
            &mut p.facade,
        ] {
            *v *= f();
        }
        w
    }

    pub fn weight(&self, c: &str) -> f64 {
        self.weights.get(c).copied().unwrap_or(0.0)
    }
}
