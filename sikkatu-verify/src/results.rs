// SPDX-License-Identifier: AGPL-3.0-or-later
//! The check of the analysis (PR 4.4). It reads what `solve.run` left in the directory of
//! its run ([`Results`]) and shares no code with the solver.
//!
//! * `stale-results`: the frame, its loads or the data of the norm package have changed since;
//!   then nothing else is said, for the numbers are of another house;
//! * `solver-version-mismatch`: another version of the solver made it;
//! * `equilibrium-error`: the piles do not give back what lies on the house: the loads of a
//!   case, counted from the model, and the sum of what the piles press with differ by more
//!   than [`BALANCE`], or the middles of the two are more than [`MIDDLE_MM`] apart: a load of
//!   the right size in a wrong place (PR 4.6);
//! * `hand-count-differs`: a column brings down far more or far less than the loads counted by
//!   the lever, floor by floor, without any analysis (`loads.at_foot` of `loads.build`, PR 4.6).
//!   Another program checks how the scheme is solved; this checks the scheme: a beam that does
//!   not meet its column shows here alone;
//! * `pile-overload`, `pile-uplift`: a pile carries more than it may, or is pulled up;
//! * `util-over` with `data.check` `deflection`: a floor or a beam sags more than the norms
//!   allow. An estimate for cracked concrete: the reinforcement is not known yet;
//! * `modal-mass-low`: the modes the house sways in by itself move less of it than the norms ask
//!   for along X or along Y, or some slower than the last of them were not found (PR 6.1);
//! * `solvers-differ`: another program has calculated the same house (PR 4.5) and gives other
//!   numbers, by more than its other kinds of finite elements make;
//! * `second-solver-failed`: that program was there and gave no answer. The analysis stands.
//!
//! Without a run the check is skipped ([`NO_RESULTS`]).

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::{json, Value};
use sikkatu_model::lang::{num, num2, object, ByLang, TextFile};
use sikkatu_model::modal::Modal;
use sikkatu_model::results::{scheme_hash, Results, Sag, Second, What, Why, SOLVER};
use sikkatu_model::{Code, Issue, Real};
use sikkatu_norms::weights::G;

use crate::check::{Check, CheckCtx, CheckReport, Scope};

pub const RESULTS: &str = "results";
/// Why the check does not run: the house has not been analysed.
pub const NO_RESULTS: &str = "no-results";
/// The share of the loads the piles may differ from them by.
pub const BALANCE: f64 = 1e-3;
/// How far apart their middles may be, mm.
pub const MIDDLE_MM: f64 = 10.0;
/// What a column may bring down by the analysis for what it brings by the lever: in 43 houses
/// it was between 0.78 and 1.29 of that.
pub const BY_HAND: [f64; 2] = [0.6, 1.5];
/// The columns that count: those with this share of the mean of all, or more.
const LOADED: f64 = 0.3;

/// The texts of the check (`data/texts_<lang>.json`, object `results_check`).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Texts {
    version: String,
    balance: String,
    middle: String,
    /// A column by the analysis and by hand: `{id}`, `{t}`, `{hand}`.
    by_hand: String,
    over: String,
    pulled: String,
    sag: String,
    /// How much of the house its modes move: `{x}`, `{y}` and `{need}` %, and how many modes are
    /// not found: `{n}`.
    moved: String,
    missed: String,
    /// A place where two programs differ: `{what}`, `{ours}` and `{theirs}` of `{program}`.
    differ: String,
    /// What stands between two such places, or two such columns.
    between: String,
    /// What the numbers are of, with their units.
    pile: String,
    down: String,
    axial: String,
    bend: String,
    slab: String,
    sway: String,
    /// Why there is no second calculation.
    no_start: String,
    no_time: String,
    no_output: String,
    no_error: String,
    no_answer: String,
}

impl Texts {
    fn of(&self, what: What) -> &str {
        match what {
            What::Pile => &self.pile,
            What::Down => &self.down,
            What::Axial => &self.axial,
            What::Bend => &self.bend,
            What::Slab => &self.slab,
            What::Sway => &self.sway,
        }
    }

    fn because(&self, why: Why) -> &str {
        match why {
            Why::Start => &self.no_start,
            Why::Time => &self.no_time,
            Why::Output => &self.no_output,
            Why::Error => &self.no_error,
            Why::Answer => &self.no_answer,
        }
    }
}

fn texts() -> &'static Texts {
    static T: ByLang<Texts> = ByLang::new();
    object(TextFile::Texts, "results_check", &T)
}

fn fill(text: &str, with: &[(&str, String)]) -> String {
    let mut out = text.to_string();
    for (key, v) in with {
        out = out.replace(&format!("{{{key}}}"), v);
    }
    out
}

