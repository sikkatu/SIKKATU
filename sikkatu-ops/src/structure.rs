// SPDX-License-Identifier: AGPL-3.0-or-later
//! `struct.derive {foundation?, country?, walls?}` (PR 4.2): the frame of the plan with
//! its foundation (`sikkatu-struct`), written into `struct` and `lib` in one change.
//!
//! `foundation` is what the user asked for, `raft` or `pile_caps`; `auto` gives the
//! choice back to the program. `country` is where the house stands, two letters, when the
//! user has said it. `walls` is what they are built of (PR 4.3): the weight of the walls
//! loads the foundation. All stay in `design_settings`, so the next call keeps them. Where
//! the program can only guess the country by the language, or knows no piles of it, the
//! answer says so (`country.note`); so it does where nobody has said what the walls are
//! built of, how much snow falls or whether anything heavy stands in the house
//! (`walls.note`, `snow.note`, `things.note`). A heavy thing that finds no place in the plan
//! stops the call (PR 4.8).
//!
//! The materials and the piles come from `data/countries/` or, before them, from
//! `inputs/local/<country>-materials.json` and `-piles.json` of the project. Those files
//! become blobs before the line is journaled, so the line repeats the same frame.
//!
//! The sizes and the concrete a person has fixed (`design.set`, PR 5.3) are taken as they are
//! ([`crate::sizes`]): `fixed` says what each of them came to and what the program would have
//! taken, `released` names those whose part the plan has no longer.
//!
//! An element of the same kind at the same place keeps its id. Loads built on the frame
//! before go: they name its elements. So does an opening for pipes whose slab or cap is there no
//! longer (PR 8.2, `openings_removed`). Additive on a project without a frame, destructive
//! otherwise. Without boreholes the frame comes without a foundation, and the answer says
//! `geology_missing`. No pile that holds is `op-failed` with `pile-no-capacity`, a column
//! that needs more than four with `pile-cap-too-big`.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sikkatu_model::{
    landing, Code, FootingKind, FoundationKind, Issue, Masonry, Node, Project, Sha256Hex,
};
use sikkatu_norms::country::Country;
use sikkatu_struct::{
    build_walls, derive, masonry_of, place_of, snow_of, walls_unsaid, FoundBy, Place, Refused,
    SnowHere,
};

use crate::call::{reason_text, CallCode, CallError};
use crate::inputs::{get_blob, put_blob};
use crate::journal::Effect;
use crate::ops::op_failed;
use crate::registry::{
    parse_args, schema_of, typed, Args, ArgsError, EffectRule, Kind, LlmUse, OpCtx, OpDef,
};

const OP: &str = "struct.derive";

/// The foundation the user asked for; `auto`: the program chooses again.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FoundationWish {
    Raft,
    PileCaps,
    Auto,
}

/// `struct.derive {foundation?, country?, walls?}`.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StructDeriveArgs {
    /// The foundation the user asked for: `raft` or `pile_caps`; `auto` lets the program
    /// choose again. Left out, what was asked before stays.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub foundation: Option<FoundationWish>,
    /// Where the house stands, two lower case letters of ISO 3166 (`th`, `ru`), when the
    /// user has said it: its materials and piles are used.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub country: Option<String>,
    /// What the walls are built of, when the user has said it in one word: `aac` is blocks of
    /// aerated concrete, the lightest; `hollow_block` hollow blocks; `brick` solid brick;
    /// `rc_panel` precast panels of reinforced concrete. Left out, what was said before stays.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub walls: Option<Masonry>,
    /// The files of the project with local materials and piles, kept as blobs before the
    /// line is journaled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local: Option<BTreeMap<String, Sha256Hex>>,
}

pub(crate) fn is_country(c: &str) -> bool {
    c.len() == 2 && c.bytes().all(|b| b.is_ascii_lowercase())
}

/// The local files a frame is derived with.
const LOCAL: [&str; 2] = ["materials", "piles"];

/// `th-piles`, `th-materials`: the name of a local file without its ending, one of `kinds`.
pub(crate) fn is_local(name: &str, kinds: &[&str]) -> bool {
    name.split_once('-')
        .is_some_and(|(c, what)| is_country(c) && kinds.contains(&what))
}

