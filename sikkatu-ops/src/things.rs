// SPDX-License-Identifier: AGPL-3.0-or-later
//! `loads.extra` (PR 4.8): the heavy things only the user can know of, a tank of water in the
//! attic, a hot tub, a grand piano, a stove of bricks, panels on the roof. They stay in
//! `design_settings.things`; `struct.derive` chooses the frame and the piles for them and
//! `loads.build` puts them into `lc-2`.
//!
//! What the user has not said of a thing, its weight or its size, is as such things are
//! (`data/things.json`), and the answer says so (`assumed`). A thing stands in a room or on
//! a flat roof; one without a place is refused, and so is one that finds none in the plan
//! once there is a plan. `none` writes down that the user was asked and has nothing heavy:
//! until then the answers of `struct.derive` and `loads.build` say that nobody has asked.
//!
//! Additive; destructive when things go.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sikkatu_brief::site::QUOTE_MAX;
use sikkatu_model::things::Nowhere;
use sikkatu_model::{Mm, Project, Real, RoofKind, Source, SpcId, ThgId, Thing, ThingKind, Xy};
use sikkatu_norms::things::{things, Said, Wanted};
use sikkatu_struct::{blank, homeless, sized, thing_name, thing_word};

use crate::call::{reason_text, CallError};
use crate::journal::Effect;
use crate::ops::op_failed;
use crate::registry::{
    parse_args, schema_of, typed, Args, ArgsError, EffectRule, Kind, LlmUse, OpCtx, OpDef,
};

const OP: &str = "loads.extra";
/// The most things of a house.
const THINGS_MAX: usize = 40;
/// The most that are alike in one item.
const ALIKE_MAX: u8 = 10;
/// The heaviest thing a house may hold, kg, and the longest side of one, mm.
const KG_MAX: f64 = 100_000.0;
const SIDE_MAX: i64 = 20_000;
/// The most by the square metre of a roof, kg.
const KG_M2_MAX: f64 = 1_000.0;

/// One thing as the user has said it, or several that are alike.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ThingSaid {
    pub kind: ThingKind,
    /// The room it stands in, `spc-4`; of one on the roof the room under it, or left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room: Option<SpcId>,
    /// `true`: it stands on the flat roof.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub on_roof: bool,
    /// The litres of water a tank, a tub, a pool or an aquarium holds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub litres: Option<f64>,
    /// What it weighs as it stands there, with its water, kg.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kg: Option<f64>,
    /// Of solar panels and a green roof: kg by the square metre of the roof.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kg_m2: Option<f64>,
    /// Of a green roof: how thick its soil is, mm.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub soil_mm: Option<f64>,
    /// Its two sides on the floor and its height, mm; of a pool its depth.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_mm: Option<[i64; 3]>,
    /// The middle of its place, mm of the plan, when the user has named the place; else the
    /// middle of the room is taken, where it is hardest on the floor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<[i64; 2]>,
    /// How many there are, when several are alike.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<u8>,
    /// What the user calls it, where `kind` does not say it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// `loads.extra {add?, remove?, none?, quote}`.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LoadsExtraArgs {
    /// The heavy things the user has named.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub add: Vec<ThingSaid>,
    /// The ids of things that are there no longer, `thg-1`; one to change goes and comes
    /// again in `add`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub remove: Vec<ThgId>,
    /// `true`: the user was asked and has nothing heavy.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub none: bool,
    /// The words of the user.
    pub quote: String,
}

fn over(v: Option<f64>, most: f64) -> bool {
    v.is_some_and(|v| !(v > 0.0 && v <= most))
}

fn check_thing(t: &ThingSaid) -> Result<(), (&'static str, &'static str)> {
    if over(t.kg, KG_MAX) {
        return Err(("/kg", "arg-range"));
    }
    if over(t.litres, KG_MAX) {
        return Err(("/litres", "arg-range"));
    }
    if over(t.kg_m2, KG_M2_MAX) {
        return Err(("/kg_m2", "arg-range"));
    }
    if over(t.soil_mm, KG_M2_MAX) {
        return Err(("/soil_mm", "arg-range"));
    }
    let side = |v: &i64| (1..=SIDE_MAX).contains(v);
    if t.size_mm.is_some_and(|s| !s.iter().all(side)) {
        return Err(("/size_mm", "arg-range"));
    }
    if t.count.is_some_and(|n| !(1..=ALIKE_MAX).contains(&n)) {
        return Err(("/count", "arg-range"));
    }
    if let Some(n) = &t.name {
        if n.trim().is_empty() || n.chars().count() > 80 {
            return Err(("/name", "arg-too-long"));
        }
    }
    let of_roof = [
        ("/kg_m2", t.kg_m2.is_some()),
        (
            "/soil_mm",
            t.soil_mm.is_some() && t.kind == ThingKind::GreenRoof,
        ),
    ];
    let of_place = [
        ("/room", t.room.is_some()),
        ("/litres", t.litres.is_some()),
        ("/kg", t.kg.is_some()),
        ("/size_mm", t.size_mm.is_some()),
        ("/at", t.at.is_some()),
        ("/count", t.count.is_some()),
    ];
    let wrong = if t.kind.over_roof() {
        of_place.iter().find(|f| f.1)
    } else {
        of_roof.iter().find(|f| f.1)
    };
    if let Some((path, _)) = wrong {
        return Err((path, "arg-unknown"));
    }
    if !t.kind.over_roof() && t.room.is_none() && !t.on_roof {
        return Err(("/room", "thing-where"));
    }
    Ok(())
}

