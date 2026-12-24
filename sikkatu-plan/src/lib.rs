// SPDX-License-Identifier: AGPL-3.0-or-later
//! The generator of plans: from the confirmed brief and the plot
//! to up to five variants of storeys, a grid, walls, rooms, doors, windows, the stair and
//! the roof, each with its criteria and its findings; the same `seed` gives the same
//! bytes on every machine.
//!
//! The way: the rooms and their storeys ([`zoning`]), grown to the area of the house the
//! brief names (`area_fill` of `data/plan_rules.json`, PR 3.15), outlines of the house
//! ([`footprint`]; long narrow ones when no house of the usual proportions holds, PR 3.19), the cuts of the storey with the most rooms ([`search`]), then of the
//! others around its stair and along the walls already placed, with the opening over a
//! room two storeys high (then the same from the ground storey up and from the highest
//! one down, PR 3.16), the blocks of the model ([`mod@build`]), the stair ([`stairs`]),
//! the doors and windows ([`openings`]), the roof ([`roof`]), the check `plan` of
//! `sikkatu-verify` on each variant, the criteria ([`score`]). When no storey can be cut
//! at all, or there are fewer variants than asked for, the floor grows a little and the
//! search runs again. A variant with an error never leaves the generator; those with the
//! fewest wishes undone come first; of them the best ones that differ (rooms that hold
//! `distinct_share` of the floor moved by more than `distinct_mm`, whatever the outline
//! and whichever way the plan is turned over or round, PR 3.15, 3.16 and 3.19) are given,
//! then, while they are too few, the same plans in outlines of other sizes; one house
//! moved over the plot or turned is never two variants (PR 3.19).
//! When none is left the next seeds try (`seeds_more`), and then the answer is
//! [`Failure::NoCandidate`] with what stood in the way and the changes that give a house,
//! each checked by building it ([`ways`], PR 3.19). Rooms the brief binds on different
//! storeys are refused before any search.

pub mod build;
pub mod edit;
pub mod footprint;
pub mod light;
pub mod openings;
pub mod race;
pub mod rng;
pub mod roof;
pub mod score;
pub mod search;
pub mod sketch;
pub mod stairs;
pub mod ways;
pub mod weights;
pub mod zoning;

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use sikkatu_geom::ortho::Rect;
use sikkatu_model::program::{plan_rules, stair_shapes};
use sikkatu_model::{
    to_canonical, Arch, Code, GridAxis, Issue, Level, Material, OpeningKind, OpeningType, Project,
    Severity, WallType,
};
use sikkatu_struct::{counts, derive_frame};
use sikkatu_verify::plan::{fill, plan_issues, plan_texts};
use sikkatu_verify::walk::walked;

use crate::build::{build, Layout};
use crate::footprint::{entry_side, footprints, Shape};
use crate::rng::fnv;
use crate::score::{criteria, fold, relative_cost, Scores};
use crate::search::{Budget, Leaf, LevelCtx};
use crate::weights::{Weights, CRITERIA};
use crate::zoning::{program, Program, Zoning, ZoningError};

pub use crate::zoning::ZoneRoom;

/// How to generate.
#[derive(Clone, Debug)]
pub struct Options {
    /// Up to this many variants (1-5).
    pub variants: usize,
    pub seed: u64,
    /// The storeys an outside agent chose; the fallback rules otherwise.
    pub zoning: Option<Zoning>,
    /// Smaller searches for tests: the budget, the beam and the outlines.
    pub budget: Option<u64>,
    pub beam: Option<usize>,
    pub footprints: Option<usize>,
    /// After a refusal look for the changes that give a house ([`ways`], PR 3.19).
    pub ways: bool,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            variants: 3,
            seed: 1,
            zoning: None,
            budget: None,
            beam: None,
            footprints: None,
            ways: true,
        }
    }
}

/// The frame of a variant in numbers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FrameSummary {
    pub columns: usize,
    pub in_rooms: usize,
    pub over_soft: usize,
}

/// The types and materials a variant adds to `lib`.
#[derive(Clone, Debug, Serialize)]
pub struct LibAdd {
    pub materials: Vec<Material>,
    pub wall_types: Vec<WallType>,
    pub opening_types: Vec<OpeningType>,
}

/// One variant.
#[derive(Clone, Debug, Serialize)]
pub struct Candidate {
    pub id: String,
    pub score: f64,
    pub scores: Scores,
    /// Warnings of the check `plan` (a variant with an error of `plan` is never given)
    /// and the wishes of the user it leaves undone, `brief-unmet` (PR 3.14).
    pub issues: Vec<Issue>,
    pub explain: String,
    /// The outline by wall axes: x0, y0, x1, y1.
    pub footprint: [i64; 4],
    pub frame: FrameSummary,
    /// A gable or hip roof the brief asked for is shed until PR 5.7.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub roof_later: bool,
    pub levels: Vec<Level>,
    pub grid: Vec<GridAxis>,
    pub lib: LibAdd,
    pub arch: Arch,
    /// The plan from a sketch: what was moved or added, each line with its words.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub changes: Vec<sketch::Change>,
    /// The plan from a sketch: the area of each room as drawn and in the model.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub areas: Vec<sketch::AreaRow>,
    /// Every wish of the user's words, met, not met or not checked, with the words
    /// (`sikkatu_verify::brief::wishes`, PR 3.15).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub wishes: Vec<sikkatu_verify::brief::Wish>,
}

/// What [`generate`] gives.
#[derive(Clone, Debug)]
pub struct Generated {
    pub candidates: Vec<Candidate>,
    /// Variants built and checked.
    pub tried: usize,
    pub zoned_by: &'static str,
    /// States the searches built (of the budget).
    pub states: u64,
    /// The seed that gave the variants: the one asked for, or one of the next
    /// `seeds_more` when it gave none (PR 3.15).
    pub seed: u64,
}

/// What stood in the way when no variant is left.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct NoCandidate {
    pub tried: usize,
    /// Errors of the variants by code: how many variants had each.
    pub violations: BTreeMap<String, usize>,
    /// For each code, the rooms it named and how often.
    pub rooms: BTreeMap<String, BTreeMap<String, usize>>,
    /// General advice, the most frequent obstacle first, when there are no `ways`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub relax: Vec<String>,
    /// The changes that give a house, each checked by building it (PR 3.19).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub ways: Vec<ways::Way>,
    /// The finding `plan-no-candidate`.
    pub issue: Issue,
    /// Why, in words, and that together with the ways or with what was tried in vain: what
    /// the user reads (PR 3.19).
    #[serde(skip)]
    pub why: String,
    #[serde(skip)]
    pub told: String,
    /// States the searches built in vain.
    #[serde(skip)]
    pub states: u64,
}

impl NoCandidate {
    /// Rooms the brief binds stand on different storeys: refused before any search.
    fn is_apart(&self) -> bool {
        self.tried == 0 && self.violations.contains_key("program-mismatch")
    }

    /// No outline of the area needed fits the plot: refused before any search.
    fn is_no_place(&self) -> bool {
        self.tried == 0 && self.violations.contains_key("plan-outside-buildable")
    }
}

/// Why nothing was generated.
#[derive(Clone, Debug)]
pub enum Failure {
    /// The zoning given names a room or a storey the brief does not have.
    Zoning(ZoningError),
    NoCandidate(Box<NoCandidate>),
}

