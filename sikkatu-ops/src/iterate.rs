// SPDX-License-Identifier: AGPL-3.0-or-later
//! `design.iterate {max_iter?}` (PR 5.3): the cycle of design. Where a part of the house has no
//! room for the bars it needs, or a check finds it too weak, it is made larger, and the whole
//! house is reckoned anew, the frame and its foundation, the loads, the analysis and every bar,
//! until nothing is found (`sikkatu_design::iterate` is the way from one try to the next).
//!
//! What may grow: a column along X or along Y, the depth of the beams of a line and then their
//! width, the slabs of a floor or the beams that carry them, the pile caps, the raft, the grade
//! beams, how much the piles under a column may carry together, how near to each other the piles
//! under a raft stand and how far its edge goes past them. Where none of these has helped by itself all of them grow at once. The
//! kind of the foundation and the places of the columns stay. Of the houses that hold the
//! cheapest is taken, and no size is larger than it has to be.
//!
//! The rafters of a pitched roof push at the frame, so the roof is worked out with it, as
//! `roof.run` does, and anew where its beams change; that of the house that holds goes into
//! `runs/` too (PR 5.4).
//!
//! The sizes a person has fixed (`design.set`) stay as they are. When the cycle does not end
//! because of them the call fails, the model stays as it was, and the error names which of them
//! are too small and what is enough (`data.fixed`).
//!
//! The frame and the loads of the house that holds go into the model; its analysis and its bars
//! into `runs/`, with `iterations.json` beside the bars: every turn, what was wrong and what was
//! made larger. A house that does not hold leaves its best try there (`data.best_run`). The
//! frame is made anew from the plan, so the call needs neither a fresh frame nor an analysis;
//! the sizes it has grown are those of this frame: the next `struct.derive` begins from the
//! rules again.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sikkatu_design::iterate::{cycle, lacking, Cycle, Grown, Held, Judged, Reason, Sizes, Trials};
use sikkatu_design::{reinforce, Asks};
use sikkatu_model::brought::Brought;
use sikkatu_model::design::Design;
use sikkatu_model::lang::list_sep;
use sikkatu_model::rafters::{roof_inputs_hash, RoofFrame};
use sikkatu_model::rebar::Rebar;
use sikkatu_model::{
    cmp_ids, Code, FixedSize, FootingKind, Issue, Mm, Project, Real, Severity, Sha256Hex, SizeWord,
};
use sikkatu_norms::country::Country;
use sikkatu_norms::NormPackage;
use sikkatu_solve::analyse;
use sikkatu_struct::{
    build_loads, derive_grown, limits, part_of, parts, place_of, raft_room, size_of, step,
    struct_rules, LineOf, Part, Refused, Report, Size,
};
use sikkatu_verify::{verify_in, Beside, Scope};

use crate::call::{CallCode, CallError};
use crate::journal::Effect;
use crate::ops::{op_failed, rules_error};
use crate::rafters::pitched;
use crate::registry::{
    parse_args, schema_of, typed, Args, ArgsError, EffectRule, Kind, LlmUse, OpCtx, OpDef,
};
use crate::sizes::{size_json, size_text, word_of};
use crate::structure::{is_local, keep_local, local_bytes, with_local};

const OP: &str = "design.iterate";
/// The table of the turns, beside the bars of the house the cycle came to.
pub const ITERATIONS: &str = "iterations.json";
/// How many turns there are when the call does not say, and the most it may ask for.
const TURNS: u32 = 6;
const TURNS_MAX: u32 = 20;
/// The most houses reckoned at once: each takes some hundred megabytes.
const AT_ONCE: usize = 4;
/// The most ways from one house to the next.
const WAYS: usize = 6;
/// How much more the piles under a column are asked to carry with each step.
const MORE_LOAD: f64 = 0.1;
/// How much nearer to each other the piles along the walls of a raft stand with each step, and
/// the nearest, mm.
const NEARER_MM: i64 = 300;
const NEAREST_MM: i64 = 1500;
/// How much farther out the edge of a raft goes with each step, mm, and the most steps.
const OUT_MM: i64 = 100;
const OUT_MOST: u32 = 8;

/// `design.iterate {max_iter?}`.
#[derive(Default, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DesignIterateArgs {
    /// The most turns of the cycle, 6 when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_iter: Option<u32>,
    /// The files of the project with local bars, materials and piles, kept as blobs before the
    /// line is journaled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local: Option<BTreeMap<String, Sha256Hex>>,
}

impl Args for DesignIterateArgs {
    fn check(&self) -> Result<(), ArgsError> {
        if self.max_iter.is_some_and(|n| !(1..=TURNS_MAX).contains(&n)) {
            return Err(ArgsError::new("/max_iter", "arg-range"));
        }
        let names = self.local.iter().flatten().map(|(n, _)| n);
        if names
            .into_iter()
            .any(|n| !is_local(n, &crate::design::LOCAL))
        {
            return Err(ArgsError::new("/local", "arg-invalid"));
        }
        Ok(())
    }
}

fn prepare(args: &Value, root: &Path) -> Result<Value, CallError> {
    let mut a: DesignIterateArgs = typed(args)?;
    if a.local.is_none() {
        a.local = keep_local(root, &crate::design::LOCAL)?;
    }
    serde_json::to_value(a).map_err(crate::runs::internal)
}