fn found(code: Code, ids: Vec<String>, detail: String, data: Value) -> Issue {
    let mut issue = Issue::new(code, ids, &[("detail", detail)]);
    for (k, v) in data.as_object().into_iter().flatten() {
        issue = issue.with_data(k, v.clone());
    }
    issue
}

/// Whether the analysis was made for the model as it stands.
pub fn is_fresh(ctx: &CheckCtx, r: &Results) -> bool {
    let now = ctx
        .norms
        .and_then(|n| scheme_hash(ctx.model, n.hash()).ok());
    now.as_ref() == Some(&r.scheme_hash)
}

/// What the second calculation of the house says of the first.
fn of_second(s: &Second) -> Option<Issue> {
    let t = texts();
    if let Some(no) = &s.failed {
        let detail = fill(t.because(no.why), &[("detail", no.detail.clone())]);
        return Some(found(
            Code::SecondSolverFailed,
            Vec::new(),
            detail,
            json!({"program": s.program, "why": no.why, "detail": no.detail}),
        ));
    }
    let apart: Vec<_> = s.compared.iter().filter(|c| !c.agrees()).collect();
    let mut ids: Vec<String> = Vec::new();
    for c in &apart {
        if !ids.contains(&c.at) {
            ids.push(c.at.clone());
        }
    }
    let places: Vec<String> = apart
        .iter()
        .map(|c| {
            let with = [
                ("what", fill(t.of(c.what), &[("id", c.at.clone())])),
                ("ours", num(c.ours.0)),
                ("theirs", num(c.theirs.0)),
                ("program", s.program.clone()),
            ];
            fill(&t.differ, &with)
        })
        .collect();
    (!apart.is_empty()).then(|| {
        found(
            Code::SolversDiffer,
            ids,
            places.join(&t.between),
            json!({"program": s.program, "compared": apart}),
        )
    })
}

/// The columns that the analysis and the count by the lever load quite differently.
fn by_hand(ctx: &CheckCtx, r: &Results) -> Option<Issue> {
    let t = texts();
    let hand = &ctx.model.loads.at_foot;
    let mean = hand.values().map(|t| t.0).sum::<f64>() / hand.len().max(1) as f64;
    let mut columns = Vec::new();
    for c in &r.columns {
        let Some(hand) = hand.get(&c.id).filter(|t| t.0 >= LOADED * mean) else {
            continue;
        };
        let tonnes = (c.foot_kn.0 / G * 10.0).round() / 10.0;
        if !(BY_HAND[0]..=BY_HAND[1]).contains(&(tonnes / hand.0)) {
            columns.push((c.id.to_string(), tonnes, hand.0));
        }
    }
    let words = columns.iter().map(|(id, tonnes, hand)| {
        let with = [
            ("id", id.clone()),
            ("t", num(*tonnes)),
            ("hand", num(*hand)),
        ];
        fill(&t.by_hand, &with)
    });
    let detail = words.collect::<Vec<_>>().join(&t.between);
    let data = columns
        .iter()
        .map(|(id, tonnes, hand)| json!({"id": id, "t": tonnes, "by_hand_t": hand}));
    let data = json!({"columns": data.collect::<Vec<_>>()});
    let ids: Vec<String> = columns.iter().map(|c| c.0.clone()).collect();
    (!ids.is_empty()).then(|| found(Code::HandCountDiffers, ids, detail, data))
}

/// What the modes of the house leave out.
fn of_modes(m: &Modal) -> Option<Issue> {
    let t = texts();
    // Never as much as is needed when it is a little less.
    let pct = |v: Real| num((v.0 * 10.0).floor() / 10.0);
    let detail = match m.missed {
        0 => {
            let with = [
                ("x", pct(m.moved_pct.x)),
                ("y", pct(m.moved_pct.y)),
                ("need", pct(m.need_pct)),
            ];
            fill(&t.moved, &with)
        }
        n => fill(&t.missed, &[("n", n.to_string())]),
    };
    let data = json!({"moved_pct": m.moved_pct, "need_pct": m.need_pct, "missed": m.missed});
    (!m.enough()).then(|| found(Code::ModalMassLow, Vec::new(), detail, data))
}

