// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the user says of the building services (`mep.inputs`): how cool the rooms are to be,
//! how hot the water, where the water comes and the sewer goes, where the machines stand, what
//! stands in the bathrooms, what glass and what insulation keep the heat out (PR 8.4). Each value
//! is kept with the words it was said in. What the maker of the windows tells of them goes to
//! their types in the library.
//!
//! A number is held against the limits of `data/mep/inputs.json`. One beyond the possible is a
//! slip or another unit (bar for kPa, m3/h for l/s) and is refused; one beyond the usual is
//! taken, and the answer says how it usually is.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sikkatu_model::lang::{object, ByLang, TextFile};
use sikkatu_model::mep::{
    CoolRoom, FixtureKind, GlassKind, HotWater, Indoor, MepInputs, Plant, RoomFixtures,
    SewerOutlet, Shell, Tone, UnitForm, WaterInlet,
};
use sikkatu_model::{Fact, Mm, OpeningType, Project, Real, Side, Source, SpcId, Xy, Xyz};
use sikkatu_norms::Source as Cited;

use crate::plain;

// ---------------------------------------------------------------- the limits

/// What a number of the inputs may be.
#[derive(Clone, Debug)]
pub struct Limit {
    /// Beyond these it is refused.
    pub possible: [f64; 2],
    /// Beyond these the answer says so.
    pub usual: [f64; 2],
    pub source: Cited,
}

/// The numbers of the inputs, by the names of the data and of the texts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Number {
    IndoorC,
    IndoorPct,
    TankC,
    HeatH,
    InletKpa,
    InletLS,
    InstallC,
    WindowU,
    WindowShgc,
    RoofMm,
}

impl Number {
    const ALL: [Number; 10] = [
        Number::IndoorC,
        Number::IndoorPct,
        Number::TankC,
        Number::HeatH,
        Number::InletKpa,
        Number::InletLS,
        Number::InstallC,
        Number::WindowU,
        Number::WindowShgc,
        Number::RoofMm,
    ];
}

/// Reads the data: every number has its limits, one within the other, and a whole source.
fn read(text: &str) -> Result<BTreeMap<Number, Limit>, String> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Document {
        doc: String,
        edition: String,
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Cite {
        doc: String,
        clause: String,
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Row {
        possible: [f64; 2],
        usual: [f64; 2],
        source: Cite,
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct File {
        #[allow(dead_code)]
        note: String,
        documents: BTreeMap<String, Document>,
        limits: BTreeMap<Number, Row>,
    }
    let f: File = serde_json::from_str(text).map_err(|e| e.to_string())?;
    for n in Number::ALL {
        f.limits.get(&n).ok_or(format!("no limits of {n:?}"))?;
    }
    let limit = |(n, r): (Number, Row)| {
        let ([a, d], [b, c]) = (r.possible, r.usual);
        if !(a <= b && b < c && c <= d) {
            return Err(format!("{n:?}: the usual is within the possible"));
        }
        let of = f.documents.get(&r.source.doc);
        let of = of.ok_or(format!("{n:?}: no document {}", r.source.doc))?;
        let source = Cited {
            doc: of.doc.clone(),
            edition: of.edition.clone(),
            clause: r.source.clause,
        };
        let whole = [&source.doc, &source.edition, &source.clause];
        if whole.iter().any(|w| w.trim().is_empty()) {
            return Err(format!("{n:?}: a source without its words"));
        }
        let limit = Limit {
            possible: r.possible,
            usual: r.usual,
            source,
        };
        Ok((n, limit))
    };
    f.limits.into_iter().map(limit).collect()
}

/// `data/mep/inputs.json`.
pub fn limits() -> &'static BTreeMap<Number, Limit> {
    static L: OnceLock<BTreeMap<Number, Limit>> = OnceLock::new();
    L.get_or_init(|| {
        read(include_str!("../../data/mep/inputs.json"))
            .unwrap_or_else(|e| panic!("data/mep/inputs.json: {e}"))
    })
}

// ---------------------------------------------------------------- what is said

/// The air of the cooled rooms in the heat.
#[derive(Clone, Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct IndoorSaid {
    /// Degrees Celsius.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub t_c: Option<f64>,
    /// Relative humidity, per cent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rh_pct: Option<f64>,
}