/// One of the two sides of a part: of a column those along X and along Y, of a beam its width
/// and its depth.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Side {
    B,
    H,
}

/// What may grow; the first of these are the first to go back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Key {
    /// The slabs of a deck, the caps, the raft.
    Thick(Part),
    /// All the columns.
    Columns(Side),
    Side(Part, Side),
    /// What the piles under the column at a node have to carry together.
    Under(i64, i64),
    /// How near to each other the piles along the walls of a raft stand.
    Spacing,
    /// How far the edge of a raft goes past the piles: near an edge a pile goes through sooner.
    Edge,
}

/// The kinds of what is wrong: each is mended in ways of its own.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Mends {
    Columns,
    Slabs,
    Beams,
    Grade,
    Caps,
    Raft,
    Piles,
}

/// A house that was reckoned, with its bars where there are any.
struct House {
    model: Project,
    concrete_m3: f64,
    /// The frame of its roof, where there is one that can be worked out, and what that does to the
    /// frame of the house.
    roof: Option<Arc<RoofFrame>>,
    brought: Option<Brought>,
    bars: Option<(Design, Rebar)>,
    /// What the checks find, and the parts that have no room for their bars.
    issues: Vec<Issue>,
    weak: Vec<String>,
    /// Of the columns among them the side that bends the most.
    bent: BTreeMap<String, Side>,
}

/// What came of a try.
enum Made {
    /// No frame can be made of these sizes.
    None,
    House(Box<House>),
}

/// The frame as the rules make it, with the sizes a person has fixed as a try has them.
struct Rules {
    sizes: BTreeMap<Part, Size>,
    under: BTreeMap<(i64, i64), f64>,
}

/// These or why there is no such frame, for all the tries with the same fixed sizes.
type Known = Arc<Result<Rules, Refused>>;

/// The tries of a house.
struct Tries<'a> {
    /// The house as the rules make it.
    base: Project,
    /// The country, for its concrete and its piles, and the shops with its bars.
    land: &'a Country,
    shops: Option<&'a Country>,
    norms: &'a dyn NormPackage,
    seq: u64,
    stop: Option<Arc<AtomicBool>>,
    rules: Mutex<BTreeMap<Vec<Held>, Known>>,
    /// The frames of the roof by what they are made from.
    roofs: Mutex<BTreeMap<String, Option<Arc<RoofFrame>>>>,
}

/// The step of the sizes of a kind, and how many of them the size `s` may still grow along each
/// of its sides: a beam and a grade beam in depth.
fn room(word: SizeWord, s: Size) -> Vec<u32> {
    let steps = |from: i64, to: i64| ((to - from).max(0) / step(word)) as u32;
    match (s, limits(word)[1]) {
        (Size::Thick(t), Size::Thick(z)) => vec![steps(t, z)],
        (Size::Sides(v), Size::Sides(z)) if word == SizeWord::Columns => {
            vec![steps(v[0], z[0]), steps(v[1], z[1])]
        }
        (Size::Sides(v), Size::Sides(z)) => vec![steps(v[1], z[1])],
        _ => Vec::new(),
    }
}

/// A fixed size so many steps larger along one of the sides of [`room`].
fn more(word: SizeWord, s: Size, side: usize, steps: u32) -> Size {
    let by = i64::from(steps) * step(word);
    match s {
        Size::Thick(t) => Size::Thick(t + by),
        Size::Sides([b, h]) if word == SizeWord::Columns && side == 0 => Size::Sides([b + by, h]),
        Size::Sides([b, h]) => Size::Sides([b, h + by]),
    }
}

fn set_size(record: &mut FixedSize, s: Size) {
    match s {
        Size::Thick(t) => record.thickness_mm = Some(Mm(t)),
        Size::Sides([b, h]) => (record.b_mm, record.h_mm) = (Some(Mm(b)), Some(Mm(h))),
    }
}

