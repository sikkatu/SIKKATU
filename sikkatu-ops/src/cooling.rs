// SPDX-License-Identifier: AGPL-3.0-or-later
//! The climate of the plot and how much cooling the house needs (PR 8.4).
//!
//! `mep.climate {at?, lists?, blob?, file?}`: the days of design of the weather station nearest to the
//! plot, into `inputs/local/climate.json`. The program does not go to the internet, so whoever
//! calls it does, step by step: without a file the answer says what to fetch (`next`: an address
//! and the argument to give it as): the list of the stations of that part of the world, then the
//! file of the nearest one. With the file it is done. The package of Operit goes all the way in one
//! call. A user who has a file of a station himself gives it as `file`.
//!
//! `mep.loads {mode?}`: the heat to be taken out of every room, by the balance of heat of the
//! whole house on the hottest and the dampest day of every month ([`sikkatu_mep::heat`]), and
//! what other glass or more insulation would save; `mode: specific` is a first guess by the
//! square metre, for a house whose climate nobody has fetched yet. The project stays as it is;
//! `runs/mep-<hash>/loads.json` has it all ([`sikkatu_model::cooling`]), the answer the few
//! numbers to say first and `told`, the same in words for the user.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sikkatu_mep::cooling::{detailed, made_from, plot, specific, usual};
use sikkatu_mep::heat::climate::{apart_km, lists, nearest, Climate, Near, Wrong, FILE};
use sikkatu_mep::heat::house::{Given, NoHouse};
use sikkatu_mep::told::{told, told_beside};
use sikkatu_model::cooling::{CoolingLoads, LoadsMode, RoomLoad, COOLING_LOADS, LOADS_PREFIX};
use sikkatu_model::lang::num;
use sikkatu_model::{sha256_hex, to_canonical, Project, Sha256Hex};
use sikkatu_struct::{place_of, snow_of, SnowHere};
use sikkatu_verify::mep::{input_missing, NORTH};

use crate::call::{reason_text, CallError};
use crate::inputs::{file_name, get_blob, input_path, internal, load, read_input};
use crate::journal::Effect;
use crate::ops::op_failed;
use crate::registry::{
    parse_args, schema_of, typed, Args, ArgsError, EffectRule, Kind, LlmUse, OpCtx, OpDef,
};
use crate::runs::{runs_in_order, write_file, write_run, RUNS};
use crate::staging::waiting;
use crate::vendor::{as_blob, check_file};

const CLIMATE: &str = "mep.climate";
const LOADS: &str = "mep.loads";

/// The largest file of a station and the largest list of them, bytes.
const FILE_MAX: u64 = 30 * 1024 * 1024;
/// So many lists are asked for at most, and so many stations named.
const LISTS_MAX: usize = 3;
const STATIONS: usize = 5;
/// Less than this of a part of the heat of a room is not named in the answer, W.
const LEAST_W: i64 = 20;

/// `mep.climate {at?, lists?, blob?, file?}`.
#[derive(Clone, Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MepClimateArgs {
    /// The latitude and the longitude of the town the user has named, degrees, for a plot that has
    /// no place on the map yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<[f64; 2]>,
    /// The lists of stations the answer has asked for so far, in their order: blobs, sent to the
    /// server before the call (`POST /blobs`), or files inside `inputs/` of the project.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lists: Vec<String>,
    /// The file of the station as a blob.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blob: Option<Sha256Hex>,
    /// A file of a weather station the user has himself, a zip or its `.ddy`, inside `inputs/` of
    /// the project; with `blob`, what it is called.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
}

impl Args for MepClimateArgs {
    fn check(&self) -> Result<(), ArgsError> {
        if self.lists.len() > LISTS_MAX {
            return Err(ArgsError::new("/lists", "arg-invalid"));
        }
        if self
            .at
            .is_some_and(|[lat, lon]| !(lat.abs() <= 90.0 && lon.abs() <= 180.0))
        {
            return Err(ArgsError::new("/at", "arg-invalid"));
        }
        for (i, l) in self.lists.iter().enumerate() {
            if Sha256Hex::parse(l).is_err() {
                input_path(l).map_err(|_| ArgsError::new(&format!("/lists/{i}"), "file-path"))?;
            }
        }
        match (&self.file, &self.blob) {
            // The plot is asked of where its climate is.
            (None, None) => Ok(()),
            _ => check_file(&self.file, &self.blob),
        }
    }
}