impl Args for StructDeriveArgs {
    fn check(&self) -> Result<(), ArgsError> {
        if self.country.as_deref().is_some_and(|c| !is_country(c)) {
            return Err(ArgsError::new("/country", "arg-invalid"));
        }
        let names = self.local.iter().flatten().map(|(n, _)| n);
        if names.into_iter().any(|n| !is_local(n, &LOCAL)) {
            return Err(ArgsError::new("/local", "arg-invalid"));
        }
        Ok(())
    }
}

/// The local files of the project of these kinds, by their names.
pub(crate) fn local_files(root: &Path, kinds: &[&str]) -> Vec<(String, Vec<u8>)> {
    let mut found: Vec<(String, Vec<u8>)> = fs::read_dir(root.join("inputs/local"))
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            let stem = name.strip_suffix(".json").filter(|s| is_local(s, kinds))?;
            Some((stem.to_string(), fs::read(e.path()).ok()?))
        })
        .collect();
    found.sort();
    found
}

/// Keeps the local files of these kinds as blobs, for the line of the journal to name; nothing
/// when there are none.
pub(crate) fn keep_local(
    root: &Path,
    kinds: &[&str],
) -> Result<Option<BTreeMap<String, Sha256Hex>>, CallError> {
    let mut blobs = BTreeMap::new();
    for (name, bytes) in local_files(root, kinds) {
        blobs.insert(name, put_blob(root, &bytes)?);
    }
    Ok(Some(blobs).filter(|b| !b.is_empty()))
}

/// The local files of a call: those its line names, or on a dry run, which keeps no blob, the
/// files themselves.
pub(crate) fn local_bytes(
    op: &str,
    ctx: &OpCtx,
    named: Option<&BTreeMap<String, Sha256Hex>>,
    kinds: &[&str],
) -> Result<BTreeMap<String, Vec<u8>>, CallError> {
    match named {
        Some(names) => names
            .iter()
            .map(|(n, sha)| Ok((n.clone(), get_blob(op, ctx.root, sha)?)))
            .collect(),
        None if ctx.dry_run => Ok(local_files(ctx.root, kinds).into_iter().collect()),
        None => Ok(BTreeMap::new()),
    }
}

/// The country of a place with what the local files of the project say of its materials and its
/// piles, and whether they name piles.
pub(crate) fn with_local(
    op: &str,
    place: &Place,
    files: &BTreeMap<String, Vec<u8>>,
) -> Result<(Country, bool), CallError> {
    let text = |what: &str| -> Option<(String, String)> {
        let name = format!("{}-{what}", place.code.as_ref()?);
        let bytes = files.get(&name)?;
        Some((name, String::from_utf8_lossy(bytes).to_string()))
    };
    let (materials, piles) = (text("materials"), text("piles"));
    let own = |t: &Option<(String, String)>| t.as_ref().map(|t| t.1.clone());
    let country = place
        .country
        .with_local(own(&materials).as_deref(), own(&piles).as_deref())
        .map_err(|e| {
            let files: Vec<String> = [&materials, &piles]
                .into_iter()
                .flatten()
                .map(|t| format!("inputs/local/{}.json", t.0))
                .collect();
            let file = files.join(sikkatu_model::lang::list_sep());
            op_failed(op, "struct-local-file", &[("file", file)]).data("detail", json!(e))
        })?;
    Ok((country, piles.is_some()))
}

fn prepare(args: &Value, root: &Path) -> Result<Value, CallError> {
    let mut a: StructDeriveArgs = typed(args)?;
    if a.local.is_none() {
        a.local = keep_local(root, &LOCAL)?;
    }
    serde_json::to_value(a).map_err(internal)
}

fn internal(e: impl std::fmt::Display) -> CallError {
    CallError::new(CallCode::Internal, &[("reason", e.to_string())])
}

/// There is a frame already: deriving replaces it.
fn has_frame(model: &Project, _: &Value) -> bool {
    let s = &model.structure;
    !(s.columns.is_empty()
        && s.beams.is_empty()
        && s.slabs.is_empty()
        && s.footings.is_empty()
        && s.piles.is_empty())
}

