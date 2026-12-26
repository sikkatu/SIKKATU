// SPDX-License-Identifier: AGPL-3.0-or-later
//! The building services (PR 8.2): what they are designed by, and what an element of them is.
//!
//! `mep.set` writes down what the user says of them: how cool the rooms are to be and which of
//! them are cooled, how hot the water is, where the water comes and with what pressure, where
//! the sewer goes, where the machines stand, what stands in a bathroom. Every value keeps the
//! words it was said in. A number beyond what is possible is refused, since it is a slip or
//! another unit; one that is only unusual is taken, and the answer says so. A room has to be
//! one of the house. What was designed by other inputs goes stale (`stale-mep`).
//!
//! `mep.explain` tells in words what a device, a run, a fitting, an appliance, an opening or a
//! net is: where it is, how large, what it is joined to and what has made it.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sikkatu_brief::site::QUOTE_MAX;
use sikkatu_mep::explain::explain;
use sikkatu_mep::inputs::{Said, Why};
use sikkatu_model::mep::{basis, MepInputs};
use sikkatu_model::{Project, Source};

use crate::call::{reason_text, CallError};
use crate::journal::Effect;
use crate::ops::{bad_arg, internal};
use crate::registry::{
    parse_args, schema_of, typed, Args, ArgsError, EffectRule, Kind, LlmUse, OpCtx, OpDef,
};
use crate::things::room_name;

const SET: &str = "mep.set";
const EXPLAIN: &str = "mep.explain";

/// `mep.set {indoor?, dhw?, cool_rooms?, fixtures?, water_inlet?, sewer_outlet?, plant?,
/// install_t_c?, forget?, quote}`.
impl Args for Said {
    fn check(&self) -> Result<(), ArgsError> {
        let q = self.quote.trim();
        if q.is_empty() {
            return Err(ArgsError::new("/quote", "arg-missing"));
        }
        if q.chars().count() > QUOTE_MAX {
            return Err(ArgsError::new("/quote", "arg-too-long"));
        }
        let Some(wrong) = self.wrong() else {
            return Ok(());
        };
        let (reason, detail) = match wrong.why {
            Why::Nothing => ("arg-missing", ""),
            Why::Contour => ("arg-invalid", "three points or more"),
            Why::Twice => ("arg-invalid", "one entry for a room"),
        };
        let mut e = ArgsError::new(&wrong.at, reason);
        e.detail = detail.to_string();
        Err(e)
    }
}

/// What has been said as it is now, without where it came from.
fn values(inputs: &MepInputs) -> Result<Value, CallError> {
    fn plain(v: Value) -> Value {
        match v {
            Value::Object(mut m) if m.len() == 2 && m.contains_key("source") => {
                plain(m.remove("value").unwrap_or_default())
            }
            Value::Object(m) => m.into_iter().map(|(k, v)| (k, plain(v))).collect(),
            Value::Array(a) => a.into_iter().map(plain).collect(),
            v => v,
        }
    }
    let said = MepInputs {
        packs: Vec::new(),
        ..inputs.clone()
    };
    serde_json::to_value(said).map(plain).map_err(internal)
}

/// `mep.set`.
fn mep_set(model: &mut Project, args: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    let said: Said = typed(args)?;
    if let Some(b) = said.impossible() {
        let words = [
            ("name", b.name),
            ("v", b.v),
            ("unit", b.unit),
            ("from", b.from),
            ("to", b.to),
        ];
        return Err(bad_arg(SET, &b.at, "mep-impossible", &words));
    }
    for (at, room) in said.rooms() {
        if room_name(model, room).is_none() {
            let id = [("id", room.to_string())];
            return Err(bad_arg(SET, &at, "id-unknown", &id));
        }
    }
    let source = Source::User {
        op: std::num::NonZeroU64::new(ctx.seq).expect("journal lines start at 1"),
        quote: said.quote.trim().to_string(),
    };
    said.write(model, &source);
    let mut out = json!({"inputs": values(&model.mep.inputs)?});
    let unusual = said.unusual();
    if !unusual.is_empty() {
        out["unusual"] = json!(unusual);
    }
    if let Some(from) = &model.mep.derived_from {
        let stale = from.differing(&basis(model).map_err(internal)?);
        if !stale.is_empty() {
            out["stale"] = json!(stale);
            out["note"] = json!(reason_text("mep-designed-before"));
        }
    }
    Ok(out)
}

/// What was said goes: the user's, whoever asks for it.
fn takes_away(_: &Project, args: &Value) -> bool {
    args["forget"].as_array().is_some_and(|f| !f.is_empty())
}

/// `mep.explain {id}`.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MepExplainArgs {
    /// A device `eqp-N`, a run `seg-N`, a fitting `fit-N`, an appliance `fxt-N`, an opening
    /// `mop-N` or a net `net-N`.
    pub id: String,
}

impl Args for MepExplainArgs {}

fn mep_explain(model: &Project, args: &Value, _: &OpCtx) -> Result<Value, CallError> {
    let a: MepExplainArgs = typed(args)?;
    match explain(model, &a.id) {
        Some(lines) => Ok(json!({"id": a.id, "lines": lines})),
        None => Err(bad_arg(EXPLAIN, "/id", "id-unknown", &[("id", a.id)])),
    }
}

/// The operations, in the order of the catalog.
pub fn ops() -> Vec<OpDef> {
    vec![
        OpDef {
            name: SET,
            effect: EffectRule::ByState {
                low: Effect::Additive,
                high: Effect::Destructive,
                raised: takes_away,
            },
            llm: LlmUse::None,
            agent: true,
            phase: 8,
            kind: Kind::Write(mep_set),
            args: parse_args::<Said>,
            schema: schema_of::<Said>,
            prepare: None,
        },
        OpDef {
            name: EXPLAIN,
            effect: EffectRule::Fixed(Effect::Read),
            llm: LlmUse::None,
            agent: true,
            phase: 8,
            kind: Kind::Read(mep_explain),
            args: parse_args::<MepExplainArgs>,
            schema: schema_of::<MepExplainArgs>,
            prepare: None,
        },
    ]
}
