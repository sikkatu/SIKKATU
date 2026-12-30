// SPDX-License-Identifier: AGPL-3.0-or-later
//! The suite: the order of the checks, the gate of `schema`, the fold into the answer of
//! `verify.all` and the comparison of two versions (HarnessBIM `verify/suite.py` 79-213,
//! 246-288: the order and the fold, not the formula of a score).
//!
//! `schema` runs first and always; an `error` there stops every other check, which is
//! listed in `checks_skipped` with the reason `blocked-by-schema`. Findings are sorted by
//! severity, code and first id; the answer is the same bytes on every machine except
//! `timing_ms`, which the suite measures and no check does.

use std::collections::BTreeMap;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sikkatu_model::{
    from_json_str, sort_issues, to_canonical, Issue, Project, Severity, Sha256Hex,
};

use crate::bars::BarsCheck;
use crate::brief::BriefCheck;
use crate::cad::MeshCheck;
use crate::check::{Beside, Check, CheckCtx, CheckReport, Scope};
use crate::contact::{BearingCheck, FloatingCheck, OverlapCheck, RelationsCheck};
use crate::design::DesignCheck;
use crate::export::ExportCheck;
use crate::input::InputCheck;
use crate::mep::{designed, LoadsCheck, MepInputCheck, StaleMepCheck};
use crate::norms::NormDataCheck;
use crate::packs::VendorCheck;
use crate::plan::{PlanCheck, StalePlanCheck};
use crate::rafters::RaftersCheck;
use crate::results::ResultsCheck;
use crate::rules::RulePack;
use crate::schema::{SchemaCheck, SCHEMA};
use crate::structure::{
    ContinuityCheck, LateralCheck, LoadPathCheck, PilesCheck, StaleLoadsCheck, StaleStructCheck,
};
use crate::vrf::VrfCheck;
use crate::weighed::WeightsCheck;

/// Why a check did not run.
pub const BLOCKED_BY_SCHEMA: &str = "blocked-by-schema";

/// What the suite reads: a model, or the finding that `project.json` does not parse.
pub enum Input<'a> {
    Model(&'a Project),
    Unreadable(Issue),
}

/// A check that did not run, and why.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Skipped {
    pub check: String,
    pub reason: String,
}

/// Two versions compare by `(errors, warnings)`: fewer errors first, then fewer
/// warnings. `design.iterate` and the fix loop of the agent stop by the same rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Score {
    pub errors: u64,
    pub warnings: u64,
}

impl Score {
    pub fn of(issues: &[Issue]) -> Score {
        let n = |s: Severity| issues.iter().filter(|i| i.severity == s).count() as u64;
        Score {
            errors: n(Severity::Error),
            warnings: n(Severity::Warning),
        }
    }

    /// Whether this version is better than `other`.
    pub fn better_than(self, other: Score) -> bool {
        self < other
    }
}

/// The checks of one run, with what each found.
pub struct SuiteRun {
    pub model_hash: Option<Sha256Hex>,
    pub reports: Vec<CheckReport>,
    pub skipped: Vec<Skipped>,
    /// The scope asked for; `None` for all.
    pub scope: Option<Scope>,
    /// What only the user can say and nobody has asked for (PR 4.8).
    pub unsaid: Vec<&'static str>,
    /// Whether the house has building services: only then is it told what of them is not
    /// checked (PR 8.2).
    pub services: bool,
    /// Whether they are designed, and not only spoken of (PR 8.4).
    pub designed: bool,
    pub timing_ms: u64,
    /// The time of each check that ran, in their order (PR 4.7: the trace of a session).
    pub times: Vec<(&'static str, Duration)>,
}

/// The answer of `verify.all`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct VerifyReport {
    /// `None` when `project.json` does not parse.
    pub model_hash: Option<Sha256Hex>,
    pub rules_hash: Sha256Hex,
    pub checks_run: Vec<String>,
    pub checks_skipped: Vec<Skipped>,
    pub issues: Vec<Issue>,
    pub not_verified: Vec<String>,
    pub stats: BTreeMap<String, f64>,
    pub timing_ms: u64,
}

impl VerifyReport {
    pub fn score(&self) -> Score {
        Score::of(&self.issues)
    }

    /// The answer in canonical JSON without `timing_ms`: the same bytes on every machine
    /// and every run (the form of `tests/verify/*.json`).
    pub fn steady_json(&self) -> String {
        let mut v = serde_json::to_value(self).expect("a report is plain JSON");
        if let Some(o) = v.as_object_mut() {
            o.remove("timing_ms");
        }
        to_canonical(&v).expect("a report is plain JSON")
    }
}

/// An ordered set of checks with `schema` first.
pub struct Suite {
    checks: Vec<Box<dyn Check>>,
}