/// (storey, kind) -> the centres of its rooms, doubled, sorted, each with its net area
/// in cm².
type Centres = BTreeMap<(String, String), Vec<(i64, i64, i64)>>;

/// A built variant before it is chosen.
struct Raw {
    cand: Candidate,
    errors: Vec<Issue>,
    key: u64,
    /// The centres of the rooms: rooms of one kind swap without making another variant.
    centres: Centres,
    /// An opening over a room two storeys high that no gallery meets.
    closed: bool,
    /// The house has a second light and a hall, and one comes in past the hall, into the
    /// high room: the cold of the entrance goes up into both storeys.
    past_hall: bool,
    /// The shape the openings over rooms two storeys high were cut to ([`light`]).
    shape: light::Shape,
    /// A house with a second light farther from the area the brief names than `area_near`.
    off: bool,
    /// Fewer rooms have the sun than the norm wants (`plan-no-sun`, PR 3.19).
    dark: bool,
    /// What these openings look like, the largest first.
    forms: Vec<light::Form>,
}

fn round4(x: f64) -> f64 {
    (x * 1e4).round() / 1e4
}

/// Up to `o.variants` variants of a plan for the confirmed brief of `p`. When the seed
/// asked for gives none, the next `seeds_more` seeds try before the refusal, and the
/// variants say which one they come from (PR 3.15); a refusal no seed changes (no room
/// for the house on the plot, bound rooms on different storeys) comes at once. A room
/// two storeys high gets the opening over it where the storeys can be cut round it;
/// when no seed gives a variant so, the variants come without it and say so
/// (`brief-unmet`). A house of the usual proportions comes before a long narrow one, and
/// a refusal names the changes that give a house (`o.ways`, PR 3.19).
///
/// The names a variant adds and its explanation are in the language of the project.
pub fn generate(p: &Project, o: &Options) -> Result<Generated, Failure> {
    let _lang = sikkatu_model::lang::Scope::enter(zoning::lang_of(p));
    match search_all(p, o, weights::base().search.seeds_more, u64::MAX) {
        Err(Failure::NoCandidate(mut n)) => {
            let mut advice = String::new();
            if o.ways {
                let found = ways::find(p, o, &n);
                // What was built and stands takes the place of the general advice.
                if !found.ways.is_empty() {
                    n.relax.clear();
                }
                n.ways = found.ways;
                advice = found.advice;
            }
            n.told = fill(
                &plan_texts().ways.told,
                &[("why", n.why.clone()), ("advice", advice)],
            )
            .trim_end_matches([' ', '.', '\u{3002}'])
            .to_string();
            Err(Failure::NoCandidate(n))
        }
        other => other,
    }
}

/// One search of [`generate`].
#[derive(Clone, Copy)]
struct Try {
    /// How far after the seed asked for.
    seed: u64,
    /// With the openings over rooms two storeys high.
    light: bool,
    shape: Shape,
}

/// The searches of [`generate`] in the order their variants are taken: a house of the usual
/// proportions with the openings over rooms two storeys high and then without them, each
/// with the seed asked for and up to `more` next ones; then a long house, with the seed
/// asked for (PR 3.19).
fn tries(p: &Project, more: u64) -> Vec<Try> {
    let lights: &[bool] = if has_second_light(p) {
        &[true, false]
    } else {
        &[true]
    };
    let mut out = Vec::new();
    for shape in [Shape::Usual, Shape::Long] {
        for &light in lights {
            // With a second light each try goes through two seeds by itself (`LIT_TRIES`).
            let more = match (shape, light && lights.len() > 1) {
                (Shape::Long, _) => 0,
                (_, true) => more.min(1),
                _ => more,
            };
            out.extend((0..=more).map(|seed| Try { seed, light, shape }));
        }
    }
    out
}

/// The variants of the first of the [`tries`] that gives any. The first try goes alone, as
/// it nearly always gives them; the others go at once, as many as the device has cores, and
/// the first in their order that gives variants is taken ([`race`], PR 3.19). A search gives
/// up after about `limit` states: what it found by then one without a limit finds too.
fn search_all(p: &Project, o: &Options, more: u64, limit: u64) -> Result<Generated, Failure> {
    let of = |t: &Try, limit: u64, stop: &dyn Fn() -> bool| {
        let at = Options {
            seed: o.seed.wrapping_add(t.seed),
            ..o.clone()
        };
        generate_once(p, &at, t.light, t.shape, limit, stop)
    };
    let all = tries(p, more);
    let mut states = 0u64;
    let mut first: Option<Box<NoCandidate>> = None;
    // What stood in the way of a house that had a place says more than that a house of
    // another shape had none.
    let mut note = |n: Box<NoCandidate>, states: &mut u64| {
        *states += n.states;
        if first
            .as_ref()
            .is_none_or(|f| f.is_no_place() && !n.is_no_place())
        {
            first = Some(n);
        }
    };
    let mut given: Option<(Try, Box<Generated>)> = None;
    match of(&all[0], limit, &|| false) {
        Ok(g) => given = Some((all[0], Box::new(g))),
        Err(Failure::NoCandidate(n)) => {
            // Neither another seed nor another shape brings rooms to one storey; no seed
            // makes a place for a shape that has none.
            let (apart, no_place) = (n.is_apart(), n.is_no_place());
            let done = apart || n.states >= limit;
            let left = limit - n.states.min(limit);
            note(n, &mut states);
            let rest: Vec<Try> = all[1..]
                .iter()
                .filter(|t| {
                    !done && (!no_place || t.shape != all[0].shape || t.light != all[0].light)
                })
                .copied()
                .collect();
            let ends = race::race(
                rest.len(),
                1,
                |k, stop| of(&rest[k], left, stop),
                |r| !matches!(r, Err(Failure::NoCandidate(_))),
            );
            for (t, end) in rest.into_iter().zip(ends) {
                match end {
                    Some(Ok(g)) => {
                        given = Some((t, Box::new(g)));
                        break;
                    }
                    Some(Err(Failure::NoCandidate(n))) => note(n, &mut states),
                    Some(Err(e)) => return Err(e),
                    None => {}
                }
            }
        }
        Err(e) => return Err(e),
    }
    let Some((t, mut g)) = given else {
        let mut first = first.expect("a refusal of the first try");
        first.states = states;
        return Err(Failure::NoCandidate(first));
    };
    g.states += states;
    if t.seed != 0 {
        let note = fill(
            &plan_texts().other_seed,
            &[
                ("asked", o.seed.to_string()),
                ("seed", o.seed.wrapping_add(t.seed).to_string()),
            ],
        );
        for c in g.candidates.iter_mut() {
            c.explain.push(' ');
            c.explain.push_str(&note);
        }
    }
    Ok(*g)
}

/// Whether the brief has a room two storeys high and the house more than one storey.
fn has_second_light(p: &Project) -> bool {
    p.brief.levels_count.as_ref().is_some_and(|l| l.value > 1)
        && p.brief
            .program
            .iter()
            .any(|r| r.double_height.as_ref().is_some_and(|d| d.value))
}

/// The searches for a house with a second light: how much the floor grows and which seed
/// after the one asked for.
const LIT_TRIES: [(f64, u64); 7] = [
    (1.0, 0),
    (1.0, 1),
    (1.08, 0),
    (1.08, 1),
    (1.17, 0),
    (1.3, 0),
    (1.45, 0),
];

/// How many of them run after the first that gives a good plan.
const LIT_LATER: usize = 2;

