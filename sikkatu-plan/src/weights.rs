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

/// The whole file.
#[derive(Clone, Debug, Deserialize)]
pub struct Weights {
    pub weights: BTreeMap<String, f64>,
    pub search: Search,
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