impl Tries<'_> {
    /// The project of a try: the sizes a person has fixed are as they were, larger or gone.
    fn project(&self, held: &[Held]) -> Project {
        let mut p = self.base.clone();
        let sizes = std::mem::take(&mut p.design_settings.sizes);
        for (mut record, held) in sizes.into_iter().zip(held) {
            match held {
                Held::Said => {}
                Held::Free => continue,
                Held::More { side, steps } => {
                    let word = word_of(&self.base, &record.of);
                    if let Some((word, size)) = word.zip(Size::of(&record)) {
                        set_size(&mut record, more(word, size, *side, *steps));
                    }
                }
            }
            p.design_settings.sizes.push(record);
        }
        p
    }

    fn derived(
        &self,
        held: &[Held],
        grown: &sikkatu_struct::Grown,
    ) -> Result<(Project, Report), Refused> {
        derive_grown(&self.project(held), self.land, self.seq, grown)
    }

    fn kind(&self) -> sikkatu_struct::Grown {
        let choice = self.base.structure.foundation_choice.as_ref();
        sikkatu_struct::Grown {
            kind: choice.map(|c| c.kind),
            ..Default::default()
        }
    }

    /// The sizes the rules give under these fixed ones, from which the steps are counted.
    fn rules(&self, held: &[Held]) -> Known {
        let known = |r: &BTreeMap<Vec<Held>, Known>| r.get(held).cloned();
        if let Some(r) = self.rules.lock().ok().and_then(|r| known(&r)) {
            return r;
        }
        let of = self.derived(held, &self.kind()).map(|(p, report)| {
            let first = parts(&p).into_iter();
            let sizes = first.filter_map(|(part, ids)| Some((part, size_of(&p, &ids[0])?)));
            let at = |u: &sikkatu_struct::Under| match part_of(&p, u.column.as_str()) {
                Some(Part::Column(x, y)) => Some(((x, y), u.load_kn)),
                _ => None,
            };
            Rules {
                sizes: sizes.collect(),
                under: report.under.iter().filter_map(at).collect(),
            }
        });
        let of = Arc::new(of);
        if let Ok(mut all) = self.rules.lock() {
            all.insert(held.to_vec(), of.clone());
        }
        of
    }

    /// The least sizes of a try.
    fn grown(&self, rules: &Rules, grown: &Grown<Key>) -> sikkatu_struct::Grown {
        let mut out = self.kind();
        // More than the rules give and what has been added already.
        let wider = |out: &mut sikkatu_struct::Grown, part: Part, side: Side, by: i64| {
            let rule = rules.sizes.get(&part).copied();
            if let Some(rule) = rule.filter(|s| s.sides().is_some()) {
                if let Size::Sides([b, h]) = out.sizes.entry(part).or_insert(rule) {
                    *[b, h][usize::from(side == Side::H)] += by;
                }
            }
        };
        for (key, steps) in grown {
            let by = |word: SizeWord| i64::from(*steps) * step(word);
            match key {
                Key::Thick(part) => {
                    if let Some(t) = rules.sizes.get(part).and_then(|s| s.thick()) {
                        let size = Size::Thick(t + by(part.word()));
                        out.sizes.insert(*part, size);
                    }
                }
                Key::Columns(side) => {
                    let all = rules.sizes.keys().copied();
                    let all = all.filter(|p| p.word() == SizeWord::Columns);
                    all.for_each(|part| wider(&mut out, part, *side, by(SizeWord::Columns)));
                }
                Key::Side(part, side) => wider(&mut out, *part, *side, by(part.word())),
                Key::Under(x, y) => {
                    if let Some(kn) = rules.under.get(&(*x, *y)) {
                        let kn = kn * (1.0 + MORE_LOAD * f64::from(*steps));
                        out.under.insert((*x, *y), kn);
                    }
                }
                Key::Spacing => {
                    let far = struct_rules().raft.pile_span_mm;
                    let near = far - i64::from(*steps) * NEARER_MM;
                    out.pile_span_mm = Some(near.max(NEAREST_MM));
                }
                Key::Edge => out.raft_out_mm = i64::from(*steps) * OUT_MM,
            }
        }
        out
    }

    fn frame(&self, s: &Sizes<Key>) -> Result<(Project, Report), Refused> {
        let rules = self.rules(&s.held);
        match rules.as_ref() {
            Ok(rules) => self.derived(&s.held, &self.grown(rules, &s.grown)),
            Err(e) => Err(e.clone()),
        }
    }

    /// The frame of the roof of a try: none of a flat one, or where there is no way to make it.
    fn roof(&self, model: &Project) -> Option<Arc<RoofFrame>> {
        pitched(model)?;
        let key = roof_inputs_hash(model).ok()?.to_string();
        if let Some(known) = self.roofs.lock().ok().and_then(|r| r.get(&key).cloned()) {
            return known;
        }
        let found = crate::rafters::worked_out(model)
            .ok()
            .map(|r| Arc::new(r.0));
        if let Ok(mut all) = self.roofs.lock() {
            all.insert(key, found.clone());
        }
        found
    }

    /// The frame with its loads, its analysis and its bars.
    fn reckoned(&self, mut model: Project) -> Result<House, CallError> {
        let built = build_loads(&model, self.seq);
        let (loads, report) = built.map_err(|e| crate::loads::refused(OP, &model, e))?;
        crate::loads::put(&mut model, loads);
        let analysis = analyse(&model, self.norms).map_err(|e| crate::solve::refused(OP, e))?;
        let mut issues = crate::solve::findings(OP, &model, &analysis.results, None, None)?;
        let (run, _) = crate::solve::run_of(&analysis.results)?;
        let roof = self.roof(&model);
        let forces = &analysis.forces;
        let brought = crate::design::brought_by(OP, &model, self.norms, roof.as_deref(), forces)?;
        let asks = Asks {
            forces,
            analysis: &run,
            scheme_hash: &analysis.results.scheme_hash,
            roof: crate::design::over(roof.as_deref(), brought.as_ref()),
        };
        let bars = reinforce(&model, asks, self.norms, self.shops);
        let mut weak = Vec::new();
        let bars = match bars {
            Ok(x) => Some(x),
            Err(sikkatu_design::Refused::TooWeak(ids)) => {
                weak = ids;
                None
            }
            Err(e) => return Err(crate::design::refused(OP, &model, e)),
        };
        if let Some((design, rebar)) = &bars {
            let of = (design, rebar);
            let acting = (forces, brought.as_ref());
            let found = crate::design::findings(OP, &model, of, acting, roof.as_deref())?;
            issues.extend(found);
        }
        let bent = |id: &String| {
            let bar = analysis.forces.bars.iter().find(|b| &b.id == id)?;
            let most = |m: &[Vec<Real>]| {
                let all = m.iter().flatten().map(|v| v.0.abs());
                all.fold(0.0, f64::max)
            };
            // The side along X takes the moment about the other axis.
            let along_x = most(&bar.mz) >= most(&bar.my);
            Some((id.clone(), if along_x { Side::B } else { Side::H }))
        };
        Ok(House {
            bent: weak.iter().filter_map(bent).collect(),
            model,
            concrete_m3: report.concrete_m3,
            roof,
            brought,
            bars,
            issues,
            weak,
        })
    }
}