fn generate_once(
    p: &Project,
    o: &Options,
    second_light: bool,
    shape: Shape,
    limit: u64,
    stop: &dyn Fn() -> bool,
) -> Result<Generated, Failure> {
    let rules = plan_rules();
    let mut w = Weights::for_seed(o.seed);
    if let Some(b) = o.budget {
        w.search.budget = b;
    }
    if let Some(b) = o.beam {
        w.search.beam = b;
    }
    if let Some(f) = o.footprints {
        w.search.footprints = f;
    }
    let mut prog = program(p, o.zoning.as_ref()).map_err(Failure::Zoning)?;
    if !second_light {
        // The openings come last among the rooms: no index of a room moves.
        prog.rooms.retain(|r| r.void_of.is_none());
    }
    // Rooms the brief binds on different storeys can share no wall: said before any
    // search (PR 3.15).
    if let Some(n) = apart(&prog) {
        return Err(Failure::NoCandidate(Box::new(n)));
    }
    let k = w.search.k;
    // A house the brief names larger than its rooms: the rooms that may grow do, storey
    // by storey, until their targets fill the floor (`area_fill`, PR 3.15). An opening
    // over a room two storeys high takes floor of its storey but not area of the house:
    // the floors grow by it, and it grows with its room, so three rounds. So does an open
    // room (a terrace, a carport), which does not grow.
    let mut void_net = 0.0;
    if let Some(t) = &p.brief.total_area_m2 {
        let base = prog.rooms.clone();
        let open_net: f64 = base.iter().filter(|r| r.open).map(|r| r.target).sum();
        for _ in 0..3 {
            prog.rooms = base.clone();
            let floor_net = (t.value.0 / k + void_net + open_net) / prog.levels as f64;
            for l in 0..prog.levels {
                for v in prog.voids_on(l) {
                    if let Some(d) = prog.rooms[v].void_of {
                        prog.rooms[v].target =
                            rules.second_light.expected_share * prog.rooms[d].target;
                    }
                }
                let on = prog.cut_on_level(l);
                let rooms: Vec<(sikkatu_model::RoomKind, f64, bool)> = on
                    .iter()
                    .map(|&i| {
                        let r = &prog.rooms[i];
                        (r.kind, r.target, r.grow && !r.open)
                    })
                    .collect();
                let f = rules.area_fill.factors(&rooms, floor_net);
                for (&i, f) in on.iter().zip(f) {
                    let r = &mut prog.rooms[i];
                    r.target *= f;
                    r.max *= f;
                }
            }
            void_net = (0..prog.levels)
                .flat_map(|l| prog.voids_on(l))
                .map(|v| prog.rooms[v].target)
                .sum();
        }
    }
    let sums: Vec<f64> = (0..prog.levels)
        .map(|l| {
            prog.cut_on_level(l)
                .iter()
                .map(|&i| prog.rooms[i].target)
                .sum()
        })
        .collect();
    let mins: Vec<f64> = (0..prog.levels)
        .map(|l| {
            prog.cut_on_level(l)
                .iter()
                .map(|&i| prog.rooms[i].min)
                .sum()
        })
        .collect();
    let maxs: Vec<f64> = (0..prog.levels)
        .map(|l| {
            prog.cut_on_level(l)
                .iter()
                .map(|&i| prog.rooms[i].max)
                .sum()
        })
        .collect();
    let need = sums.iter().fold(0.0f64, |a, &b| a.max(b)) * k;
    // Every storey must fill the one outline: not less than the most any storey needs at
    // its minima, not more than the least any storey can take at its maxima.
    let lo = mins.iter().fold(0.0f64, |a, &b| a.max(b)) * k;
    let hi = maxs.iter().fold(f64::INFINITY, |a, &b| a.min(b)) * k;
    // The area of a house is measured within the inner faces of its outside walls, the
    // outline of a storey by their axes; the openings over rooms two storeys high are
    // floor of their storeys but no area of the house (PR 3.15).
    let wish = match &p.brief.total_area_m2 {
        Some(t) => {
            let inner = (t.value.0 + void_net) / prog.levels as f64;
            let side = inner.sqrt() + rules.wall_external_mm as f64 / 1000.0;
            side * side
        }
        None => need,
    };
    // A margin on both sides keeps room for the cuts to land on the lattice.
    let (lo, hi) = (lo * 1.05, hi * 0.95);
    let floor_m2 = if lo <= hi { wish.max(lo).min(hi) } else { lo };
    // Why the house may miss the area of the brief: its rooms take no more even at their
    // largest areas, or no less at their least ones (PR 3.15).
    let (short, over) = (hi < wish, lo > wish);
    // A hall that may run through its storey as a corridor takes up to its share of the
    // largest floor the search may try.
    let share = rules.hall.corridor_share;
    for r in prog.rooms.iter_mut().filter(|r| r.corridor) {
        r.max = r.max.max(share * floor_m2 * 1.45);
    }
    let prog = prog;
    let hx = rules.wall_external_mm / 2;
    let min_side = prog.rooms.iter().map(|r| r.min_w).max().unwrap_or(0) + 2 * hx;
    let t = plan_texts();
    let side = entry_side(p);
    let north = p.site.north_angle_deg.as_ref().map_or(0.0, |a| a.value.0);
    // When no layout holds, the floor grows a little and the search runs again (four
    // times at most): the minima of the rooms leave the cuts too little play. When fewer
    // hold than variants are asked for, it grows once more, the ones there are stay (PR
    // 3.16).
    let mut enough = false;
    let mut raws: Vec<Raw> = Vec::new();
    let mut used = 0u64;
    let mut any_outline = false;
    // A house with a second light has fewer layouts that hold, so the search goes on with
    // other seeds before the floor grows more, until enough of them differ by their rooms
    // (PR 3.16).
    let lit = second_light && has_second_light(p);
    let mut later = 0usize;
    let tries: &[(f64, u64)] = if lit {
        &LIT_TRIES
    } else {
        &[(1.0, 0), (1.08, 0), (1.17, 0), (1.3, 0), (1.45, 0)]
    };
    for &(grow, more) in tries {
        let a = Attempt {
            p,
            prog: &prog,
            w: &w,
            side,
            north,
            seed: o.seed.wrapping_add(more),
            shape,
        };
        let (r, u, outlines) = a.run(floor_m2 * grow, min_side);
        used += u;
        any_outline |= outlines > 0;
        raws.extend(r);
        if used >= limit || stop() {
            break;
        }
        if lit {
            let n = different(&raws, &w, o.variants.max(1));
            later += usize::from(n > 0);
            if n >= o.variants.max(1) || later > LIT_LATER {
                break;
            }
            continue;
        }
        // Variants with different outlines differ for certain; one with a column in a room
        // leaves when there is one without.
        let outlines: BTreeSet<[i64; 4]> = raws
            .iter()
            .filter(|r| r.errors.is_empty() && r.cand.frame.in_rooms == 0)
            .map(|r| r.cand.footprint)
            .collect();
        if outlines.len() >= o.variants.max(1) || (enough && !outlines.is_empty()) {
            break;
        }
        enough = !outlines.is_empty();
    }
    if !any_outline {
        let issue = Issue::new(
            Code::PlanNoCandidate,
            Vec::new(),
            &[("detail", t.no_footprint.clone())],
        );
        let relax = vec![t
            .relax
            .get("plan-outside-buildable")
            .cloned()
            .unwrap_or_default()];
        return Err(Failure::NoCandidate(Box::new(NoCandidate {
            tried: 0,
            violations: BTreeMap::from([("plan-outside-buildable".to_string(), 1)]),
            rooms: BTreeMap::new(),
            relax,
            ways: Vec::new(),
            issue,
            why: t.no_footprint.clone(),
            told: String::new(),
            states: used,
        })));
    }
    let tried = raws.len();
    let mut ok: Vec<Raw> = Vec::new();
    let mut bad: Vec<Raw> = Vec::new();
    for r in raws {
        if r.errors.is_empty() {
            ok.push(r);
        } else {
            bad.push(r);
        }
    }
    if ok.is_empty() {
        return Err(Failure::NoCandidate(Box::new(report(&bad, tried, used))));
    }
    // A column stands in a room only when no variant does without one.
    if ok.iter().any(|r| r.cand.frame.in_rooms == 0) {
        ok.retain(|r| r.cand.frame.in_rooms == 0);
    }
    // A large house has some in its rooms anyway: not many more than the plans that leave
    // the fewest wishes undone must have (PR 3.16).
    let best = ok.iter().map(undone).min().unwrap_or(0);
    let fewest = ok
        .iter()
        .filter(|r| undone(r) == best)
        .map(|r| r.cand.frame.in_rooms)
        .min()
        .unwrap_or(0);
    ok.retain(|r| r.cand.frame.in_rooms <= fewest + w.search.columns_slack);
    let mut all_scores: Vec<Scores> = ok.iter().map(|r| r.cand.scores.clone()).collect();
    relative_cost(&mut all_scores);
    for (r, s) in ok.iter_mut().zip(all_scores) {
        let s: Scores = s.into_iter().map(|(k, v)| (k, round4(v))).collect();
        r.cand.score = round4(fold(&s, &w));
        r.cand.scores = s;
    }
    // The variants that leave the fewest wishes of the user undone first, those with as much
    // sun as the norm wants before those without (PR 3.19), a second light with a gallery
    // before one without; of the houses with one those entered through their
    // hall first, then those near the area the brief names; then by the score (PR 3.16).
    let by_worth = |a: &Raw, b: &Raw| {
        undone(a)
            .cmp(&undone(b))
            .then(a.dark.cmp(&b.dark))
            .then(a.closed.cmp(&b.closed))
            .then(a.past_hall.cmp(&b.past_hall))
            .then(a.off.cmp(&b.off))
            .then(b.cand.score.total_cmp(&a.cand.score))
            .then(a.key.cmp(&b.key))
            .then(a.shape.cmp(&b.shape))
    };
    ok.sort_by(by_worth);
    // First the plans that differ by their rooms and are not much worse than the best (no
    // more wishes undone, a score near its score); then, while there are too few, the
    // same plans in other outlines and worse ones. Of the first, those whose second light
    // has another form than any chosen come first, then those where it has other
    // proportions or another area; and where all of them have the same one, the last place
    // is for a plan with another, even if its rooms stand as in a plan chosen (PR 3.16).
    let rank = |r: &Raw| (undone(r), r.dark, r.closed, r.past_hall);
    let least = ok.first().map_or((0, false, false, false), rank);
    let floor_score = ok.first().map_or(0.0, |r| r.cand.score) - w.search.distinct_drop;
    let most = o.variants.max(1);
    let another = |a: &Raw, b: &Raw, only_form: bool| match (a.forms.first(), b.forms.first()) {
        (Some(a), Some(b)) => a.differs(b, only_form),
        _ => false,
    };
    let mut chosen: Vec<Raw> = Vec::new();
    for pass in Pass::ALL {
        let mut left: Vec<Raw> = Vec::new();
        for r in ok {
            let moved =
                |c: &Raw| moved_share(&r, c, w.search.distinct_mm) >= w.search.distinct_share;
            let near = rank(&r) <= least && r.cand.score >= floor_score;
            let same_light = || {
                !r.forms.is_empty()
                    && !chosen.is_empty()
                    && chosen.iter().all(|c| {
                        !another(&r, c, false) && chosen.iter().all(|d| !another(c, d, false))
                    })
            };
            let fits = match pass {
                Pass::OtherForm => near && chosen.iter().all(|c| moved(c) && another(&r, c, true)),
                Pass::OtherSize => near && chosen.iter().all(|c| moved(c) && another(&r, c, false)),
                Pass::Moved => {
                    let rooms = chosen.iter().all(moved);
                    let light = || chosen.iter().all(|c| another(&r, c, false));
                    near && (rooms && (chosen.len() + 1 < most || !same_light()) || light())
                }
                Pass::Rest => chosen
                    .iter()
                    .all(|c| !same_house(&r, c, &w) || another(&r, c, false)),
            };
            if chosen.len() < most && fits {
                chosen.push(r);
            } else {
                left.push(r);
            }
        }
        ok = left;
    }
    chosen.sort_by(by_worth);
    let candidates: Vec<Candidate> = chosen
        .into_iter()
        .enumerate()
        .map(|(n, r)| {
            let mut c = r.cand;
            c.id = format!("c{}", n + 1);
            c.explain = explain(&c, &prog, &r.forms, &w, shape);
            let q = with_plan(p, &c);
            let notes = [
                area_note(p, &q, short, over),
                sikkatu_verify::plan::sun_sentence(&q),
            ];
            for note in notes.into_iter().flatten() {
                c.explain.push(' ');
                c.explain.push_str(&note);
            }
            c
        })
        .collect();
    Ok(Generated {
        candidates,
        tried,
        zoned_by: prog.zoned_by,
        states: used,
        seed: o.seed,
    })
}