/// The file of the station is kept with the project before the call is written down. A list has
/// the stations of half the world: it is looked into where it waits.
fn prepare(args: &Value, root: &Path) -> Result<Value, CallError> {
    let mut a: MepClimateArgs = typed(args)?;
    if a.file.is_some() || a.blob.is_some() {
        as_blob(CLIMATE, root, &a.file, &mut a.blob, FILE_MAX)?;
    }
    serde_json::to_value(a).map_err(internal)
}

/// The text of a list.
fn list(root: &Path, named: &str) -> Result<String, CallError> {
    let bytes = match Sha256Hex::parse(named) {
        Ok(sha) => waiting(root, &sha).map_or_else(|| get_blob(CLIMATE, root, &sha), Ok)?,
        Err(_) => read_input(CLIMATE, root, named, FILE_MAX)?,
    };
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// The climate of a project: none where nobody has fetched it, or what is there is no such file.
pub(crate) fn climate_of(root: &Path) -> Option<Climate> {
    let text = fs::read_to_string(root.join(FILE)).ok()?;
    Climate::read(&text).ok()
}

/// How far the station of a climate is from `at`, km.
fn away(at: Option<[f64; 2]>, c: &Climate) -> Option<f64> {
    at.map(|at| apart_km(at, [c.station.lat_deg, c.station.lon_deg]))
}

/// A climate in a few words.
fn shown(at: Option<[f64; 2]>, c: &Climate) -> Value {
    let hot = c.days.iter().max_by(|a, b| a.t_max_c.total_cmp(&b.t_max_c));
    let s = &c.station;
    let km = away(at, c).map(|km| (km * 10.0).round() / 10.0);
    json!({
        "file": FILE,
        "station": s.name,
        "country": s.country,
        "wmo": s.wmo,
        "km": km,
        "from": c.source,
        "mean_c": c.mean_c,
        "hottest": hot.map(|d| json!({"month": d.month, "t_max_c": d.t_max_c})),
    })
}

fn mep_climate(model: &mut Project, args: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    let a: MepClimateArgs = typed(args)?;
    if ctx.replay {
        return Ok(Value::Null);
    }
    let at = plot(model).or(a.at);
    if a.blob.is_some() || a.file.is_some() {
        let bytes = load(CLIMATE, ctx, a.file.as_deref(), a.blob.as_ref(), FILE_MAX)?;
        let name = file_name(a.file.as_deref(), a.blob.as_ref());
        let name = name.rsplit('/').next().unwrap_or(&name).to_string();
        let c = Climate::of_file(&name, &bytes, sha256_hex(&bytes).as_str()).map_err(|w| {
            let why = match w {
                Wrong::NotOne => "climate-not-one",
                Wrong::NoDays => "climate-no-days",
                Wrong::BadNumber => "climate-bad-number",
            };
            op_failed(CLIMATE, why, &[("file", name.clone())])
        })?;
        if ctx.touches_files() {
            let mut text = serde_json::to_string_pretty(&c).map_err(internal)?;
            text.push('\n');
            let dir = ctx.root.join("inputs/local");
            fs::create_dir_all(&dir).map_err(internal)?;
            write_file(&dir, "climate.json", text.as_bytes())?;
        }
        let mut out = shown(at, &c);
        let far = away(at, &c).filter(|km| *km > lists().far_km);
        if let Some(km) = far {
            let text = reason_text("climate-far").replace("{km}", &num(km.round()));
            out["note"] = json!(text.replace("{station}", &c.station.name));
        }
        return Ok(out);
    }
    let at = at.ok_or_else(|| op_failed(CLIMATE, "climate-no-plot", &[]))?;
    let country = place_of(model).code;
    let urls = lists().of(at, country.as_deref());
    let mut all: Vec<Near> = Vec::new();
    for named in &a.lists {
        let found = nearest(&list(ctx.root, named)?, at, STATIONS);
        if found.is_empty() {
            return Err(op_failed(CLIMATE, "climate-no-list", &[]));
        }
        all.extend(found);
    }
    all.sort_by(|x, y| x.km.total_cmp(&y.km).then_with(|| x.url.cmp(&y.url)));
    all.dedup_by(|b, a| a.url == b.url);
    all.truncate(STATIONS);
    let near = all.first().is_some_and(|n| n.km <= lists().near_km);
    let asked = a.lists.len();
    let more = urls.get(asked).filter(|_| !near && asked < LISTS_MAX);
    let stations: Vec<Value> = all
        .iter()
        .map(|n| json!({"name": n.name, "km": (n.km * 10.0).round() / 10.0, "url": n.url}))
        .collect();
    let next = match (more, all.first()) {
        (Some(url), _) => json!({"url": url, "as": "lists"}),
        (None, Some(n)) => json!({"url": n.url, "as": "blob"}),
        (None, None) => return Err(op_failed(CLIMATE, "climate-no-list", &[])),
    };
    let mut out = json!({"next": next, "stations": stations, "note": reason_text("climate-next")});
    if let Some(c) = climate_of(ctx.root) {
        out["now"] = shown(Some(at), &c);
    }
    Ok(out)
}

/// `mep.loads {mode?}`.
#[derive(Clone, Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MepLoadsArgs {
    /// `detailed` (as a rule): by the climate of the plot, which `mep.climate` brings. `specific`:
    /// a first guess by the area of the rooms, nothing is ordered by it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<LoadsWay>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LoadsWay {
    Detailed,
    Specific,
}