/// The part a finding is of: a bar is of its part, `bem-4.b1002`.
fn part_name(id: &str) -> String {
    id.split('.').next().unwrap_or(id).to_string()
}

impl House {
    /// What is wrong with it, and what it costs, in kilograms of steel: a cubic metre of
    /// concrete costs as much as a hundred of them, a metre of a pile as fifteen.
    fn judged(&self) -> Judged {
        const M3: f64 = 100.0;
        const PILE_M: f64 = 15.0;
        let error = |i: &&Issue| i.severity == Severity::Error;
        let named = |i: &Issue| {
            let id = i.ids.first().map(|id| part_name(id));
            (i.code.to_string(), id.unwrap_or_default())
        };
        // A house without bars does not hold, whether a part of it is named or not.
        let nobody = (self.bars.is_none() && self.weak.is_empty()).then(String::new);
        let weak = self.weak.iter().cloned().chain(nobody);
        let weak = weak.map(|id| ("design-too-weak".to_string(), id));
        let wrong = self.issues.iter().filter(error).map(named);
        let warnings = self.issues.iter().filter(|i| !error(i)).count();
        let steel = self.bars.as_ref().map_or(0.0, |(d, _)| d.summary.kg.0);
        let piles = self.model.structure.piles.iter();
        let piles: i64 = piles.map(|p| p.length_mm.0).sum();
        Judged {
            refused: false,
            bare: self.bars.is_none(),
            wrong: wrong.chain(weak).collect(),
            warnings,
            price: steel + M3 * self.concrete_m3 + PILE_M * piles as f64 / 1000.0,
        }
    }
}

/// The lines of beams that carry a slab: those of its floor along its edges.
fn carriers(p: &Project, slab: &str) -> Vec<LineOf> {
    let Some(q) = p.structure.slabs.iter().find(|s| s.id.as_str() == slab) else {
        return Vec::new();
    };
    let Some(Part::Deck(deck)) = part_of(p, slab) else {
        return Vec::new();
    };
    let range = |v: &mut dyn Iterator<Item = i64>| {
        v.fold((i64::MAX, i64::MIN), |(a, b), v| (a.min(v), b.max(v)))
    };
    let x = range(&mut q.contour.iter().map(|c| c.0 .0));
    let y = range(&mut q.contour.iter().map(|c| c.1 .0));
    // The edge of a slab lies on the axis of its beam or at its outer face.
    let near = |v: i64, (a, b): (i64, i64)| (v - a).abs() <= 500 || (v - b).abs() <= 500;
    let all = parts(p).into_keys().filter_map(|part| match part {
        Part::Beam(l) if l.deck == deck => Some(l),
        _ => None,
    });
    all.filter(|l| near(l.pos, if l.along_x { y } else { x }))
        .collect()
}

/// The lines of beams that go through the column at a node, along X or along Y.
fn through(p: &Project, (x, y): (i64, i64), along_x: bool) -> Vec<LineOf> {
    let all = parts(p).into_keys().filter_map(|part| match part {
        Part::Beam(l) if l.along_x == along_x => Some(l),
        _ => None,
    });
    all.filter(|l| l.pos == if along_x { y } else { x })
        .collect()
}