impl Suite {
    /// A suite of `checks`, put in the order of the scopes (a stable sort) with `schema`
    /// first. Panics on two checks with one id or without `schema`.
    pub fn new(mut checks: Vec<Box<dyn Check>>) -> Suite {
        checks.sort_by_key(|c| (c.id() != SCHEMA, c.scope()));
        assert_eq!(
            checks.first().map(|c| c.id()),
            Some(SCHEMA),
            "no check schema"
        );
        for (i, c) in checks.iter().enumerate() {
            assert!(
                checks[..i].iter().all(|o| o.id() != c.id()),
                "check {} twice",
                c.id()
            );
        }
        Suite { checks }
    }

    /// The checks of Sikkatu.
    pub fn standard() -> &'static Suite {
        static S: OnceLock<Suite> = OnceLock::new();
        S.get_or_init(|| {
            Suite::new(vec![
                Box::new(SchemaCheck),
                Box::new(InputCheck),
                Box::new(PlanCheck),
                Box::new(StalePlanCheck),
                Box::new(NormDataCheck),
                Box::new(StaleStructCheck),
                Box::new(LoadPathCheck),
                Box::new(LateralCheck),
                Box::new(ContinuityCheck),
                Box::new(PilesCheck),
                Box::new(FloatingCheck),
                Box::new(BearingCheck),
                Box::new(OverlapCheck),
                Box::new(RelationsCheck),
                Box::new(StaleLoadsCheck),
                Box::new(WeightsCheck),
                Box::new(ResultsCheck),
                Box::new(DesignCheck),
                Box::new(BarsCheck),
                Box::new(RaftersCheck),
                Box::new(VendorCheck),
                Box::new(MepInputCheck),
                Box::new(LoadsCheck),
                Box::new(VrfCheck),
                Box::new(StaleMepCheck),
                Box::new(BriefCheck),
                Box::new(ExportCheck),
                Box::new(MeshCheck),
            ])
        })
    }

    pub fn checks(&self) -> &[Box<dyn Check>] {
        &self.checks
    }

    /// Runs the checks of `scope` (all when `None`) on the model alone; `schema` runs
    /// whatever the scope.
    pub fn run(&self, input: Input, rules: &RulePack, scope: Option<Scope>) -> SuiteRun {
        self.run_with(input, rules, scope, Beside::default())
    }

    /// [`Suite::run`] with what stands beside the model.
    pub fn run_with(
        &self,
        input: Input,
        rules: &RulePack,
        scope: Option<Scope>,
        beside: Beside,
    ) -> SuiteRun {
        let start = Instant::now();
        let selected = self
            .checks
            .iter()
            .filter(|c| c.id() == SCHEMA || scope.is_none_or(|s| c.scope() == s));
        let mut reports = Vec::new();
        let mut skipped = Vec::new();
        let mut times = Vec::new();
        let mut unsaid = Vec::new();
        let (mut services, mut whole) = (false, false);
        let model_hash;
        match input {
            Input::Unreadable(issue) => {
                model_hash = None;
                reports.push(CheckReport {
                    check: SCHEMA,
                    scope: Scope::Model,
                    model_hash: None,
                    issues: vec![issue],
                    stats: BTreeMap::new(),
                });
                // Nobody can tell whether it has building services.
                let of_services = |s: Scope| s == Scope::Mep && scope.is_none();
                for c in selected.filter(|c| c.id() != SCHEMA && !of_services(c.scope())) {
                    skipped.push(Skipped {
                        check: c.id().to_string(),
                        reason: BLOCKED_BY_SCHEMA.to_string(),
                    });
                }
            }
            Input::Model(model) => {
                model_hash = model.model_hash().ok();
                // Only the user knows of the heavy things of the house.
                let of_loads = matches!(scope, None | Some(Scope::Struct));
                if of_loads && model.design_settings.things.is_none() {
                    unsaid.push("things");
                }
                services = !model.mep.is_empty();
                whole = designed(model);
                let ctx = CheckCtx::new(model, rules, beside);
                let mut blocked = false;
                let of_house = |c: &dyn Check| match scope {
                    Some(s) if s == c.scope() => c.asked(model) || c.has(&ctx),
                    _ => c.concerns(model) || c.has(&ctx),
                };
                for c in selected.filter(|c| of_house(c.as_ref())) {
                    if blocked {
                        skipped.push(Skipped {
                            check: c.id().to_string(),
                            reason: BLOCKED_BY_SCHEMA.to_string(),
                        });
                        continue;
                    }
                    if let Some(reason) = c.skip(&ctx) {
                        skipped.push(Skipped {
                            check: c.id().to_string(),
                            reason: reason.to_string(),
                        });
                        continue;
                    }
                    let began = Instant::now();
                    let mut report = c.run(&ctx);
                    times.push((c.id(), began.elapsed()));
                    sort_issues(&mut report.issues);
                    if c.id() == SCHEMA {
                        blocked = report.issues.iter().any(|i| i.severity == Severity::Error);
                    }
                    reports.push(report);
                }
            }
        }
        SuiteRun {
            model_hash,
            reports,
            skipped,
            scope,
            unsaid,
            services,
            designed: whole,
            timing_ms: start.elapsed().as_millis() as u64,
            times,
        }
    }
}