/// The passes over the plans that hold, in the order they are chosen from: the rooms stand
/// elsewhere and the second light has another form, or other proportions or area; the
/// rooms stand elsewhere or the second light is another, the better plan first (PR 3.19);
/// the rest.
#[derive(Clone, Copy)]
enum Pass {
    OtherForm,
    OtherSize,
    Moved,
    Rest,
}

impl Pass {
    const ALL: [Pass; 4] = [Pass::OtherForm, Pass::OtherSize, Pass::Moved, Pass::Rest];
}

/// The wishes of the user a variant leaves undone.
fn undone(r: &Raw) -> usize {
    r.cand
        .issues
        .iter()
        .filter(|i| i.code == Code::BriefUnmet)
        .count()
}

/// The share of the floor of `a` that rooms standing elsewhere in `b` hold: a room moved
/// when no room of its kind stands within `far` of its place. Two variants differ from
/// `distinct_share` on: a variant that only swaps two small rooms is the same plan (PR
/// 3.15). Of plans in different outlines the rooms are compared by their places in the
/// outline: a plan stretched to another outline is the same plan, and so is a plan turned
/// over left to right or front to back (PR 3.16) or by a quarter turn (PR 3.19). The
/// lesser of the shares of the two, so that it is the same both ways round.
fn moved_share(a: &Raw, b: &Raw, far: i64) -> f64 {
    moved_from(a, b, far).min(moved_from(b, a, far))
}