impl Trials for Tries<'_> {
    type Key = Key;
    type Made = Made;
    type Stop = CallError;

    fn judge(&self, s: &Sizes<Key>) -> Result<(Judged, Made), CallError> {
        let stop = self.stop.as_ref();
        if stop.is_some_and(|s| s.load(Ordering::Relaxed)) {
            return Err(crate::llm::stopped(OP));
        }
        match self.frame(s) {
            Ok((model, _)) => {
                let house = self.reckoned(model)?;
                Ok((house.judged(), Made::House(Box::new(house))))
            }
            Err(_) => {
                let judged = Judged {
                    refused: true,
                    bare: true,
                    wrong: BTreeSet::new(),
                    warnings: 0,
                    price: f64::INFINITY,
                };
                Ok((judged, Made::None))
            }
        }
    }

    fn ways(&self, s: &Sizes<Key>, judged: &Judged, made: &Made, again: usize) -> Vec<Grown<Key>> {
        let Made::House(house) = made else {
            return Vec::new();
        };
        let p = &house.model;
        // Of every kind of what is wrong its ways, each with all that grows together.
        let mut kinds: BTreeMap<Mends, Vec<BTreeSet<Key>>> = BTreeMap::new();
        let mut mend = |kind: Mends, ways: Vec<Vec<Key>>| {
            let all = kinds.entry(kind).or_default();
            all.resize(ways.len().max(all.len()), BTreeSet::new());
            all.iter_mut().zip(ways).for_each(|(a, w)| a.extend(w));
        };
        let deeper = |lines: Vec<LineOf>| -> Vec<Key> {
            let of = lines.into_iter().map(|l| Key::Side(Part::Beam(l), Side::H));
            of.collect()
        };
        for (_, id) in &judged.wrong {
            match part_of(p, id) {
                Some(part @ Part::Column(x, y)) => {
                    // Along the side that bends the most, along the other one, all of them, or
                    // deeper beams on that side of it.
                    let side = house.bent.get(id).copied().unwrap_or(Side::B);
                    let other = if side == Side::B { Side::H } else { Side::B };
                    let ways = vec![
                        vec![Key::Side(part, side)],
                        vec![Key::Side(part, other)],
                        vec![Key::Columns(side)],
                        deeper(through(p, (x, y), side == Side::B)),
                    ];
                    mend(Mends::Columns, ways);
                }
                Some(part @ Part::Deck(_)) => {
                    let ways = vec![vec![Key::Thick(part)], deeper(carriers(p, id))];
                    mend(Mends::Slabs, ways);
                }
                Some(part @ Part::Beam(_)) => {
                    let ways = [Side::H, Side::B].map(|side| vec![Key::Side(part, side)]);
                    mend(Mends::Beams, ways.into());
                }
                Some(part @ Part::Grade { .. }) => {
                    let ways = [Side::H, Side::B].map(|side| vec![Key::Side(part, side)]);
                    mend(Mends::Grade, ways.into());
                }
                Some(part @ Part::Caps) => {
                    let of = p.structure.footings.iter().find(|f| f.id.as_str() == id);
                    let on = of.and_then(|f| f.piles.first());
                    let piles = on.and_then(|q| under(p, q.as_str()));
                    let ways = vec![vec![Key::Thick(part)], piles.into_iter().collect()];
                    mend(Mends::Caps, ways);
                }
                Some(part @ Part::Raft) => {
                    let ways = [Key::Thick(part), Key::Spacing, Key::Edge];
                    mend(Mends::Raft, ways.map(|k| vec![k]).into());
                }
                None => mend(Mends::Piles, vec![under(p, id).into_iter().collect()]),
            }
        }
        let kinds = kinds.into_values().map(|mut ways| {
            ways.retain(|w| !w.is_empty());
            ways
        });
        let kinds: Vec<Vec<BTreeSet<Key>>> = kinds.filter(|w| !w.is_empty()).collect();
        // One way of each kind together with one of each other, the first ones first.
        let mut picks: Vec<Vec<usize>> = vec![Vec::new()];
        for ways in &kinds {
            let longer = |p: &Vec<usize>| {
                let p = p.clone();
                (0..ways.len()).map(move |i| [p.as_slice(), &[i]].concat())
            };
            picks = picks.iter().flat_map(longer).collect();
        }
        picks.sort_by_key(|p| p.iter().sum::<usize>());
        let picks = picks.into_iter().filter(|p| !p.is_empty()).map(|pick| {
            let ways = pick.iter().zip(&kinds);
            let keys = ways.flat_map(|(i, w)| w[*i].iter().copied());
            (keys.collect::<BTreeSet<Key>>(), again)
        });
        // What has not helped one by one may help together: all of it at once, and farther. What
        // of it is larger in vain goes back once the house holds.
        let whole = kinds
            .iter()
            .flatten()
            .flatten()
            .copied()
            .collect::<BTreeSet<Key>>();
        let whole = (again > 1 && !whole.is_empty()).then_some((whole, again + 1));
        let mut out: Vec<Grown<Key>> = Vec::new();
        for (keys, times) in whole.into_iter().chain(picks) {
            let mut grown = s.grown.clone();
            for k in keys {
                // One step more, then three, then seven; as many at once where fewer of
                // something else have not helped.
                let steps = grown.entry(k).or_default();
                *steps = (2 * *steps + 1).max((1 << times) - 1);
            }
            let grown = self.within(s, grown);
            if !out.contains(&grown) && self.differs(s, &grown, p) {
                out.push(grown);
            }
            if out.len() >= WAYS {
                break;
            }
        }
        out
    }

    fn at_once(&self) -> usize {
        std::thread::available_parallelism().map_or(1, |n| n.get().min(AT_ONCE))
    }
}

/// What the piles beside the pile `id` are asked to carry: under its column, or under the raft.
fn under(p: &Project, id: &str) -> Option<Key> {
    let s = &p.structure;
    let pile = s.piles.iter().find(|q| q.id.as_str() == id)?;
    let raft = |f: &&sikkatu_model::Footing| f.kind == FootingKind::Raft;
    if s.footings
        .iter()
        .any(|f| raft(&f) && f.piles.contains(&pile.id))
    {
        let own = pile.column.as_ref();
        let own = own.and_then(|c| part_of(p, c.as_str()));
        return Some(match own {
            Some(Part::Column(x, y)) => Key::Under(x, y),
            _ => Key::Spacing,
        });
    }
    match part_of(p, pile.column.as_ref()?.as_str())? {
        Part::Column(x, y) => Some(Key::Under(x, y)),
        _ => None,
    }
}