/// The hot water.
#[derive(Clone, Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HotWaterSaid {
    /// What the tank is kept at, degrees Celsius.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub t_tank_c: Option<f64>,
    /// In how many hours a cold tank is hot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub t_heat_h: Option<f64>,
}

/// A room that is cooled, or not, otherwise than rooms of its kind are.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CoolSaid {
    pub room: SpcId,
    pub cool: bool,
    /// Degrees Celsius, where it is to be other than in the rest of the house.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub t_c: Option<f64>,
    /// The indoor unit wanted there: `duct` (out of sight over the ceiling), `cassette` (in the
    /// ceiling), `wall`, `floor`, `ceiling` (under it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<UnitForm>,
}

/// What stands in a room, in place of what usually does.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FixturesSaid {
    pub room: SpcId,
    /// Every one of them; two alike are named twice, and none is an empty list.
    pub kinds: Vec<FixtureKind>,
}

/// Where the cold water comes to the house, and with what.
#[derive(Clone, Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct InletSaid {
    /// The side of the house.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side: Option<Side>,
    /// The point itself, when it is known, mm of the plan and over 0.000.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pos_mm: Option<[i64; 3]>,
    /// The pressure, kPa: 1 bar is 100.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pressure_kpa: Option<f64>,
    /// Litres a second: 1 m3/h is 0.28.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flow_l_s: Option<f64>,
}

/// Where the sewer leaves the house.
#[derive(Clone, Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OutletSaid {
    /// The side of the house.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side: Option<Side>,
    /// The bottom of the pipe inside at the face of the house, when it is known, mm.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pos_mm: Option<[i64; 3]>,
}

/// Where the machines stand.
#[derive(Clone, Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlantSaid {
    /// The room of the hot water tank.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room: Option<SpcId>,
    /// The contour the outdoor units may stand on, mm of the plan, three points or more.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pad: Option<Vec<[i64; 2]>>,
}

/// What keeps the heat out of the house beside its walls (those are `walls.set`).
#[derive(Clone, Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ShellSaid {
    /// The glass of the windows: one clear pane, one tinted, one that throws the sun back or with
    /// a film that does, two clear panes, two that keep the heat in, two that keep the sun out
    /// too, three that keep the heat in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub glass: Option<GlassKind>,
    /// By the sheet of the maker: the heat a window lets through with its frame, W/(m2 K).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_u: Option<f64>,
    /// By the sheet of the maker: the share of the heat of the sun that comes in, 0 to 1 (SHGC,
    /// g-value, solar factor).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_shgc: Option<f64>,
    /// How thick the insulation of the roof is, mm; 0 where there is none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roof_insulation_mm: Option<f64>,
    /// Whether the roof is light, dark or neither.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roof: Option<Tone>,
    /// The same of the outside walls.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub walls: Option<Tone>,
}

impl ShellSaid {
    pub fn says(&self) -> bool {
        self.glass.is_some()
            || self.window_u.is_some()
            || self.window_shgc.is_some()
            || self.roof_insulation_mm.is_some()
            || self.roof.is_some()
            || self.walls.is_some()
    }
}

/// A part of the inputs.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Part {
    Indoor,
    Dhw,
    CoolRooms,
    Fixtures,
    WaterInlet,
    SewerOutlet,
    Plant,
    Shell,
    GasHob,
    InstallTC,
}

/// What the user has said of the services, and how he said it. What is not named stays as it
/// was.
#[derive(Clone, Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Said {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub indoor: Option<IndoorSaid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dhw: Option<HotWaterSaid>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cool_rooms: Vec<CoolSaid>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fixtures: Vec<FixturesSaid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub water_inlet: Option<InletSaid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sewer_outlet: Option<OutletSaid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plant: Option<PlantSaid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shell: Option<ShellSaid>,
    /// Whether one will cook on gas.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gas_hob: Option<bool>,
    /// The temperature the pipes will be joined at, degrees Celsius.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub install_t_c: Option<f64>,
    /// What is to be as if nothing had been said of it, before the rest is taken.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub forget: Vec<Part>,
    /// The words of the user.
    pub quote: String,
}