fn moved_from(a: &Raw, b: &Raw, far: i64) -> f64 {
    let far = i128::from(far);
    let (fa, fb) = (a.cand.footprint, b.cand.footprint);
    // The place `v` of `a` along its axis `from`, as a place of `b` along its axis `to`.
    let at = |v: i64, from: usize, to: usize, over: bool| -> i64 {
        let (wa, wb) = (fa[from + 2] - fa[from], fb[to + 2] - fb[to]);
        let d = i128::from(v - 2 * fa[from]) * i128::from(wb) / i128::from(wa.max(1));
        if over {
            2 * fb[to + 2] - d as i64
        } else {
            2 * fb[to] + d as i64
        }
    };
    let total: i64 = a.centres.values().flatten().map(|c| c.2).sum();
    let mut least = i64::MAX;
    for turned in [false, true] {
        for (over_x, over_y) in [(false, false), (true, false), (false, true), (true, true)] {
            let mut moved = 0i64;
            for (key, pts) in &a.centres {
                let mut free: Vec<(i64, i64)> = b
                    .centres
                    .get(key)
                    .map(|o| o.iter().map(|q| (q.0, q.1)).collect())
                    .unwrap_or_default();
                for p in pts {
                    let here = if turned {
                        (at(p.1, 1, 0, over_x), at(p.0, 0, 1, over_y))
                    } else {
                        (at(p.0, 0, 0, over_x), at(p.1, 1, 1, over_y))
                    };
                    let near = free
                        .iter()
                        .enumerate()
                        .map(|(k, q)| {
                            let (dx, dy) = (i128::from(here.0 - q.0), i128::from(here.1 - q.1));
                            (dx * dx + dy * dy, k)
                        })
                        .min();
                    match near {
                        // Centres are doubled: compare with twice the distance.
                        Some((d, k)) if d <= 4 * far * far => {
                            free.swap_remove(k);
                        }
                        _ => moved += p.2,
                    }
                }
            }
            least = least.min(moved);
        }
    }
    least as f64 / total.max(1) as f64
}

/// Whether the outlines of `a` and `b` have sides of nearly the same lengths, whichever way
/// they are turned: the longer ones and the shorter ones differ by no more than `alike_size`
/// (PR 3.19).
fn same_size(a: &Raw, b: &Raw, w: &Weights) -> bool {
    let sides = |r: &Raw| {
        let [x0, y0, x1, y1] = r.cand.footprint;
        let (p, q) = ((x1 - x0) as f64, (y1 - y0) as f64);
        (p.max(q), p.min(q))
    };
    let near = |x: f64, y: f64| (x - y).abs() <= w.search.alike_size * x.max(y);
    let ((la, sa), (lb, sb)) = (sides(a), sides(b));
    near(la, lb) && near(sa, sb)
}

/// Whether `a` and `b` are one house to the user: the same rooms in the same places, the
/// sides nearly as long, wherever on the plot the house stands and whichever way it is
/// turned (PR 3.19).
fn same_house(a: &Raw, b: &Raw, w: &Weights) -> bool {
    same_size(a, b, w) && moved_share(a, b, w.search.distinct_mm) < w.search.distinct_share
}

/// How many plans with a second light that leave no wish undone, have a gallery and are
/// entered through the hall differ from each other by their rooms, `most` at most.
fn different(raws: &[Raw], w: &Weights, most: usize) -> usize {
    let mut kept: Vec<&Raw> = Vec::new();
    for r in raws {
        let good = r.errors.is_empty() && undone(r) == 0 && !r.closed && !r.past_hall;
        if kept.len() < most
            && good
            && kept
                .iter()
                .all(|k| moved_share(r, k, w.search.distinct_mm) >= w.search.distinct_share)
        {
            kept.push(r);
        }
    }
    kept.len()
}

/// One pass of the search for a floor area: outlines, the cuts of every storey, the
/// variants built and checked.
struct Attempt<'a> {
    p: &'a Project,
    prog: &'a Program,
    w: &'a Weights,
    side: sikkatu_model::Side,
    north: f64,
    seed: u64,
    shape: Shape,
}