impl Args for MepLoadsArgs {}

/// Whether it snows at the place of the house.
fn snows(model: &Project) -> bool {
    match snow_of(model) {
        SnowHere::Said(s) => s.ground_kpa.0 > 0.0,
        SnowHere::None => false,
        SnowHere::Unknown => true,
    }
}

/// The hash the loads of the house would have now.
fn from_now(root: &Path, model: &Project, mode: LoadsMode) -> Option<Sha256Hex> {
    let climate = match mode {
        LoadsMode::Detailed => climate_of(root),
        LoadsMode::Specific => None,
    };
    made_from(model, snows(model), climate.as_ref())
}

/// The loads the project has.
pub(crate) struct Cooled {
    pub run: String,
    pub loads: CoolingLoads,
    /// The hash of what they would be reckoned from now.
    pub now: Option<Sha256Hex>,
}

impl Cooled {
    /// Whether they are those of the house, the climate and the words of the user as they stand.
    pub fn fresh(&self) -> bool {
        self.now.as_ref() == Some(&self.loads.made_from)
    }
}

/// The loads in the file of a run.
fn read_run(root: &Path, run: &str) -> Option<CoolingLoads> {
    let file = run
        .starts_with(LOADS_PREFIX)
        .then(|| root.join(RUNS).join(run))?;
    serde_json::from_str(&fs::read_to_string(file.join(COOLING_LOADS)).ok()?).ok()
}

/// The loads of a run.
pub(crate) fn loads_in(root: &Path, run: &str, model: &Project) -> Option<Cooled> {
    let loads = read_run(root, run)?;
    Some(Cooled {
        run: run.to_string(),
        now: from_now(root, model, loads.mode),
        loads,
    })
}

/// The newest loads of a project; those of the house as it stands before all others, and of them
/// those by the climate before a guess made later.
pub(crate) fn loads_of(root: &Path, model: &Project) -> Option<Cooled> {
    let runs = runs_in_order(root).ok()?;
    let runs = runs.into_iter().rev();
    let all: Vec<(String, CoolingLoads)> = runs
        .filter_map(|r| read_run(root, &r).map(|l| (r, l)))
        .collect();
    let mut newest: Option<Cooled> = None;
    for mode in [LoadsMode::Detailed, LoadsMode::Specific] {
        let mut of = all.iter().filter(|(_, l)| l.mode == mode).peekable();
        if of.peek().is_none() {
            continue;
        }
        let now = from_now(root, model, mode);
        let one = |(run, loads): &(String, CoolingLoads)| Cooled {
            run: run.clone(),
            loads: loads.clone(),
            now: now.clone(),
        };
        if let Some(fresh) = of.clone().find(|(_, l)| Some(&l.made_from) == now.as_ref()) {
            return Some(one(fresh));
        }
        // None is of this house: the newest of the better kind.
        if newest.is_none() {
            newest = of.next().map(one);
        }
    }
    newest
}

/// The loads for a screen: the house, every room, kW, and what is told of them.
pub(crate) fn shown_of(model: &Project, c: &Cooled) -> Value {
    let kw = |w: i64| (w as f64 / 100.0).round() / 10.0;
    let rooms = c.loads.rooms.iter();
    let rooms: BTreeMap<&str, f64> = rooms.map(|r| (r.id.as_str(), kw(r.load.total_w))).collect();
    json!({
        "fresh": c.fresh(),
        "kw": kw(c.loads.house.total_w),
        "rooms": rooms,
        "text": told_beside(model, &c.loads, snows(model)),
    })
}