/// The columns at `nodes` as the user finds them: by their id when there is one, else by
/// the labels of their axes.
fn columns_at(model: &Project, nodes: &[Node]) -> Vec<String> {
    let columns = &model.structure.columns;
    nodes
        .iter()
        .map(|n| match columns.iter().find(|c| &c.node == n) {
            Some(c) => c.id.to_string(),
            None => model.axes_at(n),
        })
        .collect()
}

/// A refusal of the frame as the answer of the operation `op`.
pub(crate) fn refused(op: &str, model: &Project, e: Refused) -> CallError {
    let ids = |nodes: &[Node]| {
        let at = columns_at(model, nodes).join(sikkatu_model::lang::list_sep());
        [("ids", at)]
    };
    match e {
        Refused::NoPlan => op_failed(op, "struct-no-plan", &[]),
        Refused::OffGrid { x_mm, y_mm } => op_failed(
            op,
            "struct-off-grid",
            &[("x", x_mm.to_string()), ("y", y_mm.to_string())],
        ),
        Refused::NoClass(class) => op_failed(op, "struct-no-class", &[]).issues(vec![Issue::new(
            Code::NormDataMissing,
            Vec::new(),
            &[("detail", class)],
        )]),
        Refused::NoCapacity => {
            let detail = reason_text("struct-no-depth");
            op_failed(op, "struct-no-pile", &[]).issues(vec![Issue::new(
                Code::PileNoCapacity,
                Vec::new(),
                &[("detail", detail)],
            )])
        }
        Refused::TooManyPiles(nodes) => {
            op_failed(op, "struct-no-pile", &[]).issues(vec![Issue::new(
                Code::PileCapTooBig,
                columns_at(model, &nodes),
                &[],
            )])
        }
        Refused::CapsMeet(nodes) => op_failed(op, "struct-caps-meet", &ids(&nodes)),
        Refused::PilesMeet(nodes) => op_failed(op, "struct-piles-meet", &ids(&nodes)),
        Refused::NoPlace(lost) => crate::things::no_place(op, model, &lost),
        Refused::Size(e) => crate::sizes::no_room(op, e),
        Refused::NoGrade(said, have) => crate::sizes::no_grade(op, &said, &have),
    }
}

/// What the walls are built of, for an answer: their masonry with its density, and a note
/// where nobody has said it.
pub(crate) fn walls_answer(model: &Project) -> Value {
    let of: Vec<Value> = masonry_of(model)
        .into_iter()
        .map(|m| json!({"material": m.grade, "density_kg_m3": m.density_kg_m3}))
        .collect();
    let mut out = json!({ "of": of });
    if walls_unsaid(model) {
        out["note"] = json!(reason_text("struct-walls-unsaid"));
    }
    out
}

/// The snow the house is reckoned with, for an answer: a note where nobody has said how
/// much falls.
pub(crate) fn snow_answer(model: &Project) -> Value {
    match snow_of(model) {
        SnowHere::Said(s) => json!({"ground_kpa": s.ground_kpa, "region": s.region}),
        SnowHere::None => json!({"ground_kpa": 0.0}),
        SnowHere::Unknown => json!({"note": reason_text("struct-snow-unsaid")}),
    }
}

/// The stairs whose landings stand on posts where no wall holds them (PR 5.4): how many of them
/// there are under each, and their side.
fn landings_answer(p: &Project) -> Option<Value> {
    let of = |s: &sikkatu_model::Stair| {
        let posts = landing::posts(p, s)?;
        Some(json!({"id": s.id, "posts": posts.len(), "side_mm": landing::POST_MM}))
    };
    let all: Vec<Value> = p.arch.stairs.iter().filter_map(of).collect();
    (!all.is_empty()).then(|| json!(all))
}

