// SPDX-License-Identifier: AGPL-3.0-or-later
//! What a house is made of and how much of it there is (PR 5.5): `quantities.get` for a question
//! in the conversation, and the schedules of a release (`sikkatu_docs::quantities`).
//!
//! The model gives the concrete, the shuttering, walls, openings, areas and roofs. The bars are
//! those of the newest design, while it is of the house as it stands; without one there is
//! everything but them, and it is said. What follows from the rest by numbers only the owner knows
//! (`more`) is reckoned by his file `inputs/local/<country>-quantities.json`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sikkatu_docs::quantities::more::{asked, Own, Said};
use sikkatu_docs::quantities::steel::Bars;
use sikkatu_docs::quantities::words::words;
use sikkatu_docs::quantities::{bvbs, xlsx, Bill, OF_BARS, OF_CONCRETE};
use sikkatu_ifc::{IfcOptions, Quantity, QuantityOf};
use sikkatu_model::brought::Brought;
use sikkatu_model::design::Design;
use sikkatu_model::rebar::Rebar;
use sikkatu_model::results::Forces;
use sikkatu_model::results_file::ResultsFile;
use sikkatu_model::{Code, Issue, Project, Severity};
use sikkatu_struct::place_of;
use sikkatu_verify::{verify_in, Beside, Scope, NO_DESIGN};

use crate::call::{reason_text, CallError};
use crate::design::{brought_of, design_of, forces_of, rebar_of, Designed};
use crate::journal::Effect;
use crate::ops::{op_failed, rules_error};
use crate::rafters::{roof_of, Framed};
use crate::registry::{parse_args, schema_of, typed, Args, EffectRule, Kind, LlmUse, OpCtx, OpDef};
use crate::release::ReleaseFile;
use crate::runs::{analysis_of, internal};
use crate::structure::local_files;

const OP: &str = "quantities.get";
/// The local file with the numbers of the owner, `th-quantities`.
const LOCAL: &str = "quantities";
/// The directory of the schedules in a release.
pub(crate) const SCHEDULES: &str = "schedules";
/// The workbook with all of them, and the file for the machines that bend bars.
pub(crate) const WORKBOOK: &str = "quantities.xlsx";
pub(crate) const BENDING: &str = "rebar.abs";

/// What `quantities.get` gives.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum QuantityPart {
    /// What to buy, and the pours one after another.
    #[default]
    Summary,
    Concrete,
    Pours,
    Formwork,
    Order,
    Rebar,
    RebarPours,
    RebarSteel,
    RebarShapes,
    Cutlist,
    Piles,
    Walls,
    Openings,
    Roof,
    Terraces,
    Areas,
    Rooms,
    More,
}

impl QuantityPart {
    /// The schedule it is.
    fn key(self) -> &'static str {
        match self {
            QuantityPart::Summary => "buy",
            QuantityPart::Concrete => "concrete",
            QuantityPart::Pours => "pours",
            QuantityPart::Formwork => "formwork",
            QuantityPart::Order => "order",
            QuantityPart::Rebar => "rebar",
            QuantityPart::RebarPours => "rebar_pours",
            QuantityPart::RebarSteel => "rebar_steel",
            QuantityPart::RebarShapes => "rebar_shapes",
            QuantityPart::Cutlist => "cutlist",
            QuantityPart::Piles => "piles",
            QuantityPart::Walls => "walls",
            QuantityPart::Openings => "openings",
            QuantityPart::Roof => "roof",
            QuantityPart::Terraces => "terraces",
            QuantityPart::Areas => "areas",
            QuantityPart::Rooms => "rooms",
            QuantityPart::More => "more",
        }
    }
}

/// `quantities.get {part?}`.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct QuantitiesArgs {
    #[serde(default)]
    pub part: QuantityPart,
}

impl Args for QuantitiesArgs {}

/// The bars of a design with what they are judged by.
pub(crate) struct Barred {
    designed: Designed,
    rebar: Rebar,
    forces: Option<Forces>,
    brought: Option<Brought>,
}

/// What a bill is made of besides the model.
pub(crate) struct Counted {
    /// The run of the design of the house as it stands.
    pub run: Option<String>,
    /// Its bars; none that a separate check finds too weak or laid wrong: nobody is to buy these.
    pub bars: Option<Barred>,
    /// What it finds.
    wrong: Option<Issue>,
    /// The refusal, where a bar is longer than those the shops have.
    long: Option<CallError>,
    said: BTreeMap<String, Said>,
}

