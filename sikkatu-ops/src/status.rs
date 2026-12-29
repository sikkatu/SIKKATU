// SPDX-License-Identifier: AGPL-3.0-or-later
//! Where a project stands (PR 3.6): `project.status` and `project.list`.
//!
//! The stage comes from the project alone, never from a conversation: the dialogue
//! carries on after a restart from the same place, and an outside agent sees what the
//! chat sees. The stages, in order:
//!
//! | stage | while |
//! | --- | --- |
//! | `input` | the brief lacks a field without which no plan is made |
//! | `summary` | the brief is whole, but its summary is not confirmed as it stands |
//! | `plan` | the brief is confirmed and there is no plan yet |
//! | `edit` | a plan is in the model and no frame yet |
//! | `structure` | the frame is in the model (phase 4) |
//! | `analysis` | the house has been analysed as it stands (`solve.run`, PR 4.4) |
//! | `design` | its columns, beams, slabs and caps have their bars (`design.run`, PR 5.2) |
//!
//! `release` follows with phase 6.
//!
//! `project.status`: the stage, the findings of the checks of the model (`error` and
//! `warning`), the stale blocks (`stale-*`), what the brief lacks with at most three
//! questions, the variants of a plan made for the brief as it stands, the analysis the
//! project has and whether it is of the house as it stands (`analysis`), so of the bars
//! (`design`) and of the rafters (`roof`), whether a draft of
//! a report waits for the answers of the user (`geology_draft`, PR 3.9), and which
//! operations the gates of the checks let through now. The model reads the same in
//! `sikkatu chat`.
//!
//! `project.list {dir?}`: the projects of a directory (in the CLI `dir`, by default the
//! current one; over HTTP and MCP the directory of projects, and `dir` is refused), each
//! with its name, title, time of the last change and stage. Not journaled: it opens no
//! project.

use std::fs;
use std::io;
use std::path::Path;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sikkatu_brief::{missing, summary_hash};
use sikkatu_model::{from_json_str, Code, Issue, Project, Severity};
use sikkatu_verify::{blocking, rules_of, Beside, Input, Suite, GATES};

use crate::call::{CallCode, CallError};
use crate::cooling::{loads_of, Cooled};
use crate::design::{design_of, Designed};
use crate::ops::{op_failed, rules_error};
use crate::rafters::{roof_of, Framed};
use crate::registry::{typed, Args, Kind, OpCtx, Registry};
use crate::runs::{analysis_of, Analysed};
use crate::vendor::OnDisk;

/// Where a project stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Input,
    Summary,
    Plan,
    Edit,
    Structure,
    Analysis,
    Design,
    Release,
}

impl Stage {
    pub fn as_str(self) -> &'static str {
        match self {
            Stage::Input => "input",
            Stage::Summary => "summary",
            Stage::Plan => "plan",
            Stage::Edit => "edit",
            Stage::Structure => "structure",
            Stage::Analysis => "analysis",
            Stage::Design => "design",
            Stage::Release => "release",
        }
    }

    pub fn parse(s: &str) -> Option<Stage> {
        [
            Stage::Input,
            Stage::Summary,
            Stage::Plan,
            Stage::Edit,
            Stage::Structure,
            Stage::Analysis,
            Stage::Design,
            Stage::Release,
        ]
        .into_iter()
        .find(|x| x.as_str() == s)
    }
}

/// What has been worked out of a house and stands beside its model: the analysis, the bars, the
/// frame of the roof and how much cooling the rooms need. Whoever has the house checked takes it
/// from here, so all of them find the same.
pub(crate) struct Worked {
    pub analysis: Option<Analysed>,
    pub design: Option<Designed>,
    pub roof: Option<Framed>,
    pub cooling: Option<Cooled>,
    climate: bool,
    packs: OnDisk,
}

impl Worked {
    /// That of the project in `root`, whose model is `model`.
    pub(crate) fn of(root: &Path, model: &Project) -> Worked {
        Worked {
            analysis: analysis_of(root, model),
            design: design_of(root, model),
            roof: roof_of(root, model),
            cooling: loads_of(root, model),
            climate: root.join(sikkatu_mep::heat::climate::FILE).is_file(),
            packs: OnDisk(root.to_path_buf()),
        }
    }

    /// For the checks.
    pub(crate) fn beside(&self) -> Beside<'_> {
        let (analysis, design) = (self.analysis.as_ref(), self.design.as_ref());
        let (roof, cooling) = (self.roof.as_ref(), self.cooling.as_ref());
        Beside {
            results: analysis.map(|a| &a.results),
            modal: analysis.and_then(|a| a.modal.as_ref()),
            second: analysis.and_then(|a| a.second.as_ref()),
            design: design.map(|d| &d.design),
            design_rules: design.and_then(|d| d.rules.as_ref()),
            roof_now: design.and_then(|d| d.roof.as_ref()),
            rafters: roof.map(|f| &f.frame),
            rafters_rules: roof.and_then(|f| f.rules.as_ref()),
            packs: Some(&self.packs),
            cooling: cooling.map(|c| &c.loads),
            cooling_now: cooling.and_then(|c| c.now.as_ref()),
            climate: Some(self.climate),
            ..Beside::default()
        }
    }

    /// The stage of the house.
    pub(crate) fn stage(&self, model: &Project) -> Stage {
        stage_in(model, self.analysis.as_ref(), self.design.as_ref())
    }
}