/// Why something said cannot be taken: the pointer to it and what is wrong.
#[derive(Clone, Debug, PartialEq)]
pub struct Wrong {
    pub at: String,
    pub why: Why,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// Nothing is said at all, or a part says nothing.
    Nothing,
    /// A contour of fewer than three points.
    Contour,
    /// One room is named twice.
    Twice,
}

/// A number beyond its limits, in the words of the current language: where it was said, what
/// it is, how much was said and how much it may be.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Beyond {
    pub at: String,
    pub name: String,
    pub unit: String,
    pub v: String,
    pub from: String,
    pub to: String,
}

/// The words of the numbers (`data/texts_<lang>.json`, object `mep`).
#[derive(Deserialize)]
struct Words {
    unusual: String,
    numbers: BTreeMap<Number, Name>,
}

#[derive(Deserialize)]
struct Name {
    name: String,
    unit: String,
}

fn words() -> &'static Words {
    static W: ByLang<Words> = ByLang::new();
    object(TextFile::Texts, "mep", &W)
}

impl Said {
    /// Its numbers, each with the pointer to it.
    fn numbers(&self) -> Vec<(String, Number, f64)> {
        let mut out = Vec::new();
        let mut add = |at: String, n: Number, v: Option<f64>| out.extend(v.map(|v| (at, n, v)));
        if let Some(i) = &self.indoor {
            add("/indoor/t_c".into(), Number::IndoorC, i.t_c);
            add("/indoor/rh_pct".into(), Number::IndoorPct, i.rh_pct);
        }
        if let Some(d) = &self.dhw {
            add("/dhw/t_tank_c".into(), Number::TankC, d.t_tank_c);
            add("/dhw/t_heat_h".into(), Number::HeatH, d.t_heat_h);
        }
        for (i, c) in self.cool_rooms.iter().enumerate() {
            add(format!("/cool_rooms/{i}/t_c"), Number::IndoorC, c.t_c);
        }
        if let Some(w) = &self.water_inlet {
            let at = |field| format!("/water_inlet/{field}");
            add(at("pressure_kpa"), Number::InletKpa, w.pressure_kpa);
            add(at("flow_l_s"), Number::InletLS, w.flow_l_s);
        }
        if let Some(s) = &self.shell {
            let at = |field| format!("/shell/{field}");
            add(at("window_u"), Number::WindowU, s.window_u);
            add(at("window_shgc"), Number::WindowShgc, s.window_shgc);
            add(
                at("roof_insulation_mm"),
                Number::RoofMm,
                s.roof_insulation_mm,
            );
        }
        add("/install_t_c".into(), Number::InstallC, self.install_t_c);
        out
    }

    /// The rooms it names, each with the pointer to it.
    pub fn rooms(&self) -> Vec<(String, &SpcId)> {
        let cool = self.cool_rooms.iter().enumerate();
        let cool = cool.map(|(i, c)| (format!("/cool_rooms/{i}/room"), &c.room));
        let fixtures = self.fixtures.iter().enumerate();
        let fixtures = fixtures.map(|(i, f)| (format!("/fixtures/{i}/room"), &f.room));
        let plant = self.plant.as_ref().and_then(|p| p.room.as_ref());
        let plant = plant.map(|room| ("/plant/room".to_string(), room));
        cool.chain(fixtures).chain(plant).collect()
    }