/// `struct.derive`.
fn struct_derive(model: &mut Project, args: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    let a: StructDeriveArgs = typed(args)?;
    match a.foundation {
        Some(FoundationWish::Raft) => {
            model.design_settings.foundation = Some(FoundationKind::Raft);
        }
        Some(FoundationWish::PileCaps) => {
            model.design_settings.foundation = Some(FoundationKind::PileCaps);
        }
        Some(FoundationWish::Auto) => model.design_settings.foundation = None,
        None => {}
    }
    if a.country.is_some() {
        model.design_settings.country = a.country.clone();
    }
    let mut rewalled = None;
    if let Some(kind) = a.walls {
        let before = model.clone();
        build_walls(model, kind, ctx.seq);
        let origin = sikkatu_model::Origin::new(ctx.seq, OP);
        rewalled = Some(crate::walls::rebuild(model, &before, &origin));
    }
    let place = place_of(model);
    // The files of the project before the catalogue of the program.
    let files = local_bytes(OP, ctx, a.local.as_ref(), &LOCAL)?;
    let (country, own_piles) = with_local(OP, &place, &files)?;
    let had_loads = !model.loads.cases.is_empty();
    let (mut next, report) = derive(model, &country, ctx.seq).map_err(|e| refused(OP, model, e))?;
    // Loads name the elements of the frame they were built on.
    next.loads = Default::default();
    let count = |k: FootingKind| {
        next.structure
            .footings
            .iter()
            .filter(|f| f.kind == k)
            .count()
    };
    let heaviest = report
        .under
        .iter()
        .max_by(|a, b| a.load_kn.total_cmp(&b.load_kn));
    let choice = next.structure.foundation_choice.as_ref();
    let mut answer = json!({
        "columns": next.structure.columns.len(),
        "beams": next.structure.beams.len(),
        "slabs": next.structure.slabs.len(),
        "kept": report.kept,
        "made": report.made,
        "gone": report.gone,
        "country": {"code": place.code, "by": place.by},
        "walls": walls_answer(&next),
        "belts": crate::walls::belts_answer(&next),
        "snow": snow_answer(&next),
        "things": crate::things::things_answer(&next),
    });
    if !place.known && !own_piles {
        // Nobody knows what is sold there: the sizes are common ones.
        answer["country"]["note"] = json!(reason_text("struct-common-piles"));
    } else if place.by == FoundBy::Language {
        let code = place.code.clone().unwrap_or_default().to_uppercase();
        let note = reason_text("struct-country-language").replace("{code}", &code);
        answer["country"]["note"] = json!(note);
    }
    if let Some(done) = &rewalled {
        crate::walls::tell(&mut answer["walls"], &next, done);
    }
    if let Some(panels) = crate::walls::panels_answer(&next) {
        answer["panels"] = panels;
    }
    if let Some(facing) = crate::walls::facing_answer(&next) {
        answer["facing"] = facing;
    }
    if let Some(landings) = landings_answer(&next) {
        answer["landings"] = landings;
    }
    if had_loads {
        answer["loads_removed"] = json!(true);
    }
    if !report.openings.is_empty() {
        answer["openings_removed"] = json!(report.openings);
    }
    crate::sizes::fixed_answer(&mut answer, model, &country, (&next, &report), ctx.seq);
    match choice {
        Some(c) => {
            answer["foundation"] = json!({
                "kind": c.kind,
                "rule": c.rule,
                "reason": c.reason,
                "caps": count(FootingKind::PileCap),
                "grade_beams": count(FootingKind::GradeBeam),
                "piles": next.structure.piles.len(),
                "pile": report.pile,
                "zones": report.zones,
                "heaviest": heaviest,
            });
        }
        None => answer["geology_missing"] = json!(true),
    }
    if let Some(page) = report.shallow_page {
        // The program knows only piles: the user hears what the report says.
        let note = reason_text("struct-shallow-advised");
        answer["foundation"]["note"] = json!(note.replace("{page}", &page.to_string()));
    }
    if !report.far.is_empty() {
        answer["borehole_far"] = json!(report.far);
    }
    *model = next;
    Ok(answer)
}

/// The operations of the structure.
pub fn ops() -> Vec<OpDef> {
    vec![OpDef {
        name: OP,
        effect: EffectRule::ByState {
            low: Effect::Additive,
            high: Effect::Destructive,
            raised: has_frame,
        },
        llm: LlmUse::None,
        agent: true,
        phase: 4,
        kind: Kind::Write(struct_derive),
        args: parse_args::<StructDeriveArgs>,
        schema: schema_of::<StructDeriveArgs>,
        prepare: Some(prepare),
    }]
}