/// The stage of the project in `root`: that of its model, whether it has been analysed as it
/// stands and whether its bars are chosen.
pub(crate) fn stage_in(
    model: &Project,
    analysis: Option<&Analysed>,
    design: Option<&Designed>,
) -> Stage {
    match stage_of(model) {
        Stage::Structure if analysis.is_some_and(|a| a.fresh) => {
            match design.is_some_and(|d| d.fresh) {
                true => Stage::Design,
                false => Stage::Analysis,
            }
        }
        s => s,
    }
}

/// The stage of `model` alone.
pub fn stage_of(model: &Project) -> Stage {
    let gaps = missing(model)
        .issues
        .iter()
        .any(|i| i.code == Code::BriefMissingBlocking);
    if gaps {
        return Stage::Input;
    }
    let confirmed = model.brief.confirmed.as_ref().map(|c| &c.summary_hash);
    if confirmed != Some(&summary_hash(model)) {
        return Stage::Summary;
    }
    if model.arch.spaces.is_empty() && model.arch.walls.is_empty() {
        return Stage::Plan;
    }
    let s = &model.structure;
    let frame = !(s.columns.is_empty()
        && s.beams.is_empty()
        && s.slabs.is_empty()
        && s.footings.is_empty()
        && s.piles.is_empty());
    if frame {
        Stage::Structure
    } else {
        Stage::Edit
    }
}

fn internal(e: impl std::fmt::Display) -> CallError {
    CallError::new(CallCode::Internal, &[("reason", e.to_string())])
}

/// The runs of `plan.generate` in `runs/` made for the brief and the plot as they stand,
/// the ones `plan.apply` takes (PR 3.18: a late wish the plan does not depend on leaves
/// them there): the run, its seed, its variants with their explanation and its sheet when
/// it has one (`sheet`, PR 3.12), oldest first by the journal line that made them
/// (`runs/<run>/made.json`, PR 3.11): the last one is the newest, whatever its name.
pub fn fresh_plan_runs(model: &Project, root: &Path) -> Result<Vec<Value>, CallError> {
    let dir = root.join("runs");
    let now = crate::plan::PlanMadeFrom::of(model)?;
    let names: Vec<String> = crate::runs::runs_in_order(root)?
        .into_iter()
        .filter(|n| n.starts_with("plan-"))
        .collect();
    let mut out = Vec::new();
    for name in names {
        let Ok(text) = fs::read_to_string(dir.join(&name).join("candidates.json")) else {
            continue;
        };
        let Ok(file) = serde_json::from_str::<Value>(&text) else {
            continue;
        };
        if !now.fits(&file) {
            continue;
        }
        let candidates: Vec<Value> = file["candidates"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|c| json!({"id": c["id"], "explain": c["explain"]}))
            .collect();
        let mut run = json!({"run": name, "seed": file["seed"], "candidates": candidates});
        // A plan from a sketch names its sketch instead of a seed.
        if let Some(sketch) = file["sketch"]["file"].as_str() {
            run["sketch"] = json!(sketch);
        }
        if dir.join(&name).join(crate::plan::SHEET_FILE).is_file() {
            run["sheet"] = json!(format!("runs/{name}/{}", crate::plan::SHEET_FILE));
        }
        out.push(run);
    }
    Ok(out)
}