    /// What is wrong with its form: a part that says nothing, a contour of two points, a room
    /// named twice. Of a number that cannot be tells [`Said::impossible`].
    pub fn wrong(&self) -> Option<Wrong> {
        let wrong = |at: &str, why| {
            let at = at.to_string();
            Some(Wrong { at, why })
        };
        // A part that is named says something.
        let parts = [
            (
                "/indoor",
                self.indoor
                    .as_ref()
                    .map(|i| i.t_c.is_some() || i.rh_pct.is_some()),
            ),
            (
                "/dhw",
                self.dhw
                    .as_ref()
                    .map(|d| d.t_tank_c.is_some() || d.t_heat_h.is_some()),
            ),
            (
                "/water_inlet",
                self.water_inlet.as_ref().map(|w| {
                    let place = w.side.is_some() || w.pos_mm.is_some();
                    place || w.pressure_kpa.is_some() || w.flow_l_s.is_some()
                }),
            ),
            (
                "/sewer_outlet",
                self.sewer_outlet
                    .as_ref()
                    .map(|s| s.side.is_some() || s.pos_mm.is_some()),
            ),
            (
                "/plant",
                self.plant
                    .as_ref()
                    .map(|p| p.room.is_some() || p.pad.is_some()),
            ),
            ("/shell", self.shell.as_ref().map(ShellSaid::says)),
        ];
        for (at, says) in parts {
            if says == Some(false) {
                return wrong(at, Why::Nothing);
            }
        }
        let lists = !(self.cool_rooms.is_empty() && self.fixtures.is_empty());
        let one = parts.iter().any(|(_, says)| says.is_some())
            || self.install_t_c.is_some()
            || self.gas_hob.is_some();
        if !(one || lists || !self.forget.is_empty()) {
            return wrong("/indoor", Why::Nothing);
        }
        let pad = self.plant.as_ref().and_then(|p| p.pad.as_ref());
        if pad.is_some_and(|c| c.len() < 3) {
            return wrong("/plant/pad", Why::Contour);
        }
        let rooms = self.rooms();
        for (i, (at, room)) in rooms.iter().enumerate() {
            let list = |at: &str| at.split('/').nth(1).map(String::from);
            let before = rooms[..i].iter();
            let same = |(b, r): &&(String, &SpcId)| r == room && list(b) == list(at);
            if before.clone().any(|x| same(&x)) {
                return wrong(at, Why::Twice);
            }
        }
        None
    }

    /// Its numbers beyond the limits `of` a number names.
    fn beyond(&self, of: impl Fn(&Limit) -> [f64; 2]) -> impl Iterator<Item = Beyond> {
        let numbers = self.numbers().into_iter();
        let out: Vec<Beyond> = numbers
            .filter_map(|(at, n, v)| {
                let [from, to] = of(&limits()[&n]);
                let said = &words().numbers[&n];
                (!(from..=to).contains(&v)).then(|| Beyond {
                    at,
                    name: said.name.clone(),
                    unit: said.unit.clone(),
                    v: plain(v),
                    from: plain(from),
                    to: plain(to),
                })
            })
            .collect();
        out.into_iter()
    }

    /// The first number that cannot be: a slip, or another unit.
    pub fn impossible(&self) -> Option<Beyond> {
        self.beyond(|l| l.possible).next()
    }

    /// Its numbers that can be and are not as they usually are, each in a sentence.
    pub fn unusual(&self) -> Vec<String> {
        let sentence = |b: Beyond| {
            let text = words().unusual.replace("{name}", &b.name);
            let text = text.replace("{unit}", &b.unit).replace("{v}", &b.v);
            text.replace("{from}", &b.from).replace("{to}", &b.to)
        };
        self.beyond(|l| l.usual).map(sentence).collect()
    }