impl Tries<'_> {
    /// Steps no farther than there is room for them.
    fn within(&self, s: &Sizes<Key>, mut grown: Grown<Key>) -> Grown<Key> {
        let rules = self.rules(&s.held);
        let Ok(rules) = rules.as_ref() else {
            return grown;
        };
        let further = |part: &Part, side: Side| -> Option<u32> {
            let k = usize::from(side == Side::H);
            let own = rules.sizes.get(part)?.sides()?[k];
            let most = limits(part.word())[1].sides()?[k];
            Some(((most - own).max(0) / step(part.word())) as u32)
        };
        // A raft of another thickness has other piles, and its edge goes round these.
        let edge = grown.contains_key(&Key::Edge).then(|| {
            let mut rest = Sizes {
                grown: grown.clone(),
                held: s.held.clone(),
            };
            rest.grown.remove(&Key::Edge);
            let frame = self.frame(&rest);
            frame.map_or(0, |(p, _)| raft_room(&p, OUT_MM, OUT_MOST))
        });
        for (key, steps) in &mut grown {
            let most = match key {
                Key::Thick(part) => {
                    let own = rules.sizes.get(part);
                    own.and_then(|s| room(part.word(), *s).first().copied())
                }
                Key::Columns(side) => {
                    let all = rules.sizes.keys();
                    let all = all.filter(|p| p.word() == SizeWord::Columns);
                    all.filter_map(|p| further(p, *side)).max()
                }
                Key::Side(part, side) => further(part, *side),
                Key::Under(..) => None,
                Key::Spacing => {
                    let far = struct_rules().raft.pile_span_mm;
                    Some(((far - NEAREST_MM) / NEARER_MM) as u32)
                }
                Key::Edge => edge,
            };
            *steps = (*steps).min(most.unwrap_or(u32::MAX));
        }
        grown.retain(|_, steps| *steps > 0);
        grown
    }

    /// Whether the frame of these sizes is another one than `now`: a size a person has fixed and
    /// one a window is in the way of do not grow.
    fn differs(&self, s: &Sizes<Key>, grown: &Grown<Key>, now: &Project) -> bool {
        let next = self.frame(&Sizes {
            grown: grown.clone(),
            held: s.held.clone(),
        });
        let Ok((next, _)) = next else {
            return false;
        };
        let sizes = |p: &Project| -> BTreeMap<String, Option<Size>> {
            let ids = parts(p).into_values().flatten();
            ids.map(|id| (id.clone(), size_of(p, &id))).collect()
        };
        let (a, b) = (&next.structure, &now.structure);
        sizes(&next) != sizes(now) || a.piles != b.piles || a.footings != b.footings
    }
}

/// How much of its strength a part uses with its bars.
fn used(d: &Design, id: &str) -> Option<f64> {
    let most = |v: &mut dyn Iterator<Item = f64>| v.reduce(f64::max);
    if let Some(c) = d.columns.iter().find(|c| c.id.as_str() == id) {
        return Some(c.used.0);
    }
    let mut spans = d.lines.iter().flat_map(|l| &l.spans);
    if let Some(s) = spans.find(|s| s.id == id) {
        let faces = s.top.iter().flatten().chain(&s.bottom).map(|f| f.used.0);
        return most(&mut faces.chain([s.ties.used.0]));
    }
    let mut slabs = d.plates.iter().flat_map(|p| &p.slabs);
    if let Some(s) = slabs.find(|s| s.id == id) {
        return most(&mut s.top.iter().chain(&s.bottom).map(|f| f.used.0));
    }
    d.caps
        .iter()
        .find(|c| c.id.as_str() == id)
        .map(|c| c.used.0)
}

/// The parts of two frames of one plan that have another size in the second, alike ones
/// together.
fn changed(was: &Project, now: &Project, design: Option<&Design>) -> Vec<Value> {
    let mut by: Vec<([Size; 2], Vec<String>)> = Vec::new();
    for id in parts(now).into_values().flatten() {
        let Some(pair) = size_of(was, &id).zip(size_of(now, &id)) else {
            continue;
        };
        if pair.0 == pair.1 {
            continue;
        }
        let pair = [pair.0, pair.1];
        match by.iter_mut().find(|g| g.0 == pair) {
            Some(g) => g.1.push(id),
            None => by.push((pair, vec![id])),
        }
    }
    by.iter_mut()
        .for_each(|g| g.1.sort_by(|a, b| cmp_ids(a, b)));
    by.sort_by(|a, b| cmp_ids(&a.1[0], &b.1[0]));
    let one = |(pair, ids): ([Size; 2], Vec<String>)| {
        let [was, size] = pair.map(size_json);
        let most = design.and_then(|d| {
            let all = ids.iter().filter_map(|id| used(d, id));
            all.reduce(f64::max)
        });
        let mut v = json!({"ids": ids, "was": was, "size": size});
        if let Some(most) = most {
            v["used"] = json!((most * 1000.0).round() / 1000.0);
        }
        v
    };
    by.into_iter().map(one).collect()
}

/// How much farther out the edge of the raft goes in the second of two frames, mm, when it does.
fn wider(was: &Project, now: &Project) -> Option<i64> {
    let edge = |p: &Project| {
        let rafts = p
            .structure
            .footings
            .iter()
            .filter(|f| f.kind == FootingKind::Raft);
        rafts
            .flat_map(|f| f.contour.iter().flatten())
            .map(|v| v.0 .0)
            .min()
    };
    let by = edge(was)? - edge(now)?;
    (by != 0).then_some(by)
}