impl Counted {
    /// What there is of the project `root` for a call of `op`; `roof` is the frame of its roof as
    /// it stands.
    pub(crate) fn of(
        op: &str,
        root: &Path,
        model: &Project,
        roof: Option<&Framed>,
    ) -> Result<Counted, CallError> {
        let mut out = Counted {
            run: None,
            bars: None,
            wrong: None,
            long: None,
            said: said(op, root, model)?,
        };
        let design = design_of(root, model).filter(|d| d.fresh);
        let Some((rebar, designed)) = design.and_then(|d| Some((rebar_of(root, &d.run)?, d)))
        else {
            return Ok(out);
        };
        out.run = Some(designed.run.clone());
        out.long = whole(op, &rebar).err();
        let bars = Barred {
            forces: analysis_of(root, model).and_then(|a| forces_of(root, &a)),
            brought: brought_of(root, &designed.run, &designed.design),
            designed,
            rebar,
        };
        let found = verify_in(model, Some(Scope::Design), bars.beside(roof));
        let found = found.map_err(|e| rules_error(op, model, e))?.issues;
        out.wrong = found.into_iter().find(|i| i.severity == Severity::Error);
        out.bars = out.wrong.is_none().then_some(bars);
        Ok(out)
    }

    pub(crate) fn bill<'a>(&'a self, model: &'a Project) -> Bill<'a> {
        let bars = self.bars.as_ref().map(|b| Bars {
            design: &b.designed.design,
            rebar: &b.rebar,
        });
        Bill::new(model, bars, self.said.clone())
    }

    /// The bars as the model of the building has them.
    fn drawn(&self, model: &Project) -> Option<sikkatu_ifc::Bars> {
        let own = self.bars.as_ref()?;
        let steel = &own.designed.design.steel;
        let bars = Bars {
            design: &own.designed.design,
            rebar: &own.rebar,
        };
        let schedule = bvbs::schedule(&own.rebar);
        let records = bvbs::file(&bars, model.meta.title.as_str(), &schedule);
        Some(sikkatu_ifc::Bars {
            list: own.rebar.clone(),
            steel: [
                [steel.grade.clone(), steel.class.clone()],
                [steel.ties.grade.clone(), steel.ties.class.clone()],
            ],
            records: records.lines().map(str::to_string).collect(),
        })
    }

    /// Tells in the file of results what the bars do for the house, where they are good.
    pub(crate) fn told(
        &self,
        file: &mut ResultsFile,
        marks: &BTreeMap<String, String>,
        guid: &dyn Fn(&str) -> String,
    ) {
        if let Some((own, run)) = self.bars.as_ref().zip(self.run.as_ref()) {
            let stock: BTreeSet<i64> = own.rebar.cuts.iter().map(|c| c.stock_mm).collect();
            let of = (own.rebar.summary.kg, stock.into_iter().collect());
            sikkatu_struct::designed(file, (&own.designed.design, run), of, marks, guid);
        }
    }

    /// The bars the model of the building has not though it was asked for them, for `left_out`.
    pub(crate) fn no_bars(&self, rebar: sikkatu_ifc::Rebar) -> Option<Value> {
        let asked = rebar != sikkatu_ifc::Rebar::None && self.bars.is_none();
        let code = self.wrong.as_ref().map_or(NO_DESIGN, |i| i.code.as_str());
        asked.then(|| {
            json!({
                "path": sikkatu_verify::export::MODEL_IFC,
                "part": "rebar",
                "code": code,
                "message": self.without(),
            })
        })
    }

    /// Why there are no schedules of the bars.
    fn without(&self) -> String {
        match &self.wrong {
            Some(i) => reason_text("schedules-bars-wrong").replace("{detail}", &i.message),
            None => reason_text("schedules-no-bars").to_string(),
        }
    }

    /// The schedules a release has not without the bars or without a foundation, for its
    /// `left_out`.
    pub(crate) fn left_out(&self, bill: &Bill) -> Vec<Value> {
        let one = |name: String, code: &str, message: String| {
            json!({
                "path": format!("{SCHEDULES}/{name}"),
                "code": code,
                "message": message,
            })
        };
        let mut out = Vec::new();
        if bill.no_foundation() {
            let code = Code::GeologyMissing.as_str();
            let of = OF_CONCRETE.iter().filter(|k| bill.table(k).is_some());
            let of = of.map(|k| format!("{k}.csv"));
            let why = || reason_text("schedules-no-foundation").to_string();
            out.extend(of.map(|name| one(name, code, why())));
        }
        if self.bars.is_none() {
            let code = self.wrong.as_ref().map_or(NO_DESIGN, |i| i.code.as_str());
            let of = OF_BARS.iter().map(|k| format!("{k}.csv"));
            let of = of.chain([BENDING.to_string()]);
            out.extend(of.map(|name| one(name, code, self.without())));
        }
        out
    }