fn issues(ctx: &CheckCtx, r: &Results) -> Vec<Issue> {
    let t = texts();
    let mut out = Vec::new();
    if r.solver != SOLVER {
        let with = [("run", r.solver.to_string()), ("now", SOLVER.to_string())];
        out.push(found(
            Code::SolverVersionMismatch,
            Vec::new(),
            fill(&t.version, &with),
            json!({"run": r.solver, "now": SOLVER}),
        ));
    }
    if !is_fresh(ctx, r) {
        out.push(Issue::new(Code::StaleResults, Vec::new(), &[]));
        return out;
    }
    out.extend(ctx.second.and_then(of_second));
    let of_run = ctx.modal.filter(|m| m.scheme_hash == r.scheme_hash);
    out.extend(of_run.and_then(of_modes));
    for c in &ctx.model.loads.cases {
        let loads: f64 = c.loads.iter().map(|l| l.kn()).sum();
        let of_case = r.balance.iter().find(|b| b.case == c.id);
        let piles = of_case.map_or(0.0, |b| b.piles_kn.0);
        if (piles - loads).abs() > BALANCE * loads.abs().max(1.0) {
            let with = [
                ("case", c.name.clone()),
                ("loads", num(loads)),
                ("piles", num(piles)),
            ];
            let data = json!({"case": c.id, "loads_kn": (loads * 100.0).round() / 100.0, "piles_kn": piles});
            let ids = vec![c.id.to_string()];
            out.push(found(
                Code::EquilibriumError,
                ids,
                fill(&t.balance, &with),
                data,
            ));
        } else if let Some(b) = of_case.filter(|b| b.apart_mm.0 > MIDDLE_MM) {
            let with = [("case", c.name.clone()), ("mm", num(b.apart_mm.0))];
            let data = json!({"case": c.id, "apart_mm": b.apart_mm});
            let ids = vec![c.id.to_string()];
            out.push(found(
                Code::EquilibriumError,
                ids,
                fill(&t.middle, &with),
                data,
            ));
        }
    }
    out.extend(by_hand(ctx, r));
    for q in &r.piles {
        let pile = ctx.model.structure.piles.iter().find(|p| p.id == q.id);
        if let Some(allow) = pile.and_then(|p| p.allow_kn).filter(|a| q.kn.0 > a.0) {
            let with = [("kn", num(q.kn.0)), ("allow", num(allow.0))];
            let data = json!({"kn": q.kn, "allow_kn": allow});
            let ids = vec![q.id.to_string()];
            out.push(found(Code::PileOverload, ids, fill(&t.over, &with), data));
        }
        if q.least_kn.0 < 0.0 {
            let with = [("kn", num(-q.least_kn.0))];
            let data = json!({"kn": q.least_kn});
            let ids = vec![q.id.to_string()];
            out.push(found(Code::PileUplift, ids, fill(&t.pulled, &with), data));
        }
    }
    let beams = r.beams.iter().map(|b| (&b.id, &b.sag));
    let slabs = r.slabs.iter().map(|s| (&s.id, &s.sag));
    for (id, sag) in slabs.chain(beams) {
        let Some(Sag {
            mm,
            span_mm,
            limit_mm,
            ..
        }) = sag
        else {
            continue;
        };
        if mm.0 > limit_mm.0 {
            let with = [
                ("mm", num(mm.0)),
                ("span", num2(span_mm.0 / 1000.0)),
                ("limit", num(limit_mm.0)),
            ];
            let data =
                json!({"check": "deflection", "mm": mm, "span_mm": span_mm, "limit_mm": limit_mm});
            out.push(found(
                Code::UtilOver,
                vec![id.clone()],
                fill(&t.sag, &with),
                data,
            ));
        }
    }
    out
}

/// The check `results`.
pub struct ResultsCheck;

impl Check for ResultsCheck {
    fn id(&self) -> &'static str {
        RESULTS
    }

    fn scope(&self) -> Scope {
        Scope::Results
    }

    fn codes(&self) -> Vec<Code> {
        vec![
            Code::StaleResults,
            Code::SolverVersionMismatch,
            Code::EquilibriumError,
            Code::HandCountDiffers,
            Code::PileOverload,
            Code::PileUplift,
            Code::UtilOver,
            Code::ModalMassLow,
            Code::SolversDiffer,
            Code::SecondSolverFailed,
        ]
    }

    fn skip(&self, ctx: &CheckCtx) -> Option<&'static str> {
        ctx.results.is_none().then_some(NO_RESULTS)
    }

    fn run(&self, ctx: &CheckCtx) -> CheckReport {
        let mut stats = BTreeMap::new();
        let mut all = Vec::new();
        if let Some(r) = ctx.results {
            all = issues(ctx, r);
            stats.insert("solved_piles".to_string(), r.piles.len() as f64);
        }
        CheckReport {
            check: RESULTS,
            scope: Scope::Results,
            model_hash: ctx.model.model_hash().ok(),
            issues: all,
            stats,
        }
    }
}