impl SuiteRun {
    /// Every finding of the run, in report order.
    pub fn issues(&self) -> Vec<Issue> {
        let mut all: Vec<Issue> = self
            .reports
            .iter()
            .flat_map(|r| r.issues.iter().cloned())
            .collect();
        sort_issues(&mut all);
        all
    }

    pub fn score(&self) -> Score {
        Score::of(&self.issues())
    }

    /// The report of a check that ran.
    pub fn report_of(&self, check: &str) -> Option<&CheckReport> {
        self.reports.iter().find(|r| r.check == check)
    }

    /// The answer of `verify.all`. `package` is the norm package of the model, for the
    /// lines of `not_verified` that belong to it; a check skipped for a reason of
    /// `skipped` of what is not checked ([`not_verified`]) adds the lines of that reason.
    pub fn into_report(self, rules: &RulePack, package: Option<&str>) -> VerifyReport {
        let issues = self.issues();
        let mut stats: BTreeMap<String, f64> = BTreeMap::new();
        for r in &self.reports {
            for (k, v) in &r.stats {
                stats.insert(k.clone(), *v);
            }
        }
        let score = Score::of(&issues);
        let mut lines = not_verified(self.scope, package, self.services);
        for line in skipped_lines(&self.skipped) {
            if !lines.contains(&line) {
                lines.push(line);
            }
        }
        lines.extend(self.unsaid.iter().flat_map(|what| unsaid_lines(what)));
        stats.insert("errors".into(), score.errors as f64);
        stats.insert("warnings".into(), score.warnings as f64);
        VerifyReport {
            model_hash: self.model_hash,
            rules_hash: rules.hash().clone(),
            checks_run: self.reports.iter().map(|r| r.check.to_string()).collect(),
            checks_skipped: self.skipped,
            issues,
            not_verified: lines,
            stats,
            timing_ms: self.timing_ms,
        }
    }
}

#[derive(Deserialize)]
struct NotVerified {
    scopes: BTreeMap<String, Vec<String>>,
    packages: BTreeMap<String, Vec<String>>,
    /// Lines by what only the user can say (`things`).
    unsaid: BTreeMap<String, Vec<String>>,
    /// Lines by the reason a check was skipped (`no-cad-view`).
    skipped: BTreeMap<String, Vec<String>>,
}

/// What is not checked, in the language of the call (`data/texts_<lang>.json`, object
/// `not_verified`, PR 3.17).
fn not_verified_data() -> &'static NotVerified {
    static N: sikkatu_model::lang::ByLang<NotVerified> = sikkatu_model::lang::ByLang::new();
    sikkatu_model::lang::object(sikkatu_model::lang::TextFile::Texts, "not_verified", &N)
}

/// The lines of what is not checked for a run of `scope` (all when `None`) on a
/// model of the norm package `package`. The scope `mep` counts when it is asked for and when
/// the house has building services: one without them answers as before there were any.
pub fn not_verified(scope: Option<Scope>, package: Option<&str>, services: bool) -> Vec<String> {
    let data = not_verified_data();
    let mut out = Vec::new();
    for s in Scope::ALL {
        let wanted = match scope {
            None => s != Scope::Mep || services,
            Some(one) => one == s,
        };
        if wanted {
            out.extend(data.scopes.get(s.as_str()).into_iter().flatten().cloned());
        }
    }
    if let Some(p) = package {
        out.extend(data.packages.get(p).into_iter().flatten().cloned());
    }
    out
}

/// The lines of what nobody has said yet of `what`.
fn unsaid_lines(what: &str) -> Vec<String> {
    let lines = not_verified_data().unsaid.get(what);
    lines.into_iter().flatten().cloned().collect()
}

/// The lines of what is not checked for the reasons checks were skipped, in the
/// order of the skips.
pub fn skipped_lines(skipped: &[Skipped]) -> Vec<String> {
    let data = not_verified_data();
    let mut out: Vec<String> = Vec::new();
    for s in skipped {
        for line in data.skipped.get(&s.reason).into_iter().flatten() {
            if !out.contains(line) {
                out.push(line.clone());
            }
        }
    }
    out
}