/// Why there are no loads when something they are reckoned by is not there: its path, and the
/// finding the checks have for it.
fn missing(why: &str, path: &str) -> CallError {
    let e = op_failed(LOADS, why, &[]).data("missing", json!([path]));
    e.issues(vec![input_missing(&[path])])
}

fn no_loads(e: &NoHouse) -> CallError {
    match e {
        NoHouse::NoRooms => op_failed(LOADS, "cooling-no-rooms", &[]),
        NoHouse::NoNorth => missing("cooling-no-north", NORTH),
        NoHouse::NoneCooled => op_failed(LOADS, "cooling-none-cooled", &[]),
        NoHouse::BadWindow(id) => op_failed(LOADS, "cooling-bad-window", &[("id", id.clone())]),
    }
}

fn mep_loads(model: &mut Project, args: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    let a: MepLoadsArgs = typed(args)?;
    if ctx.replay {
        return Ok(Value::Null);
    }
    let snow = snows(model);
    let given = Given {
        snow,
        ..Given::default()
    };
    let loads = match a.mode.unwrap_or(LoadsWay::Detailed) {
        LoadsWay::Specific => specific(model, &given),
        LoadsWay::Detailed => {
            let climate = climate_of(ctx.root);
            let climate = climate.ok_or_else(|| missing("cooling-no-climate", FILE))?;
            detailed(model, &climate, &given)
        }
    }
    .map_err(|e| no_loads(&e))?;
    let bytes = to_canonical(&loads).map_err(internal)?;
    let run = format!(
        "{LOADS_PREFIX}{}",
        &sha256_hex(bytes.as_bytes()).as_str()[..12]
    );
    if ctx.touches_files() {
        write_run(ctx, &run, &[(COOLING_LOADS, bytes.as_bytes())])?;
    }
    let room = |r: &RoomLoad| {
        let parts = r
            .load
            .parts
            .iter()
            .filter(|(_, w)| w.total_w().abs() >= LEAST_W);
        let parts: BTreeMap<&String, i64> = parts.map(|(k, w)| (k, w.total_w())).collect();
        json!({
            "id": r.id,
            "name": r.name,
            "total_w": r.load.total_w,
            "sensible_w": r.load.sensible_w,
            "latent_w": r.load.latent_w,
            "when": r.load.when,
            "parts_w": parts,
        })
    };
    let mut out = json!({
        "run": run,
        "file": format!("{RUNS}/{run}/{COOLING_LOADS}"),
        "mode": loads.mode,
        "house": {
            "total_w": loads.house.total_w,
            "sensible_w": loads.house.sensible_w,
            "latent_w": loads.house.latent_w,
            "when": loads.house.when,
        },
        "rooms": loads.rooms.iter().map(room).collect::<Vec<_>>(),
        "savings": loads.savings,
        "taken": loads.taken,
        "told": told(model, &loads, snow).join("\n"),
    });
    if let Some(said) = usual(&loads, snow) {
        let mut said = serde_json::to_value(said).map_err(internal)?;
        // The words are the user's own.
        said.as_object_mut().map(|o| o.remove("quote"));
        out["usual"] = said;
    }
    if loads.preliminary {
        out["preliminary"] = json!(true);
    }
    Ok(out)
}

/// The operations, in the order of the catalog.
pub fn ops() -> Vec<OpDef> {
    vec![
        OpDef {
            name: CLIMATE,
            effect: EffectRule::Fixed(Effect::Additive),
            llm: LlmUse::None,
            agent: true,
            phase: 8,
            kind: Kind::Write(mep_climate),
            args: parse_args::<MepClimateArgs>,
            schema: schema_of::<MepClimateArgs>,
            prepare: Some(prepare),
        },
        OpDef {
            name: LOADS,
            effect: EffectRule::Fixed(Effect::Additive),
            llm: LlmUse::None,
            agent: true,
            phase: 8,
            kind: Kind::Write(mep_loads),
            args: parse_args::<MepLoadsArgs>,
            schema: schema_of::<MepLoadsArgs>,
            prepare: None,
        },
    ]
}