impl Attempt<'_> {
    /// The variants, the states built and the number of outlines tried.
    fn run(&self, floor_m2: f64, min_side: i64) -> (Vec<Raw>, u64, usize) {
        let (p, prog, w) = (self.p, self.prog, self.w);
        let rules = plan_rules();
        let fps = footprints(p, floor_m2, min_side, w, self.shape);
        let shapes = stair_shapes(zoning::storey_height_mm(p));
        let steps = stairs::Steps::of(zoning::storey_height_mm(p));
        let mut used = 0u64;
        let mut raws: Vec<Raw> = Vec::new();
        if fps.is_empty() {
            return (raws, 0, 0);
        }
        // The storey with the most rooms is cut first and the others follow around its
        // stair, the rest of each storey free; then the ground storey first: the stair
        // where the rooms of the ground can reach it; then the highest first: its rooms
        // all have their doors from the hall at the stair (PR 3.16).
        let mut crowded: Vec<usize> = (0..prog.levels).collect();
        crowded.sort_by(|&a, &b| {
            let n = |l: usize| prog.on_level(l).len();
            let t =
                |l: usize| -> f64 { prog.on_level(l).iter().map(|&i| prog.rooms[i].target).sum() };
            n(b).cmp(&n(a)).then(t(b).total_cmp(&t(a))).then(a.cmp(&b))
        });
        let ground: Vec<usize> = (0..prog.levels).collect();
        let mut orders = vec![crowded];
        for o in [ground.clone(), ground.into_iter().rev().collect()] {
            if !orders.contains(&o) {
                orders.push(o);
            }
        }
        // An opening over a room two storeys high is cut after the storey of that room.
        let before = |o: &[usize], a: usize, b: usize| {
            o.iter().position(|&x| x == a) < o.iter().position(|&x| x == b)
        };
        orders.retain(|o| {
            (0..prog.levels).all(|l| {
                prog.voids_on(l).iter().all(|&v| {
                    prog.rooms[v]
                        .void_of
                        .is_some_and(|d| before(o, prog.rooms[d].level, l))
                })
            })
        });
        let per_fp = (w.search.budget / (fps.len() * orders.len().max(1)) as u64).max(1);
        let as_rooms = |s: &search::State| -> Vec<(usize, Rect)> {
            s.leaves.iter().map(|l| (l.rooms[0], l.r)).collect()
        };
        for fp in &fps {
            for order in &orders {
                let first = order[0];
                // With an opening over a room two storeys high the storeys that follow are
                // as hard to cut as the first: a third of the budget for the first, more of
                // its layouts tried (PR 3.15).
                let voids = (0..prog.levels).any(|l| !prog.voids_on(l).is_empty());
                let first_part = if voids { per_fp / 3 } else { per_fp / 2 };
                let mut budget = Budget(first_part);
                let ctx = |level: usize, stack_wet: Vec<Rect>| -> LevelCtx {
                    LevelCtx {
                        prog,
                        level,
                        fp: fp.r,
                        w,
                        rules,
                        entry: self.side,
                        shapes,
                        stack_wet,
                        fair: level_fair(prog, level, fp.r, rules),
                        seed: self.seed,
                        pinned: None,
                        within: Vec::new(),
                        below: (Vec::new(), Vec::new()),
                        steps,
                        ways: u32::MAX,
                    }
                };
                let c0 = ctx(0, Vec::new());
                let cf = ctx(first, Vec::new());
                let mut starts: Vec<search::State> = cf
                    .start(vec![Leaf::free(fp.r, prog.cut_on_level(first))], 0.0)
                    .into_iter()
                    .collect();
                starts.extend(cf.spine_starts());
                let firsts = by_stair(
                    cf.search(starts, &mut budget, w.search.finished),
                    prog.stair_on(first),
                );
                used += first_part - budget.0;
                let keep = if voids {
                    2 * w.search.ground_keep
                } else {
                    w.search.ground_keep
                };
                let n_first = firsts.len().min(keep);
                // What the first storey left goes to the others too (PR 3.16).
                let mut rest_budget = per_fp - (first_part - budget.0);
                for (k, g) in firsts.into_iter().take(keep).enumerate() {
                    let mut levels: Vec<Option<Vec<(usize, Rect)>>> = vec![None; prog.levels];
                    levels[first] = Some(as_rooms(&g));
                    let mut ok = true;
                    // The ways the stair may stand by the storeys placed so far.
                    let mut ways = cf.stair_ways(&as_rooms(&g));
                    let stair_first = prog.stair_on(first);
                    let srect = g
                        .leaves
                        .iter()
                        .find(|l| stair_first.is_some() && Some(l.rooms[0]) == stair_first)
                        .map(|l| l.r);
                    for &l in &order[1..] {
                        let (Some(stair), Some(srect)) = (prog.stair_on(l), srect) else {
                            ok = false;
                            break;
                        };
                        // Wet rooms of the storeys next to this one, already placed.
                        let wet: Vec<Rect> = [l.wrapping_sub(1), l + 1]
                            .iter()
                            .filter_map(|&k| levels.get(k).and_then(|v| v.as_ref()))
                            .flatten()
                            .filter(|(i, _)| prog.rooms[*i].wet)
                            .map(|(_, r)| *r)
                            .collect();
                        let mut cl = ctx(l, wet);
                        cl.pinned = Some((stair, srect));
                        cl.ways = ways;
                        // The walls of the storeys placed already.
                        let mut bx: Vec<i64> = Vec::new();
                        let mut by: Vec<i64> = Vec::new();
                        for lv in levels.iter().flatten() {
                            for (_, r) in lv {
                                bx.extend([r.x0, r.x1]);
                                by.extend([r.y0, r.y1]);
                            }
                        }
                        bx.sort_unstable();
                        bx.dedup();
                        by.sort_unstable();
                        by.dedup();
                        cl.below = (bx, by);
                        // The opening over a room two storeys high: that room's rectangle.
                        for v in prog.voids_on(l) {
                            let below = prog.rooms[v].void_of.and_then(|d| {
                                levels[prog.rooms[d].level]
                                    .as_ref()
                                    .and_then(|lv| lv.iter().find(|(i, _)| *i == d))
                                    .map(|(_, r)| *r)
                            });
                            match below {
                                Some(r) => cl.within.push((v, r)),
                                None => ok = false,
                            }
                        }
                        if !ok {
                            break;
                        }
                        let mut b = Budget(rest_budget / (n_first - k) as u64);
                        let before = b.0;
                        let mut starts: Vec<search::State> = cl
                            .start(vec![Leaf::free(fp.r, prog.cut_on_level(l))], 0.0)
                            .into_iter()
                            .collect();
                        starts.extend(cl.spine_starts());
                        let found = cl.search(starts, &mut b, w.search.finished_next);
                        let spent = before - b.0;
                        rest_budget = rest_budget.saturating_sub(spent);
                        used += spent;
                        // The search keeps only layouts whose rooms hold by the exact walls.
                        match found.into_iter().next() {
                            Some(s) => {
                                let rooms = as_rooms(&s);
                                ways &= cl.stair_ways(&rooms);
                                levels[l] = Some(rooms);
                            }
                            None => {
                                ok = false;
                                break;
                            }
                        }
                    }
                    if !ok {
                        continue;
                    }
                    let mut levels: Vec<Vec<(usize, Rect)>> =
                        levels.into_iter().map(|v| v.unwrap_or_default()).collect();
                    let closed = levels.iter().any(|lv| !c0.galleries_ok(lv));
                    let mut voids = Vec::new();
                    for (l, lv) in levels.iter_mut().enumerate() {
                        for &(i, r) in lv.iter() {
                            if prog.rooms[i].void_of.is_some() {
                                voids.push((i, l, build::rect_contour(&r)));
                            }
                        }
                        lv.retain(|(i, _)| prog.rooms[*i].void_of.is_none());
                        lv.sort_by_key(|(i, _)| *i);
                    }
                    let lay = Layout {
                        fp: fp.r,
                        levels,
                        voids,
                        grown: BTreeMap::new(),
                    };
                    // A second light in every shape that fits it (PR 3.16).
                    for (shape, lay) in light::shapes(prog, &lay) {
                        raws.push(Raw {
                            closed,
                            shape,
                            forms: light::forms(prog, &lay),
                            ..variant(p, prog, &lay, &c0, self.north, w)
                        });
                    }
                }
            }
        }
        (raws, used, fps.len())
    }
}

/// The layouts of the first storey, cheapest first, the best one of each place of the
/// stair before the others: the storeys that follow turn on where the stair stands, so
/// the few layouts tried stand it in different places (PR 3.16).
fn by_stair(all: Vec<search::State>, stair: Option<usize>) -> Vec<search::State> {
    let Some(si) = stair else { return all };
    let mut places: BTreeSet<Rect> = BTreeSet::new();
    let (mut first, rest): (Vec<_>, Vec<_>) = all.into_iter().partition(|s| {
        s.leaves
            .iter()
            .find(|l| l.rooms[0] == si)
            .is_some_and(|l| places.insert(l.r))
    });
    first.extend(rest);
    first
}

/// The fair shares of the rooms of storey `l` in the outline `fp`: its net floor less
/// the partitions a cut plan of those rooms has, by a first guess (in a cut plan the
/// partitions are half the perimeters of the rooms less half the outline).
fn level_fair(
    prog: &Program,
    l: usize,
    fp: Rect,
    rules: &sikkatu_model::program::PlanRules,
) -> Vec<f64> {
    let on = prog.cut_on_level(l);
    let hx = rules.wall_external_mm / 2;
    let ti = rules.wall_internal_mm as f64;
    let (w, d) = ((fp.width() - 2 * hx) as f64, (fp.height() - 2 * hx) as f64);
    let perims: f64 = on
        .iter()
        .map(|&i| 4.1 * (prog.rooms[i].target * 1e6).sqrt())
        .sum();
    let inner = ((perims - 2.0 * (w + d)) / 2.0).max(0.0);
    let net = (w * d - ti * inner) / 1e6;
    let bands: Vec<(f64, f64, f64)> = on.iter().map(|&i| prog.band(i)).collect();
    let f = sikkatu_model::program::fair_targets(&bands, net);
    let mut out = vec![0.0; prog.rooms.len()];
    for (&i, v) in on.iter().zip(f) {
        out[i] = v;
    }
    out
}