impl Args for LoadsExtraArgs {
    fn check(&self) -> Result<(), ArgsError> {
        let q = self.quote.trim();
        if q.is_empty() {
            return Err(ArgsError::new("/quote", "arg-missing"));
        }
        if q.chars().count() > QUOTE_MAX {
            return Err(ArgsError::new("/quote", "arg-too-long"));
        }
        if self.add.is_empty() && self.remove.is_empty() && !self.none {
            return Err(ArgsError::new("/add", "arg-missing"));
        }
        if self.none && !(self.add.is_empty() && self.remove.is_empty()) {
            return Err(ArgsError::new("/none", "arg-invalid"));
        }
        if self.add.len() > THINGS_MAX {
            return Err(ArgsError::new("/add", "arg-too-long"));
        }
        for (i, t) in self.add.iter().enumerate() {
            if let Err((path, reason)) = check_thing(t) {
                return Err(ArgsError::new(&format!("/add/{i}{path}"), reason));
            }
        }
        Ok(())
    }
}

/// Things go: the user's, whoever names them.
fn takes_away(model: &Project, args: &Value) -> bool {
    let removes = args["remove"].as_array().is_some_and(|r| !r.is_empty());
    removes || (args["none"] == json!(true) && !model.design_settings.things().is_empty())
}

/// Why a thing has no place, for the user.
fn why(n: Nowhere) -> String {
    reason_text(match n {
        Nowhere::NoRoom => "thing-no-room",
        Nowhere::NoSpace => "thing-no-space",
        Nowhere::Storey => "thing-storey",
        Nowhere::Pitched => "thing-pitched",
    })
}

/// The refusal of a frame or of loads whose things have no place.
pub(crate) fn no_place(op: &str, model: &Project, lost: &[(String, Nowhere)]) -> CallError {
    let one = |(id, n): &(String, Nowhere)| {
        let t = model.design_settings.things().iter();
        let name = t.filter(|t| t.id.as_str() == id).map(thing_name).next();
        format!("{id} ({}): {}", name.unwrap_or_default(), why(*n))
    };
    let list: Vec<String> = lost.iter().map(one).collect();
    op_failed(op, "things-no-place", &[("list", list.join("; "))])
}

/// The heavy things of a house for an answer, and a note where nobody has asked for them.
pub(crate) fn things_answer(model: &Project) -> Value {
    let panels = sikkatu_model::things::wished(model).map(|t| {
        let kg_m2 = usual(model, t.kind, None);
        json!({"kind": t.kind, "name": thing_word(t.kind), "on_roof": true, "kg_m2": kg_m2})
    });
    let of = model.design_settings.things().iter().map(|t| {
        let mut v = json!({"id": t.id, "kind": t.kind, "name": thing_name(t)});
        if let Some(kg) = t.mass_kg {
            v["kg"] = json!(kg);
        }
        if let Some(s) = t.size_mm {
            v["size_mm"] = json!(s);
            // What a square metre of the floor bears, people being 150 kg or so.
            let m2 = s[0].0 as f64 * s[1].0 as f64 / 1e6;
            let kg = t.mass_kg.map_or(0.0, |m| m.0);
            v["presses_kg_m2"] = json!((kg / m2).round());
        }
        if t.kind.over_roof() {
            v["kg_m2"] = json!(usual(model, t.kind, t.kg_m2));
        }
        if let Some(room) = &t.room {
            v["room"] = json!({"id": room, "name": room_name(model, room)});
        }
        if t.on_roof {
            v["on_roof"] = json!(true);
        }
        v
    });
    let mut out = json!({ "of": of.chain(panels).collect::<Vec<Value>>() });
    if model.design_settings.things.is_none() {
        out["note"] = json!(reason_text("things-unsaid"));
    }
    out
}

/// What lies over the roof of the house, kg by the square metre.
fn usual(model: &Project, kind: ThingKind, said: Option<Real>) -> Option<f64> {
    let flat = RoofKind::Flat;
    let roof = model.arch.roofs.first().map_or(flat, |r| r.kind);
    let as_usual = || things().over_roof(kind, roof, None);
    said.map(|m| m.0).or_else(as_usual)
}