/// The piles of two frames, when there are more or fewer of them.
fn piles(was: &Project, now: &Project) -> Option<Value> {
    let [a, b] = [was, now].map(|p| p.structure.piles.len());
    (a != b).then(|| json!({"was": a, "now": b}))
}

/// `iterations.json`: every turn, what was wrong and what was made larger.
fn table(t: &Tries, c: &Cycle<Tries>) -> Result<String, CallError> {
    let mut before = t.base.clone();
    let mut turns = Vec::new();
    for (n, turn) in c.turns.iter().enumerate() {
        let wrong = turn.judged.wrong.iter();
        let wrong = wrong.map(|(code, id)| json!({"code": code, "id": id}));
        let mut v = json!({
            "n": n + 1,
            // How many houses were tried to come here; none where sizes only went back.
            "tried": turn.ways,
            "wrong": wrong.collect::<Vec<Value>>(),
            "warnings": turn.judged.warnings,
        });
        if turn.judged.price.is_finite() {
            v["price_kg"] = json!(turn.judged.price.round());
        }
        if let Ok((now, _)) = t.frame(&turn.sizes) {
            v["changed"] = json!(changed(&before, &now, None));
            if let Some(piles) = piles(&before, &now) {
                v["piles"] = piles;
            }
            if let Some(by) = wider(&before, &now) {
                v["raft_out_mm"] = json!(by);
            }
            before = now;
        }
        turns.push(v);
    }
    let text = serde_json::to_string_pretty(&json!({
        "format": "sikkatu-iterations",
        "version": 1,
        "reason": c.reason,
        "turns": turns,
    }));
    text.map(|t| t + "\n").map_err(crate::runs::internal)
}

/// Writes the runs of a house, its analysis and its bars, and what an answer says of them.
fn keep(
    ctx: &OpCtx,
    norms: &dyn NormPackage,
    house: &House,
    table: &str,
) -> Result<(String, Value), CallError> {
    let file = [(ITERATIONS, table.as_bytes())];
    let Some((design, rebar)) = &house.bars else {
        let (run, _, _) = crate::solve::solved(OP, &house.model, norms, ctx, &file)?;
        return Ok((run, json!({})));
    };
    let (run, a, second) = crate::solve::solved(OP, &house.model, norms, ctx, &[])?;
    let (roof, brought) = (house.roof.as_deref(), house.brought.as_ref());
    let framed = roof.map(|f| crate::rafters::written(ctx, &house.model, f));
    let framed = framed.transpose()?;
    let of = (design, rebar);
    let (bars, mut answer) = crate::design::written(ctx, of, brought, &file)?;
    debug_assert_eq!(run, design.analysis);
    let framed = framed.as_ref().map(|f| f.run.as_str());
    crate::design::under_roof(&mut answer, &house.model, framed);
    answer["second"] = crate::second::said(second.as_ref());
    let (modal, second) = (Some(&a.modal), second.as_ref());
    let mut issues = crate::solve::findings(OP, &house.model, &a.results, modal, second)?;
    let acting = (&a.forces, brought);
    let found = crate::design::findings(OP, &house.model, of, acting, roof)?;
    issues.extend(found);
    answer["issues"] = json!(issues);
    Ok((bars, answer))
}

/// Why no size a person has not fixed helps: the error of the call, with what is enough for
/// those that are too small.
fn failed(t: &Tries, ctx: &OpCtx, c: Cycle<Tries>, turns: usize) -> Result<CallError, CallError> {
    let said = &t.base.design_settings.sizes;
    let words: Vec<Option<(SizeWord, Size)>> = said
        .iter()
        .map(|s| word_of(&t.base, &s.of).zip(Size::of(s)))
        .collect();
    let rooms: Vec<Vec<u32>> = words
        .iter()
        .map(|w| w.map_or(Vec::new(), |(word, size)| room(word, size)))
        .collect();
    let small = match said.is_empty() {
        true => None,
        false => lacking(t, &rooms, turns)?,
    };
    let mut fixed: Vec<Value> = Vec::new();
    let mut list: Vec<String> = Vec::new();
    if let Some((lacks, house)) = &small {
        for l in lacks {
            let Some((word, now)) = words[l.of] else {
                continue;
            };
            let enough = match l.enough {
                Held::More { side, steps } => Some(more(word, now, side, steps)),
                // What the program takes, the same for every part it is of.
                _ => {
                    let of = &said[l.of].of;
                    let Made::House(house) = &house.made else {
                        continue;
                    };
                    let all = parts(&house.model).into_values().flatten();
                    let mine = all.filter(|id| {
                        id == of || word_of(&house.model, id) == Some(word) && !of.contains('-')
                    });
                    let sizes: Vec<Size> =
                        mine.filter_map(|id| size_of(&house.model, &id)).collect();
                    largest(&sizes)
                }
            };
            let Some(enough) = enough else { continue };
            let of = &said[l.of].of;
            fixed.push(json!({"of": of, "now": size_json(now), "enough": size_json(enough)}));
            list.push(format!(
                "{of}: {} \u{2192} {}",
                size_text(now),
                size_text(enough)
            ));
        }
    }
    let table = table(t, &c)?;
    let best = match &c.made {
        Made::House(h) => Some(keep(ctx, t.norms, h, &table)?.0),
        Made::None => None,
    };
    let ids: Vec<String> = c.judged.wrong.iter().map(|w| w.1.clone()).collect();
    let ids: Vec<String> = ids.into_iter().filter(|id| !id.is_empty()).collect();
    let (reason, vars) = match (list.is_empty(), said.is_empty()) {
        (false, _) => ("iterate-fixed-small", [("list", list.join("; "))]),
        (true, false) => ("iterate-not-fixed", [("list", ids.join(list_sep()))]),
        (true, true) => ("iterate-no-size", [("list", ids.join(list_sep()))]),
    };
    let detail = crate::call::reason_text(reason).replace("{list}", &vars[0].1);
    let mut issues = vec![Issue::new(
        Code::DesignNotConverged,
        ids.clone(),
        &[("detail", detail)],
    )];
    if let Made::House(h) = &c.made {
        let error = |i: &&Issue| i.severity == Severity::Error;
        issues.extend(h.issues.iter().filter(error).cloned());
    }
    let mut e = op_failed(OP, reason, &vars)
        .data("ended", json!(c.reason))
        .data("iterations", json!(c.turns.len()))
        .data("ids", json!(ids))
        .data("fixed", json!(fixed));
    if let Some(run) = best {
        e = e.data("best_run", json!(run));
    }
    Ok(e.issues(issues))
}