    /// The first thing the answer about `part` lacks: the frame, its foundation or the bars.
    fn lacks(&self, part: QuantityPart, bill: &Bill) -> Option<String> {
        use QuantityPart::*;
        let of_all = matches!(part, Summary | Pours | More);
        if of_all || matches!(part, Concrete | Formwork | Piles) {
            if !bill.cast.bodies.iter().any(|b| b.sort.poured()) {
                return Some(reason_text("loads-no-frame").to_string());
            }
            if bill.no_foundation() {
                return Some(reason_text("schedules-no-foundation").to_string());
            }
        }
        (of_all && self.bars.is_none()).then(|| self.without())
    }
}

impl Barred {
    pub(crate) fn rebar(&self) -> &Rebar {
        &self.rebar
    }

    pub(crate) fn design(&self) -> &Design {
        &self.designed.design
    }

    /// For the checks, with the frame of the roof as it stands.
    pub(crate) fn beside<'a>(&'a self, roof: Option<&'a Framed>) -> Beside<'a> {
        Beside {
            design: Some(&self.designed.design),
            design_rules: self.designed.rules.as_ref(),
            roof_now: self.designed.roof.as_ref(),
            rebar: Some(&self.rebar),
            forces: self.forces.as_ref(),
            brought: self.brought.as_ref(),
            rafters: roof.map(|f| &f.frame),
            rafters_rules: roof.and_then(|f| f.rules.as_ref()),
            ..Beside::default()
        }
    }
}

/// Every bar can be cut of what the shops have: a cutting list with a bar longer than that would
/// be of no use to anybody.
fn whole(op: &str, r: &Rebar) -> Result<(), CallError> {
    for p in &r.positions {
        let own = r
            .cuts
            .iter()
            .filter(|c| (c.ties, c.d_mm) == (p.ties, p.d_mm));
        let most = own.map(|c| c.stock_mm).max().unwrap_or(0);
        if p.length_mm > most {
            let long = [
                ("pos", p.pos.to_string()),
                ("length", p.length_mm.to_string()),
                ("stock", most.to_string()),
            ];
            return Err(op_failed(op, "bar-over-stock", &long).data("pos", json!(p.pos)));
        }
    }
    Ok(())
}

/// The name of the local file with the numbers of the owner: by the country of the project, and
/// where nobody knows that by the letters that stand for none.
fn own_file(model: &Project) -> String {
    let code = place_of(model).code;
    format!("{}-{LOCAL}", code.as_deref().unwrap_or("xx"))
}

/// The numbers of the owner for the country of the project, each with where it is from.
fn said(op: &str, root: &Path, model: &Project) -> Result<BTreeMap<String, Said>, CallError> {
    let name = own_file(model);
    let mut files = local_files(root, &[LOCAL]).into_iter();
    let Some((_, bytes)) = files.find(|(n, _)| n == &name) else {
        return Ok(BTreeMap::new());
    };
    let own: Result<Own, _> = serde_json::from_slice(&bytes);
    let file = format!("inputs/local/{name}.json");
    let bad = |e: String| {
        let file = [("file", file.clone())];
        op_failed(op, "struct-local-file", &file).data("detail", json!(e))
    };
    let own = own.map_err(|e| bad(e.to_string()))?;
    let names = asked();
    for (name, s) in &own.values {
        if !names.contains(name) {
            let all: Vec<&str> = names.iter().map(String::as_str).collect();
            return Err(bad(format!("{name}: not one of {}", all.join(", "))));
        }
        if !s.v.is_finite() || s.v < 0.0 || s.source.trim().is_empty() {
            return Err(bad(format!("{name}: a number from zero up, and a source")));
        }
    }
    Ok(own.values)
}

/// `quantities.get`.
fn quantities_get(model: &Project, args: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    let a: QuantitiesArgs = typed(args)?;
    let roof = roof_of(ctx.root, model).filter(|f| f.fresh);
    let counted = Counted::of(OP, ctx.root, model, roof.as_ref())?;
    let bill = counted.bill(model);
    let key = a.part.key();
    if let Some(e) = &counted.long {
        return Err(e.clone());
    }
    let none = bill.bars.is_none();
    if none && OF_BARS.contains(&key) {
        return Err(match &counted.wrong {
            Some(i) => {
                let detail = [("detail", i.message.clone())];
                op_failed(OP, "schedules-bars-wrong", &detail).issues(vec![i.clone()])
            }
            None => op_failed(OP, "schedules-no-bars", &[]),
        });
    }
    let rows = |key: &str| bill.table(key).map_or(json!([]), |t| t.json());
    let mut out = json!({"design": counted.run.as_ref().filter(|_| !none)});
    match a.part {
        QuantityPart::Summary => {
            let all = bill.summary();
            for k in ["concrete_m3", "formwork_m2", "steel_kg"] {
                if !all[k].is_null() {
                    out[k] = all[k].clone();
                }
            }
            out["buy"] = rows(key);
            out["pours"] = rows("pours");
        }
        QuantityPart::Pours => {
            out["pours"] = rows(key);
            // What to tie before each of them: the numbers of positions and how many.
            let before = bill.before().into_iter().enumerate();
            let some = before.filter(|(_, bars)| !bars.is_empty());
            let tie: BTreeMap<String, _> = some.map(|(i, b)| ((i + 1).to_string(), b)).collect();
            if !tie.is_empty() {
                out["tie"] = json!(tie);
            }
        }
        QuantityPart::More => {
            out["more"] = rows(key);
            open(model, &bill, &mut out);
        }
        _ => out[key] = rows(key),
    }
    if let Some(lacks) = counted.lacks(a.part, &bill) {
        out["note"] = json!(lacks);
    }
    Ok(out)
}