/// The name of a room of the plan, or of the brief before there is a plan.
pub(crate) fn room_name(model: &Project, id: &SpcId) -> Option<String> {
    let of_plan = model.arch.spaces.iter().find(|s| &s.id == id);
    let of_brief = model.brief.program.iter().find(|r| &r.id == id);
    of_plan
        .map(|s| s.name.clone())
        .or_else(|| of_brief.map(|r| r.name.clone()))
}

/// One thing of the model by what the user has said of it.
fn thing(model: &mut Project, s: &ThingSaid, source: Source) -> Result<(Thing, bool), CallError> {
    let name = s.name.as_ref().map(|n| n.trim().to_string());
    let called = name.clone().unwrap_or_else(|| thing_word(s.kind));
    if s.kind.over_roof() {
        let mut t = blank(model, s.kind, source);
        let soil = things().over_roof(s.kind, RoofKind::Flat, s.soil_mm);
        t.kg_m2 = s.kg_m2.or(soil.filter(|_| s.soil_mm.is_some())).map(Real);
        (t.name, t.on_roof) = (name, true);
        let assumed = t.kg_m2.is_none();
        return Ok((t, assumed));
    }
    if let Some(room) = &s.room {
        if room_name(model, room).is_none() {
            let vars = [("name", called), ("room", room.to_string())];
            return Err(op_failed(OP, "thing-no-such-room", &vars));
        }
    }
    let said = Said {
        litres: s.litres,
        kg: s.kg,
        size_mm: s.size_mm,
    };
    let r = things().standing(s.kind, &said).map_err(|w| {
        let reason = match w {
            Wanted::Mass => "thing-mass",
            Wanted::Size => "thing-size",
        };
        op_failed(OP, reason, &[("name", called)])
    })?;
    let mut t = blank(model, s.kind, source);
    (t.mass_kg, t.size_mm) = sized(r.kg, r.size_mm);
    (t.name, t.on_roof, t.room) = (name, s.on_roof, s.room.clone());
    t.at = s.at.map(|[x, y]| Xy(Mm(x), Mm(y)));
    Ok((t, r.mass_assumed || r.size_assumed))
}

/// `loads.extra`.
fn loads_extra(model: &mut Project, args: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    let a: LoadsExtraArgs = typed(args)?;
    let source = || Source::User {
        op: std::num::NonZeroU64::new(ctx.seq).expect("journal lines start at 1"),
        quote: a.quote.trim().to_string(),
    };
    let mut have = model.design_settings.things.take().unwrap_or_default();
    if a.none {
        have.clear();
    }
    for id in &a.remove {
        let Some(i) = have.iter().position(|t| &t.id == id) else {
            return Err(op_failed(OP, "thing-unknown", &[("id", id.to_string())]));
        };
        have.remove(i);
    }
    let mut added = Vec::new();
    let mut assumed = Vec::new();
    for s in &a.add {
        for _ in 0..s.count.unwrap_or(1) {
            let (t, guess) = thing(model, s, source())?;
            added.push(t.id.clone());
            if guess {
                assumed.push(t.id.clone());
            }
            have.push(t);
        }
    }
    if have.len() > THINGS_MAX {
        let most = [("most", THINGS_MAX.to_string())];
        return Err(op_failed(OP, "things-many", &most));
    }
    model.design_settings.things = Some(have);
    // Once there is a plan, what is new has its place in it.
    if !model.arch.spaces.is_empty() {
        let lost = homeless(model).into_iter();
        let lost = lost.filter(|(t, _)| added.contains(&t.id));
        let lost: Vec<(String, Nowhere)> = lost.map(|(t, n)| (t.id.to_string(), n)).collect();
        if !lost.is_empty() {
            return Err(no_place(OP, model, &lost));
        }
    }
    let mut out = json!({
        "things": things_answer(model)["of"],
        "added": added,
    });
    if !a.remove.is_empty() {
        out["removed"] = json!(a.remove);
    }
    if !assumed.is_empty() {
        out["assumed"] = json!(assumed);
        out["note"] = json!(reason_text("thing-assumed"));
    }
    if !model.structure.columns.is_empty() {
        out["next"] = json!(reason_text("things-frame-stale"));
    }
    Ok(out)
}

/// The operation, before those that build the loads.
pub fn ops() -> Vec<OpDef> {
    vec![OpDef {
        name: OP,
        effect: EffectRule::ByState {
            low: Effect::Additive,
            high: Effect::Destructive,
            raised: takes_away,
        },
        llm: LlmUse::None,
        agent: true,
        phase: 4,
        kind: Kind::Write(loads_extra),
        args: parse_args::<LoadsExtraArgs>,
        schema: schema_of::<LoadsExtraArgs>,
        prepare: None,
    }]
}