/// `project.status`.
pub fn project_status(model: &Project, _: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    let rules = rules_of(model).map_err(|e| rules_error("project.status", model, e))?;
    let worked = Worked::of(ctx.root, model);
    let run = Suite::standard().run_with(Input::Model(model), rules, None, worked.beside());
    if let Some(t) = ctx.trace {
        t.checks("project.status", &run);
    }
    let issues = run.issues();
    let n = |s: Severity| issues.iter().filter(|i| i.severity == s).count();
    let mut stale: Vec<&str> = issues
        .iter()
        .map(|i| i.code.as_str())
        .filter(|c| c.starts_with("stale-"))
        .collect();
    stale.sort_unstable();
    stale.dedup();
    let m = missing(model);
    let blocking_fields: Vec<&str> = m.blocking.iter().map(|f| f.field.as_str()).collect();
    let closed: Vec<(&str, Vec<Issue>)> = GATES
        .iter()
        .map(|g| (g.op, blocking(g.op, &run)))
        .filter(|(_, found)| !found.is_empty())
        .collect();
    let open: Vec<&str> = Registry::standard()
        .ops()
        .iter()
        .filter(|o| o.agent && o.needs_project() && !matches!(o.kind, Kind::Delete))
        .map(|o| o.name)
        .filter(|name| !closed.iter().any(|(op, _)| op == name))
        .collect();
    let closed: Vec<Value> = closed
        .iter()
        .map(|(op, found)| {
            let mut codes: Vec<&str> = found.iter().map(|i| i.code.as_str()).collect();
            codes.dedup();
            json!({"op": op, "codes": codes})
        })
        .collect();
    let confirmed = model.brief.confirmed.as_ref().map(|c| &c.summary_hash);
    let now = summary_hash(model);
    let mut out = json!({
        "stage": worked.stage(model).as_str(),
        "brief": {
            // The language the project speaks (PR 3.17).
            "lang": crate::lang::of_project(model),
            "summary_hash": now.as_str(),
            "confirmed": confirmed == Some(&now),
            "blocking": blocking_fields,
            "questions": m.questions,
        },
        "issues": {"errors": n(Severity::Error), "warnings": n(Severity::Warning)},
        "stale": stale,
        "plan_runs": fresh_plan_runs(model, ctx.root)?,
        "analysis": worked.analysis.map(|a| json!({
            "run": a.run,
            "fresh": a.fresh,
            "second": a.second.as_ref().map(crate::second::word),
        })),
        "design": worked.design.map(|d| json!({"run": d.run, "fresh": d.fresh})),
        "roof": worked.roof.map(|f| json!({"run": f.run, "fresh": f.fresh})),
        // A draft of a report from geology.read waits for the answers of the user.
        "geology_draft": ctx.root.join(crate::inputs::DRAFT_FILE).is_file(),
        "gates": {"open": open, "closed": closed},
    });
    // How much cooling it needs, once somebody has asked (PR 8.4).
    if let Some(c) = &worked.cooling {
        out["cooling"] = json!({"run": c.run, "mode": c.loads.mode, "fresh": c.fresh()});
    }
    // The air conditioners there are to choose from for the house as it stands (PR 8.5).
    if let Some(c) = crate::vrf::choice_of(ctx.root, model) {
        let ids: Vec<&String> = c.choice.candidates.iter().map(|c| &c.id).collect();
        out["vrf"] = json!({"run": c.run, "candidates": ids});
    }
    // The sizes and the concrete of the frame a person has fixed (PR 5.3).
    let set = &model.design_settings;
    if !set.sizes.is_empty() || set.concrete.is_some() {
        out["fixed"] = crate::sizes::fixed_list(model);
    }
    Ok(out)
}

// ---------------------------------------------------------------- project.list

/// `project.list {dir?}`.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListArgs {
    /// The directory whose projects are listed (CLI only; by default the current one).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dir: Option<String>,
}

impl Args for ListArgs {}

/// The projects of `dir`: every directory in it with a `project.json`, by name.
pub fn list_projects(dir: &Path) -> Result<Value, CallError> {
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return Err(op_failed(
                "project.list",
                "list-dir-missing",
                &[("dir", dir.display().to_string())],
            ))
        }
        Err(e) => return Err(internal(e)),
    };
    let mut names: Vec<String> = entries
        .filter_map(Result::ok)
        .filter(|e| e.path().join("project.json").is_file())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    names.sort();
    let mut projects = Vec::new();
    for name in names {
        let root = dir.join(&name);
        let text = fs::read_to_string(root.join("project.json")).unwrap_or_default();
        projects.push(match from_json_str(&text) {
            Ok(p) => json!({
                "name": name,
                "title": p.meta.title,
                "updated_at": p.meta.updated_at,
                "stage": stage_in(
                    &p,
                    analysis_of(&root, &p).as_ref(),
                    design_of(&root, &p).as_ref(),
                )
                .as_str(),
            }),
            Err(_) => json!({"name": name, "error": "project-json-invalid"}),
        });
    }
    Ok(json!({"dir": dir.display().to_string(), "projects": projects}))
}

/// The directory `project.list` reads: the directory of projects of a server, else the
/// `dir` of the call, else the current one.
pub fn list_dir(
    args: &Value,
    projects_dir: Option<&Path>,
) -> Result<std::path::PathBuf, CallError> {
    let a: ListArgs = typed(args)?;
    match (projects_dir, a.dir) {
        (Some(_), Some(_)) => Err(CallError::with_reason(
            CallCode::BadArgs,
            "list-dir-fixed",
            &[
                ("op", "project.list".to_string()),
                ("path", "/dir".to_string()),
            ],
        )
        .data("path", Value::from("/dir"))),
        (Some(d), None) => Ok(d.to_path_buf()),
        (None, Some(d)) => Ok(std::path::PathBuf::from(d)),
        (None, None) => Ok(std::path::PathBuf::from(".")),
    }
}