/// The numbers only the owner knows that are missing, each once with what it is and what it is
/// for, and the file for them.
fn open(model: &Project, bill: &Bill, out: &mut Value) {
    let mut asks: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for d in bill.derived() {
        for name in d.value.err().into_iter().flatten() {
            asks.entry(name)
                .or_default()
                .push(words().word("steps", &d.name));
        }
    }
    let own = asked();
    asks.retain(|name, _| own.contains(name));
    if asks.is_empty() {
        return;
    }
    let ask = |(name, for_): (&String, &Vec<String>)| json!({"name": name, "what": words().word("asks", name), "for": for_});
    out["open"] = asks.iter().map(ask).collect();
    let empty = |name: &String| (name.clone(), json!({"v": 0, "source": ""}));
    let values: Map<String, Value> = asks.keys().map(empty).collect();
    out["file"] = json!({
        "path": format!("inputs/local/{}.json", own_file(model)),
        "is": {"values": values},
    });
}

/// The files of the schedules of a release: each of them, the workbook with all, and the file for
/// machines.
pub(crate) fn files(
    model: &Project,
    counted: &Counted,
    bill: &Bill,
) -> Result<Vec<ReleaseFile>, CallError> {
    if let Some(e) = &counted.long {
        return Err(e.clone());
    }
    let of = |name: String, bytes: Vec<u8>| ReleaseFile {
        path: format!("{SCHEDULES}/{name}"),
        phase: 5,
        bytes,
    };
    let tables = bill.tables();
    if tables.is_empty() {
        return Ok(Vec::new());
    }
    let mut out: Vec<ReleaseFile> = tables
        .iter()
        .map(|t| of(format!("{}.csv", t.key), t.csv().into_bytes()))
        .collect();
    let book = xlsx::workbook(&tables).map_err(internal)?;
    out.push(of(WORKBOOK.to_string(), book));
    if let Some(bars) = bill.bars {
        let schedule = bvbs::schedule(bars.rebar);
        let text = bvbs::file(&bars, model.meta.title.as_str(), &schedule);
        out.push(of(BENDING.to_string(), text.into_bytes()));
    }
    Ok(out)
}

/// What the model of the building has besides the house (PR 5.6): its bars, where they are good, or
/// as many of them as `rebar` says; the marks and the quantities of its elements; the floor on the
/// ground; and the frame of the roof as it stands.
pub(crate) fn dressed(
    model: &Project,
    (counted, bill): (&Counted, &Bill),
    roof: Option<&Framed>,
    rebar: sikkatu_ifc::Rebar,
) -> IfcOptions {
    let mut marks = bill.marks();
    marks.extend(sikkatu_docs::arch::opening_marks(model));
    IfcOptions {
        rebar,
        rafters: roof.map(|f| f.frame.clone()),
        quantities: measures(bill),
        bars: counted.drawn(model),
        marks,
        ground_mm: bill.ground_mm(),
    }
}

/// The quantities of every element for the model of the building.
fn measures(bill: &Bill) -> BTreeMap<String, Vec<Quantity>> {
    use sikkatu_docs::quantities::table::Unit;
    let one = |m: &sikkatu_docs::quantities::Measure| Quantity {
        name: m.name,
        value: m.value,
        of: match m.unit {
            Unit::M3 => QuantityOf::Volume,
            Unit::M2 => QuantityOf::Area,
            _ => QuantityOf::Length,
        },
    };
    let all = bill.measures().into_iter();
    all.map(|(id, m)| (id, m.iter().map(one).collect()))
        .collect()
}

/// The operation that says what a house is made of.
pub fn ops() -> Vec<OpDef> {
    vec![OpDef {
        name: OP,
        effect: EffectRule::Fixed(Effect::Read),
        llm: LlmUse::None,
        agent: true,
        phase: 5,
        kind: Kind::Read(quantities_get),
        args: parse_args::<QuantitiesArgs>,
        schema: schema_of::<QuantitiesArgs>,
        prepare: None,
    }]
}