/// The largest of some sizes along each side.
fn largest(of: &[Size]) -> Option<Size> {
    of.iter().copied().reduce(|a, b| match (a, b) {
        (Size::Thick(a), Size::Thick(b)) => Size::Thick(a.max(b)),
        (Size::Sides(a), Size::Sides(b)) => Size::Sides([a[0].max(b[0]), a[1].max(b[1])]),
        (a, _) => a,
    })
}

/// `design.iterate`.
fn design_iterate(model: &mut Project, args: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    let a: DesignIterateArgs = typed(args)?;
    let package = model.meta.norm_package.as_str();
    let norms = sikkatu_norms::package(package).ok_or_else(|| {
        let package = [("package", package.to_string())];
        op_failed(OP, "norm-package-unknown", &package)
    })?;
    let place = place_of(model);
    let kinds = ["materials", "piles"];
    let files = local_bytes(OP, ctx, a.local.as_ref(), &kinds)?;
    let (land, _) = with_local(OP, &place, &files)?;
    let shops = crate::design::shops_here(OP, model, ctx, a.local.as_ref())?;
    // The frame of the rules. Its foundation stays of this kind whatever grows.
    let rules = sikkatu_struct::derive(model, &land, ctx.seq);
    let (mut base, _) = rules.map_err(|e| crate::structure::refused(OP, model, e))?;
    // The loads there are lie on the frame there was: they name piles this one may not have.
    base.loads = Default::default();
    let beside = Beside::default();
    let report =
        verify_in(&base, Some(Scope::Struct), beside).map_err(|e| rules_error(OP, &base, e))?;
    let stops = |i: &Issue| i.severity == Severity::Error;
    let stops: Vec<Issue> = report.issues.into_iter().filter(stops).collect();
    if !stops.is_empty() {
        // No size mends these: a report of the ground is wanting, or a span is too long.
        let op = [("op", OP.to_string())];
        let e = CallError::with_reason(CallCode::ChecksBlocked, "checks-gate", &op);
        return Err(e.issues(stops));
    }
    let held = vec![Held::Said; base.design_settings.sizes.len()];
    let turns = a.max_iter.unwrap_or(TURNS) as usize;
    let tries = Tries {
        base,
        land: &land,
        shops: shops.as_ref(),
        norms,
        seq: ctx.seq,
        stop: ctx.llm.stop_flag(),
        rules: Mutex::new(BTreeMap::new()),
        roofs: Mutex::new(BTreeMap::new()),
    };
    let c = cycle(&tries, held, turns)?;
    let house = match (c.reason, &c.made) {
        (Reason::Converged, Made::House(h)) => h,
        _ => return Err(failed(&tries, ctx, c, turns)?),
    };
    let (run, mut answer) = keep(ctx, norms, house, &table(&tries, &c)?)?;
    // Beside the frame there was, or the one of the rules where there was none.
    let was = match model.structure.columns.is_empty() {
        true => &tries.base,
        false => &*model,
    };
    let design = house.bars.as_ref().map(|b| &b.0);
    answer["reason"] = json!(c.reason);
    answer["iterations"] = json!(c.turns.len());
    answer["best_run"] = json!(run);
    answer["changed"] = json!(changed(was, &house.model, design));
    if let Some(piles) = piles(was, &house.model) {
        answer["piles"] = piles;
    }
    if let Some(by) = wider(was, &house.model) {
        answer["raft_out_mm"] = json!(by);
    }
    *model = house.model.clone();
    Ok(answer)
}

/// The operation of the cycle.
pub fn ops() -> Vec<OpDef> {
    vec![OpDef {
        name: OP,
        effect: EffectRule::Fixed(Effect::Destructive),
        llm: LlmUse::None,
        agent: true,
        phase: 5,
        kind: Kind::Write(design_iterate),
        args: parse_args::<DesignIterateArgs>,
        schema: schema_of::<DesignIterateArgs>,
        prepare: Some(prepare),
    }]
}