fn variant(
    p: &Project,
    prog: &Program,
    lay: &Layout,
    c0: &LevelCtx,
    north: f64,
    w: &Weights,
) -> Raw {
    let built = build(p, prog, lay);
    let mut q = built.project(p);
    // Steps 7, 6 and 8: the stair first (the doors reach upstairs by it), the doors and
    // windows, the roof and the walls it raises.
    // Of the ways the stair may stand in its room the best one by which every room can be
    // walked to from inside the house (PR 3.16).
    let options = stairs::options(&q);
    let mut first: Option<(Vec<sikkatu_model::Stair>, openings::Placed)> = None;
    let mut found = None;
    let ways = options.len().max(1);
    for k in 0..ways {
        q.arch.stairs = options.get(k).cloned().unwrap_or_default();
        q.arch.openings = Vec::new();
        let placed = openings::place(&q);
        let types = q.lib.opening_types.len();
        q.arch.openings = placed.openings.clone();
        q.lib.opening_types.extend(placed.types.iter().cloned());
        let fine = walked(&q).iter().all(|w| w.reached && !w.from_outside);
        q.lib.opening_types.truncate(types);
        if fine {
            found = Some((q.arch.stairs.clone(), placed));
            break;
        }
        first.get_or_insert((q.arch.stairs.clone(), placed));
    }
    let (stairs, placed) = found.or(first).unwrap_or_default();
    q.arch.stairs = stairs;
    q.arch.openings = placed.openings;
    q.lib.opening_types.extend(placed.types.iter().cloned());
    let roofed = roof::place(&q, &lay.fp);
    let mut roof_later = false;
    if let Some(r) = roofed {
        for (id, ha, hb) in &r.raised {
            if let Some(wl) = q.arch.walls.iter_mut().find(|x| &x.id == id) {
                wl.height_mm = *ha;
                wl.height_b_mm = *hb;
            }
        }
        q.arch.roofs = vec![r.roof];
        roof_later = r.pitched_later;
    }
    q.normalize();
    let (issues, _) = plan_issues(&q);
    let frame = derive_frame(&q.levels, &q.grid, &q.arch);
    let fc = counts(&frame);
    let scores = criteria(prog, lay, &q, &frame, c0, north);
    // A bedroom or a bathroom entered only from outdoors is a warning in a plan the user
    // draws, no variant of the generator (PR 3.16).
    let fatal = |i: &Issue| i.severity == Severity::Error || i.code == Code::RoomFromOutside;
    let errors: Vec<Issue> = issues.iter().filter(|i| fatal(i)).cloned().collect();
    // The wishes of the user the variant leaves undone go with it (PR 3.14); they do not
    // reject it: the generator does not yet steer by them.
    let mut warnings: Vec<Issue> = issues.into_iter().filter(|i| !fatal(i)).collect();
    warnings.extend(sikkatu_verify::brief_issues(&q));
    let key = fnv(lay
        .levels
        .iter()
        .flatten()
        .flat_map(|(i, r)| {
            [
                *i as u64,
                r.x0 as u64,
                r.y0 as u64,
                r.x1 as u64,
                r.y1 as u64,
            ]
        })
        .chain([
            lay.fp.x0 as u64,
            lay.fp.y0 as u64,
            lay.fp.x1 as u64,
            lay.fp.y1 as u64,
        ]));
    let mut centres: Centres = BTreeMap::new();
    for s in &q.arch.spaces {
        let xs: Vec<i64> = s.contour.iter().map(|v| v.0 .0).collect();
        let ys: Vec<i64> = s.contour.iter().map(|v| v.1 .0).collect();
        let (x0, x1) = (
            *xs.iter().min().unwrap_or(&0),
            *xs.iter().max().unwrap_or(&0),
        );
        let (y0, y1) = (
            *ys.iter().min().unwrap_or(&0),
            *ys.iter().max().unwrap_or(&0),
        );
        centres
            .entry((
                s.level.to_string(),
                sikkatu_model::program::kind_name(s.kind).to_string(),
            ))
            .or_default()
            .push((x0 + x1, y0 + y1, (s.net_area_m2.0 * 1e4).round() as i64));
    }
    for v in centres.values_mut() {
        v.sort_unstable();
    }
    // How much of its storey an opening takes is reckoned before the search, so a house with
    // one misses its area more than others.
    let light = !lay.voids.is_empty();
    let off = p.brief.total_area_m2.as_ref().is_some_and(|t| {
        let have = sikkatu_verify::brief::house_area_m2(&q);
        light && (have - t.value.0).abs() > w.search.area_near * t.value.0
    });
    let wishes = sikkatu_verify::brief::wishes(&q);
    let dark = warnings.iter().any(|i| i.code == Code::PlanNoSun);
    let cand = Candidate {
        id: String::new(),
        score: fold(&scores, w),
        scores,
        issues: warnings,
        explain: String::new(),
        footprint: [lay.fp.x0, lay.fp.y0, lay.fp.x1, lay.fp.y1],
        frame: FrameSummary {
            columns: fc.columns,
            in_rooms: fc.in_rooms,
            over_soft: fc.over_soft,
        },
        roof_later,
        levels: built.levels,
        grid: built.grid,
        lib: LibAdd {
            materials: built.materials,
            wall_types: built.wall_types,
            opening_types: placed.types,
        },
        arch: q.arch,
        changes: Vec::new(),
        areas: Vec::new(),
        wishes,
    };
    Raw {
        cand,
        errors,
        key,
        centres,
        closed: false,
        past_hall: light && !c0.hall_at_entry(&lay.levels[0]),
        off,
        dark,
        shape: light::Shape::Whole,
        forms: Vec::new(),
    }
}

/// The project `p` with the plan of the variant `c`.
fn with_plan(p: &Project, c: &Candidate) -> Project {
    let mut q = p.clone();
    q.levels = c.levels.clone();
    q.arch = c.arch.clone();
    q.lib.wall_types.extend(c.lib.wall_types.iter().cloned());
    let types = c.lib.opening_types.iter().cloned();
    q.lib.opening_types.extend(types);
    q
}

/// Why the house `q` misses the area of the brief of `p` by more than the check allows, as
/// a sentence of the explanation of a variant; none when it does not (PR 3.15).
fn area_note(p: &Project, q: &Project, short: bool, over: bool) -> Option<String> {
    let want = p.brief.total_area_m2.as_ref()?.value.0;
    let have = sikkatu_verify::brief::house_area_m2(q);
    let share = sikkatu_verify::brief::area_share();
    let t = plan_texts();
    let tpl = if have < want * (1.0 - share) && short {
        &t.area_short
    } else if have > want * (1.0 + share) && over {
        &t.area_over
    } else {
        return None;
    };
    let num = sikkatu_model::input::num;
    Some(fill(
        tpl,
        &[("have", num(have.round())), ("want", num(want))],
    ))
}