/// The norm package a `project.json` text names, if it says.
fn package_of_text(text: &str) -> Option<String> {
    serde_json::from_str::<Value>(text)
        .ok()?
        .pointer("/meta/norm_package")?
        .as_str()
        .map(str::to_string)
}

/// The rule pack of the norm package of `model`. The error is the findings of a pack
/// that does not load, or `None` for a package Sikkatu does not know.
pub fn rules_of(model: &Project) -> Result<&'static RulePack, Option<Vec<Issue>>> {
    match RulePack::built_in(model.meta.norm_package.as_str()) {
        Some(Ok(r)) => Ok(r),
        Some(Err(issues)) => Err(Some(issues.clone())),
        None => Err(None),
    }
}

/// `verify.all` on a model alone: the rule pack of its norm package, the standard suite.
pub fn verify(model: &Project, scope: Option<Scope>) -> Result<VerifyReport, Option<Vec<Issue>>> {
    verify_in(model, scope, Beside::default())
}

/// `verify.all` on a model with what stands beside it: its release, its analysis and the core
/// of SikkatuCAD.
pub fn verify_in(
    model: &Project,
    scope: Option<Scope>,
    beside: Beside,
) -> Result<VerifyReport, Option<Vec<Issue>>> {
    let rules = rules_of(model)?;
    let run = Suite::standard().run_with(Input::Model(model), rules, scope, beside);
    Ok(run.into_report(rules, Some(model.meta.norm_package.as_str())))
}

/// `verify.all` on the text of a `project.json`, which may not parse.
pub fn verify_text(text: &str, scope: Option<Scope>) -> Result<VerifyReport, Option<Vec<Issue>>> {
    match from_json_str(text) {
        Ok(model) => verify(&model, scope),
        Err(issue) => {
            let package = package_of_text(text).unwrap_or_else(|| "sp-ru".to_string());
            let rules = match RulePack::built_in(&package) {
                Some(Ok(r)) => r,
                Some(Err(issues)) => return Err(Some(issues.clone())),
                None => return Err(None),
            };
            let run = Suite::standard().run(Input::Unreadable(issue), rules, scope);
            Ok(run.into_report(rules, Some(&package)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_by_errors_then_warnings() {
        let s = |errors, warnings| Score { errors, warnings };
        assert!(s(0, 9).better_than(s(1, 0)));
        assert!(s(1, 2).better_than(s(1, 3)));
        assert!(!s(1, 3).better_than(s(1, 3)));
        let mut v = vec![s(2, 0), s(0, 5), s(0, 1), s(1, 0)];
        v.sort();
        assert_eq!(v, [s(0, 1), s(0, 5), s(1, 0), s(2, 0)]);
    }

    #[test]
    fn not_verified_follows_the_scope_and_the_skips() {
        let all = not_verified(None, Some("sp-ru"), false);
        let with_lines = [Scope::Plan, Scope::Struct, Scope::Results, Scope::Design];
        let parts: Vec<String> = with_lines
            .into_iter()
            .flat_map(|s| {
                let lines = not_verified(Some(s), None, false);
                assert!(!lines.is_empty(), "{s:?}");
                lines
            })
            .collect();
        assert_eq!(all, parts, "only these scopes have lines today");
        let skip = |reason: &str| Skipped {
            check: "mesh".into(),
            reason: reason.into(),
        };
        let cad = skipped_lines(&[skip("no-cad-view"), skip("no-cad-view")]);
        assert_eq!(cad.len(), 1, "one line, once");
        assert!(cad[0].contains("IFC") && cad[0].contains("SikkatuCAD"));
        assert!(skipped_lines(&[skip("no-release")]).is_empty());
        let mep = not_verified(Some(Scope::Mep), None, false);
        assert!(!mep.is_empty());
        assert!(
            mep.iter().all(|l| !all.contains(l)),
            "mep only when asked for, or when the house has it"
        );
        let served = not_verified(None, Some("sp-ru"), true);
        assert_eq!(served, [all, mep].concat());
        assert!(not_verified(Some(Scope::Model), None, true).is_empty());
    }

    /// Heavy things are unknown until the user is asked, whether there are any or none.
    #[test]
    fn heavy_things_nobody_has_asked_for_are_not_verified() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../tests/fixtures/house-a/project.json"
        );
        let mut p = from_json_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let line = unsaid_lines("things").remove(0);
        let says = |p: &Project, scope| {
            let r = verify(p, scope).unwrap();
            r.not_verified.iter().filter(|l| **l == line).count()
        };
        assert_eq!((says(&p, None), says(&p, Some(Scope::Struct))), (1, 1));
        assert_eq!(says(&p, Some(Scope::Plan)), 0);
        p.design_settings.things = Some(Vec::new());
        assert_eq!((says(&p, None), says(&p, Some(Scope::Struct))), (0, 0));
    }
}