    /// Writes it into the inputs of `p`, each value with `source`. It has been checked.
    pub fn write(&self, p: &mut Project, source: &Source) {
        let shell = self.shell.as_ref();
        // Another glass than that of the sheet, or none that was said: the numbers of the sheet
        // are of another window.
        if self.forget.contains(&Part::Shell) || shell.is_some_and(|s| s.glass.is_some()) {
            for t in windows(p) {
                (t.u_w_m2k, t.shgc) = (None, None);
            }
        }
        if let Some(s) = shell {
            for t in windows(p) {
                put(&mut t.u_w_m2k, s.window_u.map(Real), source);
                put(&mut t.shgc, s.window_shgc.map(Real), source);
            }
        }
        let inputs = &mut p.mep.inputs;
        for part in &self.forget {
            forget(inputs, *part);
        }
        if let Some(i) = &self.indoor {
            let to = inputs.indoor.get_or_insert_with(Indoor::default);
            put(&mut to.t_c, i.t_c.map(Real), source);
            put(&mut to.rh_pct, i.rh_pct.map(Real), source);
        }
        if let Some(d) = &self.dhw {
            let to = inputs.dhw.get_or_insert_with(HotWater::default);
            put(&mut to.t_tank_c, d.t_tank_c.map(Real), source);
            put(&mut to.t_heat_h, d.t_heat_h.map(Real), source);
        }
        for c in &self.cool_rooms {
            let at = inputs.cool_rooms.iter().position(|x| x.room == c.room);
            // Of a room that is cooled what was said before stays: who asks for another unit has
            // not taken back how warm it is to be.
            let before = at.map(|i| inputs.cool_rooms.remove(i));
            let before = before.filter(|b| b.cool.value && c.cool);
            let (mut t_c, mut unit) = before.map_or((None, None), |b| (b.t_c, b.unit));
            put(&mut t_c, c.t_c.map(Real), source);
            put(&mut unit, c.unit, source);
            inputs.cool_rooms.push(CoolRoom {
                room: c.room.clone(),
                cool: fact(c.cool, source),
                t_c,
                unit,
            });
        }
        for f in &self.fixtures {
            inputs.fixtures.retain(|x| x.room != f.room);
            inputs.fixtures.push(RoomFixtures {
                room: f.room.clone(),
                kinds: fact(f.kinds.clone(), source),
            });
        }
        let point = |q: [i64; 3]| Xyz(Mm(q[0]), Mm(q[1]), Mm(q[2]));
        if let Some(w) = &self.water_inlet {
            let to = inputs.water_inlet.get_or_insert_with(WaterInlet::default);
            put(&mut to.side, w.side, source);
            put(&mut to.pos_mm, w.pos_mm.map(point), source);
            put(&mut to.pressure_kpa, w.pressure_kpa.map(Real), source);
            put(&mut to.flow_l_s, w.flow_l_s.map(Real), source);
        }
        if let Some(s) = &self.sewer_outlet {
            let to = inputs.sewer_outlet.get_or_insert_with(SewerOutlet::default);
            put(&mut to.side, s.side, source);
            put(&mut to.pos_mm, s.pos_mm.map(point), source);
        }
        if let Some(s) = &self.plant {
            let to = inputs.plant.get_or_insert_with(Plant::default);
            put(&mut to.room, s.room.clone(), source);
            let pad = s.pad.as_ref();
            let pad = pad.map(|c| c.iter().map(|[x, y]| Xy(Mm(*x), Mm(*y))).collect());
            put(&mut to.pad, pad, source);
        }
        if let Some(s) = shell {
            let to = inputs.shell.get_or_insert_with(Shell::default);
            put(&mut to.glass, s.glass, source);
            let mm = s.roof_insulation_mm.map(|v| Mm(v.round() as i64));
            put(&mut to.roof_insulation_mm, mm, source);
            put(&mut to.roof, s.roof, source);
            put(&mut to.walls, s.walls, source);
        }
        inputs.shell = inputs.shell.take().filter(|s| *s != Shell::default());
        put(&mut inputs.gas_hob, self.gas_hob, source);
        put(&mut inputs.install_t_c, self.install_t_c.map(Real), source);
        p.mep.normalize();
    }
}

/// The types of the windows and of the doors that are of glass as they are.
fn windows(p: &mut Project) -> impl Iterator<Item = &mut OpeningType> {
    p.lib.opening_types.iter_mut().filter(|t| t.glazed())
}

fn fact<T>(value: T, source: &Source) -> Fact<T> {
    Fact::new(value, source.clone())
}

fn put<T>(to: &mut Option<Fact<T>>, value: Option<T>, source: &Source) {
    if let Some(v) = value {
        *to = Some(fact(v, source));
    }
}

fn forget(inputs: &mut MepInputs, part: Part) {
    match part {
        Part::Indoor => inputs.indoor = None,
        Part::Dhw => inputs.dhw = None,
        Part::CoolRooms => inputs.cool_rooms.clear(),
        Part::Fixtures => inputs.fixtures.clear(),
        Part::WaterInlet => inputs.water_inlet = None,
        Part::SewerOutlet => inputs.sewer_outlet = None,
        Part::Plant => inputs.plant = None,
        Part::Shell => inputs.shell = None,
        Part::GasHob => inputs.gas_hob = None,
        Part::InstallTC => inputs.install_t_c = None,
    }
}