fn explain(
    c: &Candidate,
    prog: &Program,
    lights: &[light::Form],
    w: &Weights,
    shape: Shape,
) -> String {
    let t = plan_texts();
    let [x0, y0, x1, y1] = c.footprint;
    let m = |mm: i64| sikkatu_model::input::num(mm as f64 / 1000.0);
    let name = |k: &str| t.criteria.get(k).cloned().unwrap_or_else(|| k.to_string());
    let weighted: Vec<(&str, f64)> = CRITERIA
        .iter()
        .filter(|k| w.weight(k) > 0.0)
        .map(|k| (*k, c.scores.get(*k).copied().unwrap_or(0.0)))
        .collect();
    let best = weighted
        .iter()
        .max_by(|a, b| a.1.total_cmp(&b.1).then(b.0.cmp(a.0)))
        .map_or(String::new(), |b| name(b.0));
    let worst = weighted
        .iter()
        .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(b.0)))
        .map_or(String::new(), |b| name(b.0));
    let count = |k: OpeningKind| c.arch.openings.iter().filter(|o| o.kind == k).count();
    let roof = c.arch.roofs.first().map_or(String::new(), |r| {
        let key = match r.kind {
            sikkatu_model::RoofKind::Flat => "flat",
            sikkatu_model::RoofKind::Shed => "shed",
            sikkatu_model::RoofKind::Gable => "gable",
            sikkatu_model::RoofKind::Hip => "hip",
        };
        fill(
            t.roof_names.get(key).map_or("", |s| s.as_str()),
            &[("deg", sikkatu_model::input::num(r.slope_deg.0))],
        )
    });
    let mut text = fill(
        &t.explain,
        &[
            ("w", m(x1 - x0)),
            ("d", m(y1 - y0)),
            ("levels", prog.levels.to_string()),
            (
                "floor",
                sikkatu_model::input::num(((x1 - x0) * (y1 - y0)) as f64 / 1e6),
            ),
            ("doors", count(OpeningKind::Door).to_string()),
            ("windows", count(OpeningKind::Window).to_string()),
            ("roof", roof),
            ("columns", c.frame.columns.to_string()),
            ("score", sikkatu_model::input::num(c.score * 100.0) + " %"),
            ("best", best),
            ("worst", worst),
        ],
    );
    if shape == Shape::Long {
        let (long, short) = ((x1 - x0).max(y1 - y0), (x1 - x0).min(y1 - y0));
        let ratio = (long as f64 / short as f64 * 10.0).round() / 10.0;
        text.push(' ');
        text.push_str(&fill(
            &t.long_house,
            &[("ratio", sikkatu_model::input::num(ratio))],
        ));
    }
    for f in lights {
        let form = if f.corners == 4 { "box" } else { "bent" };
        text.push(' ');
        text.push_str(&fill(
            &t.second_light,
            &[
                ("name", prog.rooms[f.over].name.clone()),
                ("w", m(f.w)),
                ("d", m(f.d)),
                (
                    "form",
                    t.second_light_forms.get(form).cloned().unwrap_or_default(),
                ),
                ("open", sikkatu_model::input::num(f.area_m2.round())),
                ("pct", sikkatu_model::input::num((f.share * 100.0).round())),
            ],
        ));
    }
    if c.roof_later {
        text.push(' ');
        text.push_str(&t.roof_later);
    }
    if let Some(unmet) = sikkatu_verify::brief::unmet_sentence(&c.issues) {
        text.push(' ');
        text.push_str(&unmet);
    }
    if let Some(left) = sikkatu_verify::brief::unchecked_sentence(&c.wishes) {
        text.push(' ');
        text.push_str(&left);
    }
    text
}

/// The rooms bound by the brief (`must`, an ensuite and its bedroom) that stand on
/// different storeys, as a refusal: they would need a wall in common.
fn apart(prog: &Program) -> Option<NoCandidate> {
    let t = plan_texts();
    let rs = &prog.rooms;
    let pairs: Vec<(usize, usize)> = prog
        .links
        .iter()
        .filter(|l| l.rel == sikkatu_model::AdjacencyRule::Must && rs[l.a].level != rs[l.b].level)
        .map(|l| (l.a, l.b))
        .collect();
    let &(a, b) = pairs.first()?;
    let storey = |i: usize| (rs[i].level + 1).to_string();
    let detail = fill(
        &t.apart,
        &[
            ("a", rs[a].name.clone()),
            ("b", rs[b].name.clone()),
            ("la", storey(a)),
            ("lb", storey(b)),
        ],
    );
    let mut rooms: BTreeMap<String, usize> = BTreeMap::new();
    for &(x, y) in &pairs {
        for i in [x, y] {
            *rooms.entry(rs[i].id.to_string()).or_default() += 1;
        }
    }
    let names: Vec<String> = pairs
        .iter()
        .map(|&(x, y)| {
            fill(
                &t.pair,
                &[("a", rs[x].name.clone()), ("b", rs[y].name.clone())],
            )
        })
        .collect();
    let relax = t
        .relax
        .get("levels-apart")
        .map(|tpl| fill(tpl, &[("ids", names.join(sikkatu_model::lang::list_sep()))]))
        .into_iter()
        .collect();
    let violations = BTreeMap::from([("program-mismatch".to_string(), pairs.len())]);
    let why = detail.clone();
    let issue = Issue::new(Code::PlanNoCandidate, Vec::new(), &[("detail", detail)])
        .with_data("tried", serde_json::json!(0))
        .with_data("violations", serde_json::json!(violations));
    Some(NoCandidate {
        tried: 0,
        violations,
        rooms: BTreeMap::from([("program-mismatch".to_string(), rooms)]),
        relax,
        ways: Vec::new(),
        issue,
        why,
        told: String::new(),
        states: 0,
    })
}

fn report(bad: &[Raw], tried: usize, states: u64) -> NoCandidate {
    let t = plan_texts();
    let mut violations: BTreeMap<String, usize> = BTreeMap::new();
    let mut rooms: BTreeMap<String, BTreeMap<String, usize>> = BTreeMap::new();
    for r in bad {
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        for i in &r.errors {
            let code = i.code.as_str();
            if seen.insert(code) {
                *violations.entry(code.to_string()).or_default() += 1;
            }
            for id in &i.ids {
                *rooms
                    .entry(code.to_string())
                    .or_default()
                    .entry(id.clone())
                    .or_default() += 1;
            }
        }
    }
    let mut top: Vec<(&String, &usize)> = violations.iter().collect();
    top.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
    let mut relax: Vec<String> = top
        .iter()
        .filter_map(|(code, _)| {
            let tpl = t.relax.get(code.as_str())?;
            let mut ids: Vec<(&String, &usize)> = rooms
                .get(code.as_str())
                .map(|m| m.iter().collect())
                .unwrap_or_default();
            ids.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
            // The rooms by their names, as the user calls them (PR 3.15).
            let name = |id: &String| -> String {
                bad.iter()
                    .flat_map(|r| r.cand.arch.spaces.iter())
                    .find(|s| s.id.as_str() == id.as_str())
                    .map_or_else(|| id.clone(), |s| s.name.clone())
            };
            let names: Vec<String> = ids.iter().take(3).map(|(id, _)| name(id)).collect();
            Some(fill(
                tpl,
                &[("ids", names.join(sikkatu_model::lang::list_sep()))],
            ))
        })
        .collect();
    if tried == 0 {
        relax.extend(t.relax.get("layout").cloned());
    }
    let top_text = top
        .iter()
        .take(3)
        .map(|(c, n)| format!("{c} ({n})"))
        .collect::<Vec<_>>()
        .join(sikkatu_model::lang::list_sep());
    let detail = if tried == 0 {
        t.no_layout.clone()
    } else {
        fill(
            &t.no_candidate,
            &[("tried", tried.to_string()), ("top", top_text)],
        )
    };
    let why = detail.clone();
    let issue = Issue::new(Code::PlanNoCandidate, Vec::new(), &[("detail", detail)])
        .with_data("tried", serde_json::json!(tried))
        .with_data("violations", serde_json::json!(violations));
    NoCandidate {
        tried,
        violations,
        rooms,
        relax,
        ways: Vec::new(),
        issue,
        why,
        told: String::new(),
        states,
    }
}

/// The candidates as the canonical text of `runs/plan-<hash>/candidates.json`.
pub fn candidates_json(g: &Generated) -> String {
    #[derive(Serialize)]
    struct File<'a> {
        candidates: &'a [Candidate],
        tried: usize,
        zoned_by: &'a str,
    }
    to_canonical(&File {
        candidates: &g.candidates,
        tried: g.tried,
        zoned_by: g.zoned_by,
    })
    .expect("candidates are plain JSON")
}
