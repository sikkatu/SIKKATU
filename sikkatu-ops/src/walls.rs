// SPDX-License-Identifier: AGPL-3.0-or-later
//! `walls.set {outer?, inner?, insulation?, gap_mm?, facing?, country?, forget?, quote}` (PR 4.9):
//! what the walls are made of, layer by layer, as the user has said it.
//!
//! Every call says only what is new: what was said before stays, and `forget` takes it back.
//! What nobody has said, a thickness or the air behind the facing, the program takes by habit
//! and names in the answer, so that the user can say otherwise; `sizes` has what there is to
//! choose from. A thickness no wall has is a slip of the pen or another unit, and the refusal
//! says which number was probably meant.
//!
//! The air goes by the facing: bricks want less of it than solar panels, which it cools. What
//! hangs in front of the wall hangs on a frame, and the answer says how heavy that is, what it is
//! anchored to and how long its brackets are to be: on the wall, and on the columns that come out
//! of it.
//!
//! How thick insulation usually is and which products are sold depend on the country. Where the
//! user has not named it (`country`) and nothing in the project shows it, the language stands for
//! it, and the answer says so (`country.note`).
//!
//! The walls of the plan there is change at once: its rooms are measured again, and its roof goes
//! as far past the new face of the house as past the old one. The frame and its loads are stale
//! after it: panels of concrete and facing bricks weigh more than all the rest of a wall.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sikkatu_brief::site::QUOTE_MAX;
use sikkatu_model::catalog::{part_name, wall_data, GapData, Product};
use sikkatu_model::extent::wall_pieces;
use sikkatu_model::facade::{outside_mm, skins, ways};
use sikkatu_model::input::num;
use sikkatu_model::lang::{list_sep, num2};
use sikkatu_model::walls::{
    lay, made, product, solar_walls, usual_insulation, Bracket, CoreSaid, Facing, FacingSaid,
    FrameOf, Held, Insulation, InsulationSaid, Layer, LayerOf, Made, Taken, WallsSaid,
};
use sikkatu_model::{
    GrdId, Hemisphere, Level, Masonry, MaterialKind, Mm, Node, Origin, Project, Real, Source,
};
use sikkatu_plan::rewall::{rewalled, Rewalled, Wider};
use sikkatu_struct::{place_of, snow_of, FoundBy, SnowHere};

use crate::call::{reason_text, CallError};
use crate::journal::Effect;
use crate::ops::bad_arg;
use crate::registry::{
    parse_args, schema_of, typed, Args, ArgsError, EffectRule, Kind, LlmUse, OpCtx, OpDef,
};
use crate::structure::is_country;

const OP: &str = "walls.set";
/// The longest name of a product.
const NAME_MAX: usize = 200;

/// What a wall is built of.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CoreArg {
    /// `aac` aerated concrete, `hollow_block`, `brick` solid, `rc_panel` precast of reinforced
    /// concrete.
    pub of: Masonry,
    /// Without what covers it, mm; the usual thickness when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thickness_mm: Option<i64>,
}

/// The insulation in front of the outside walls.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct InsulationArg {
    /// `stone_wool` basalt too, `glass_wool`, `eps` white foam, `xps` extruded foam, `pir`
    /// boards of polyurethane too, `other`.
    pub of: Insulation,
    /// Mm; what is usual in the climate when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thickness_mm: Option<i64>,
    /// Its maker and its name in the words of the user: `ROCKWOOL Thermalrock S80`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub product: Option<String>,
    /// By the sheet of its maker, kg/m³, when the user has given it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub density_kg_m3: Option<f64>,
    /// The same, W/(m K).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lambda_w_mk: Option<f64>,
}

/// What the house shows outside.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FacingArg {
    /// `brick` solid, `hollow_brick` with holes and `stone` stand on the foundation by themselves;
    /// `render` plaster; `panels` boards or tiles, `solar_panels`, `siding` and `wood` hang on a
    /// frame.
    pub of: Facing,
    /// Mm, of bricks their width; the usual thickness when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thickness_mm: Option<i64>,
    /// Without the frame, when the user has given it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kg_m2: Option<f64>,
    /// What the frame is of, when the user has said it: `steel` galvanised.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<FrameOf>,
}

/// A part of what was said of the walls.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WallPart {
    Outer,
    Inner,
    Insulation,
    Gap,
    Facing,
}

/// `walls.set {outer?, inner?, insulation?, gap_mm?, facing?, country?, forget?, quote}`.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WallsSetArgs {
    /// The outside walls without what covers them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outer: Option<CoreArg>,
    /// The partitions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inner: Option<CoreArg>,
    /// On the outside of the outside walls.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub insulation: Option<InsulationArg>,
    /// The air behind the facing, mm; 0 when there is none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gap_mm: Option<i64>,
    /// What covers the house outside.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub facing: Option<FacingArg>,
    /// Where the house is built, two letters: `th`, `ru`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub country: Option<String>,
    /// What the user takes back: there is no such layer, or the program chooses again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub forget: Vec<WallPart>,
    /// The words of the user.
    pub quote: String,
}

impl Args for WallsSetArgs {
    fn check(&self) -> Result<(), ArgsError> {
        let fail = |path: &str, reason: &'static str| Err(ArgsError::new(path, reason));
        let quote = self.quote.trim();
        if quote.is_empty() {
            return fail("/quote", "arg-missing");
        }
        if quote.chars().count() > QUOTE_MAX {
            return fail("/quote", "arg-too-long");
        }
        if self.country.as_deref().is_some_and(|c| !is_country(c)) {
            return fail("/country", "arg-invalid");
        }
        let layers = self.insulation.is_some() || self.facing.is_some() || self.gap_mm.is_some();
        if !layers && self.outer.is_none() && self.inner.is_none() && self.forget.is_empty() {
            return fail("/outer", "arg-missing");
        }
        if let Some(i) = &self.insulation {
            let name = i.product.as_deref();
            if name.is_some_and(|s| s.trim().is_empty() || s.chars().count() > NAME_MAX) {
                return fail("/insulation/product", "arg-invalid");
            }
            // By any sheet: from the lightest foam to a board of wood wool.
            if i.density_kg_m3.is_some_and(|v| !(5.0..=400.0).contains(&v)) {
                return fail("/insulation/density_kg_m3", "wall-density");
            }
            if i.lambda_w_mk.is_some_and(|v| !(0.01..=0.2).contains(&v)) {
                return fail("/insulation/lambda_w_mk", "wall-lambda");
            }
        }
        let weight = self.facing.as_ref().and_then(|f| f.kg_m2);
        if weight.is_some_and(|v| !(1.0..=700.0).contains(&v)) {
            return fail("/facing/kg_m2", "arg-invalid");
        }
        Ok(())
    }
}

/// A thickness that there is. Of one there is not the refusal says what there is, and which
/// number was meant where ten times more or less would do.
fn thick(path: &str, what: &str, has: i64, [least, most]: [i64; 2]) -> Result<Mm, CallError> {
    if (least..=most).contains(&has) {
        return Ok(Mm(has));
    }
    let guess = [has.saturating_mul(10), has / 10]
        .into_iter()
        .find(|v| (least..=most).contains(v));
    let mut vars = vec![
        ("what", what.to_string()),
        ("has", has.to_string()),
        ("least", least.to_string()),
        ("most", most.to_string()),
    ];
    let reason = match guess {
        Some(g) => {
            vars.push(("guess", g.to_string()));
            "wall-mm-guess"
        }
        None => "wall-mm",
    };
    let limits = json!({
        "has_mm": has,
        "least_mm": least,
        "most_mm": most,
        "guess_mm": guess,
    });
    Err(bad_arg(OP, path, reason, &vars).data("limits", limits))
}

fn core(path: &str, c: &CoreArg) -> Result<CoreSaid, CallError> {
    let d = &wall_data().materials[&c.of];
    let what = sikkatu_model::catalog::masonry_name(c.of);
    let at = format!("{path}/thickness_mm");
    let mm = c.thickness_mm;
    let mm = mm.map(|v| thick(&at, what, v, [d.least_mm, d.most_mm]));
    Ok(CoreSaid {
        of: c.of,
        thickness_mm: mm.transpose()?,
    })
}

fn insulation(i: &InsulationArg) -> Result<InsulationSaid, CallError> {
    let d = &wall_data().insulation_mm;
    let what = part_name(i.of.as_str());
    let mm = i.thickness_mm;
    let mm = mm.map(|v| thick("/insulation/thickness_mm", what, v, [d.least, d.most]));
    Ok(InsulationSaid {
        of: i.of,
        thickness_mm: mm.transpose()?,
        taken_mm: None,
        product: i.product.as_ref().map(|s| s.trim().to_string()),
        density_kg_m3: i.density_kg_m3.map(Real),
        lambda_w_mk: i.lambda_w_mk.map(Real),
    })
}

fn facing(f: &FacingArg) -> Result<FacingSaid, CallError> {
    let d = &wall_data().facings[&f.of];
    let what = part_name(&format!("facing_{}", f.of.as_str()));
    let mm = f.thickness_mm;
    let mm = mm.map(|v| thick("/facing/thickness_mm", what, v, [d.least_mm, d.most_mm]));
    if f.frame.is_some() && d.frame.is_none() {
        let vars = [("what", what.to_string())];
        return Err(bad_arg(OP, "/facing/frame", "wall-no-frame", &vars));
    }
    Ok(FacingSaid {
        of: f.of,
        thickness_mm: mm.transpose()?,
        kg_m2: f.kg_m2.map(Real),
        frame: f.frame,
    })
}

fn round(v: f64, to: f64) -> f64 {
    (v * to).round() / to
}

fn layer_json(l: &Layer) -> Value {
    let mut out = json!({"of": l.key, "name": l.name, "mm": l.mm});
    if l.kind.is_some() {
        out["kg_m2"] = json!(round(l.kg_m2(), 1.0));
    }
    if l.stands {
        out["stands_on"] = json!("foundation");
    }
    out
}

/// The products the program knows of a kind: those sold in the country, all of them where it is
/// not known, and those sold only in others.
fn sold(of: Insulation, country: Option<&str>) -> [Vec<&'static Product>; 2] {
    let all = wall_data().products.iter().filter(|p| p.of == of);
    let here = |p: &&Product| {
        country.is_none_or(|c| p.sold_in.is_empty() || p.sold_in.iter().any(|x| x == c))
    };
    let (here, abroad) = all.partition(here);
    [here, abroad]
}

/// The partitions the plan came with, where the user has not said what they are to be: they stay
/// as they are. None where they are the usual ones.
fn partitions(p: &Project, usual: &Layer) -> Option<Value> {
    let said = p.design_settings.wall_layers.as_ref()?;
    if said.inner.is_some() {
        return None;
    }
    let w = p.arch.walls.iter().find(|w| !w.external)?;
    let t = p.lib.wall_types.iter().find(|t| t.id == w.wall_type)?;
    let m = p.lib.materials.iter().find(|m| m.id == t.material)?;
    let (mm, kg) = (t.thickness_mm.0, m.density_kg_m3.0);
    let same = (mm, kg) == (usual.mm, usual.density_kg_m3);
    let kg_m2 = round(kg * mm as f64 / 1000.0, 1.0);
    (!same).then(|| json!({"name": m.grade, "mm": mm, "kg_m2": kg_m2}))
}

/// What there is to choose from for the walls of a house.
struct Sizes {
    /// Thicknesses its core is usually made in.
    outer: Vec<i64>,
    /// Those of its insulation: of the product where the program knows it, else the usual ones.
    insulation: Vec<i64>,
    /// The air behind its facing.
    gap: Option<&'static GapData>,
}

impl Sizes {
    fn of(p: &Project, m: &Made) -> Sizes {
        let d = wall_data();
        let said = p.design_settings.wall_layers.as_ref();
        let core = m.outer.first().map_or("", |l| l.key);
        let core = d.materials.iter().find(|(k, _)| k.as_str() == core);
        let insulation = said.and_then(|s| s.insulation.as_ref()).map(|i| {
            let known = i.product.as_deref().and_then(product);
            known.map_or(&d.insulation[&i.of].made_mm, |q| &q.mm)
        });
        let facing = said.and_then(|s| s.facing.as_ref());
        Sizes {
            outer: core.map_or(Vec::new(), |(_, of)| of.made_mm.clone()),
            insulation: insulation.cloned().unwrap_or_default(),
            gap: facing.and_then(|f| d.facings[&f.of].gap.as_ref()),
        }
    }

    fn json(&self) -> Value {
        let mut out = json!({});
        for (key, all) in [
            ("outer_mm", &self.outer),
            ("insulation_mm", &self.insulation),
        ] {
            if !all.is_empty() {
                out[key] = json!(all);
            }
        }
        if let Some(g) = self.gap {
            let most = wall_data().gap_mm.most;
            out["gap_mm"] = json!({"least": g.least_mm, "usual": g.mm, "most": most});
        }
        out
    }
}

/// Numbers one after another, for a text.
fn numbers(all: &[i64]) -> String {
    let all: Vec<String> = all.iter().map(|v| v.to_string()).collect();
    all.join(list_sep())
}

/// Two slabs that make up `mm` together, as near to each other as there are; the thicker one lies
/// on the wall.
fn two_slabs(mm: i64, sold: &[i64]) -> Option<[i64; 2]> {
    let pairs = sold.iter().map(|a| [*a, mm - a]);
    let pairs = pairs.filter(|[a, b]| a >= b && sold.contains(b));
    pairs.min_by_key(|[a, b]| a - b)
}

/// The least that one slab or two make up from `need` on; as it is where all are too thin.
fn slabs_for(need: i64, sold: &[i64]) -> i64 {
    let two = sold.iter().flat_map(|a| sold.iter().map(move |b| a + b));
    let all = sold.iter().copied().chain(two);
    all.filter(|t| *t >= need).min().unwrap_or(need)
}

/// Writes a note down: its key and what goes into its words.
type Note<'n> = dyn FnMut(&str, &[(&str, String)]) + 'n;

/// What a facing hangs on: how heavy that is, what it is anchored to, how far from it the facing
/// is and how long that makes the brackets, with what there is to say of it.
fn held_json(p: &Project, m: &Made, h: &Held, note: &mut Note) -> Value {
    let d = wall_data();
    let b = &d.brackets;
    let core = &m.outer[0];
    let said = p.design_settings.wall_layers.as_ref();
    let mut out = json!({
        "of": h.of,
        "name": part_name(&format!("frame_{}", h.of.as_str())),
        "kg_m2": h.kg_m2,
        "on": if h.on_beams { "beams" } else { "wall" },
        "reach_mm": h.reach_mm,
    });
    let sold = &d.frames[&h.of].brackets_mm;
    let key = match h.on_beams {
        _ if sold.is_empty() => "wall-frame-wood",
        true => "wall-frame-beams",
        false => "wall-frame",
    };
    note(key, &[("mm", h.reach_mm.to_string()), ("kg", num(h.kg_m2))]);
    if let Some(rail) = h.rail_mm() {
        out["rail_mm"] = json!(rail);
        let one = |key: &str, w: &Bracket| {
            let vars = [
                ("rail", rail.to_string()),
                ("least", w.least_mm.to_string()),
                ("most", w.most_mm.to_string()),
                ("take", w.take_mm.map_or(String::new(), |t| t.to_string())),
                ("made", sold.last().map_or(String::new(), |t| t.to_string())),
            ];
            (key.to_string(), vars)
        };
        let json = |w: &Bracket| json!({"take": w.take_mm, "least": w.least_mm, "most": w.most_mm});
        let on_wall = h.bracket(rail, h.reach_mm);
        if let Some(w) = &on_wall {
            out["bracket_mm"] = json(w);
            let key = match w.take_mm {
                Some(_) => "wall-bracket",
                None => "wall-bracket-extended",
            };
            let (key, vars) = one(key, w);
            note(&key, &vars);
        }
        // The columns come out nearer to the facing: one length does for both where it can.
        let take = on_wall.and_then(|w| w.take_mm);
        let near = h.from_columns_mm.and_then(|r| h.bracket(rail, r));
        if let Some(w) = near.filter(|w| take.is_none_or(|t| t > w.most_mm)) {
            out["bracket_on_columns_mm"] = json(&w);
            if w.take_mm.is_some() {
                let (key, vars) = one("wall-bracket-columns", &w);
                note(&key, &vars);
            }
        }
    } else if !sold.is_empty() {
        // The air the user has named is wide enough by the rules, but not for a usual rail.
        let covered = m.outer.iter().any(|l| l.of == Some(LayerOf::Insulation));
        let free = if covered { b.free_mm } else { 0 };
        let of = said
            .and_then(|s| s.facing.as_ref())
            .map(|f| &d.facings[&f.of]);
        if let Some(gap) = of.and_then(|f| f.gap.as_ref()) {
            let mm = h.room_mm + free;
            let need = gap.mm.max(b.rails_mm[0] + free);
            if mm >= gap.least_mm {
                let vars = [
                    ("rail", b.rails_mm[0].to_string()),
                    ("free", b.free_mm.to_string()),
                    ("need", need.to_string()),
                    ("mm", mm.to_string()),
                ];
                note("wall-bracket-tight", &vars);
            }
        }
    }
    let concrete = core.key == Masonry::RcPanel.as_str() && !sold.is_empty();
    if concrete && core.mm < b.concrete_mm {
        let vars = [
            ("least", b.concrete_mm.to_string()),
            ("plugs", b.plugs_mm.to_string()),
        ];
        note("wall-anchors-thin", &vars);
    }
    if h.reach_mm > b.reach_mm {
        note("wall-brackets-long", &[("most", b.reach_mm.to_string())]);
    }
    let ins = said.and_then(|s| s.insulation.as_ref());
    if let Some(l) = ins.and_then(|i| {
        let burns = d.insulation[&i.of].burns;
        m.outer
            .iter()
            .find(|l| burns && l.of == Some(LayerOf::Insulation))
    }) {
        note("wall-foam", &[("what", l.name.clone())]);
    }
    let whole = m.u_w_m2k();
    // Worth a word where it is a tenth of what goes out by the wall and more.
    if h.heat_w_m2k > 0.1 * (whole - h.heat_w_m2k) && h.of != FrameOf::Stainless {
        let vars = [("u", num2(whole)), ("bare", num2(whole - h.heat_w_m2k))];
        note("wall-frame-heat", &vars);
    }
    out["heat_w_m2k"] = json!(round(h.heat_w_m2k, 100.0));
    out
}

/// The sides of the world, clockwise from the north.
const SIDES: [&str; 8] = ["n", "ne", "e", "se", "s", "sw", "w", "nw"];

/// How much of the house its facing covers, m², without the doors and windows; of solar panels
/// on which sides of the world too, for the sun does not come to all of them alike.
fn faced(out: &mut Value, p: &Project) -> Vec<&'static str> {
    let turn = p.site.north_angle_deg.as_ref().map_or(0.0, |a| a.value.0);
    let turn = turn / 180.0 * std::f64::consts::PI;
    let (sin, cos) = (libm::sin(turn), libm::cos(turn));
    let mut by_side = [0.0; SIDES.len()];
    for s in skins(p).iter().filter(|s| s.layer.of == LayerOf::Facing) {
        let Some((_, [x, y])) = ways(s.wall) else {
            continue;
        };
        // The north is +y turned by the angle counter-clockwise, the east a quarter clockwise of it.
        let (east, north) = (x * cos + y * sin, y * cos - x * sin);
        let eighths = libm::atan2(east, north) / std::f64::consts::FRAC_PI_4;
        by_side[(eighths.round() as i64).rem_euclid(8) as usize] += s.area() * 1e-6;
    }
    let all: f64 = by_side.iter().sum();
    if all <= 0.0 {
        return Vec::new();
    }
    out["facing_m2"] = json!(round(all, 10.0));
    if !solar_walls(p) {
        return Vec::new();
    }
    let sides = SIDES.iter().zip(by_side).filter(|(_, m2)| *m2 > 0.0);
    let one = |(side, m2): (&&str, f64)| json!({"side": side, "m2": round(m2, 10.0)});
    out["sides"] = json!(sides.map(one).collect::<Vec<Value>>());
    let south = p.site.utm_origin.as_ref();
    let south = south.is_some_and(|o| o.value.hemisphere == Hemisphere::S);
    let mut notes = vec![if south {
        "wall-solar-south"
    } else {
        "wall-solar-north"
    }];
    let wished = p.brief.features.iter().any(|f| f.value == "solar_panels");
    notes.extend(wished.then_some("wall-solar-roof"));
    notes
}

/// What has come of the walls, for an answer.
pub(crate) fn made_json(p: &Project, m: &Made) -> Value {
    let kg: f64 = m.outer.iter().map(Layer::kg_m2).sum();
    let mm: i64 = m.outer.iter().map(|l| l.mm).sum();
    let mut outer = json!({
        "layers": m.outer.iter().map(layer_json).collect::<Vec<Value>>(),
        "mm": mm,
        "kg_m2": round(kg, 1.0),
        "u_w_m2k": round(m.u_w_m2k(), 100.0),
    });
    if let Some(left) = m.over_columns {
        outer["insulation_before_columns_mm"] = json!(left.max(0));
    }
    let own = partitions(p, &m.inner);
    let as_they_are = own.is_some();
    let inner = own.unwrap_or_else(|| layer_json(&m.inner));
    let mut out = json!({ "outer": outer, "inner": inner });
    let sizes = Sizes::of(p, m);
    let mut notes: Vec<String> = Vec::new();
    let mut note = |key: &str, vars: &[(&str, String)]| {
        let mut text = reason_text(key).to_string();
        for (k, v) in vars {
            text = text.replace(&format!("{{{k}}}"), v);
        }
        notes.push(text);
    };
    // What nobody has said.
    let of = |k: LayerOf| m.outer.iter().find(|l| l.of == Some(k));
    for t in &m.taken {
        let l = match t {
            Taken::Walls => {
                note("struct-walls-unsaid", &[]);
                continue;
            }
            Taken::Inner if as_they_are => continue,
            Taken::Inner => {
                let vars = [("mm", m.inner.mm.to_string())];
                note("wall-inner-taken", &vars);
                continue;
            }
            Taken::OuterThickness => m.outer.first(),
            Taken::InsulationThickness | Taken::InsulationNumbers => of(LayerOf::Insulation),
            Taken::Gap => of(LayerOf::Air),
            Taken::FacingThickness => of(LayerOf::Facing),
        };
        let Some(l) = l else { continue };
        let mut vars = vec![("what", l.name.clone()), ("mm", l.mm.to_string())];
        let made = match t {
            Taken::OuterThickness => &sizes.outer,
            Taken::InsulationThickness => &sizes.insulation,
            _ => &[][..],
        };
        vars.push(("made", numbers(made)));
        match t {
            Taken::InsulationNumbers => note("wall-product-unknown", &vars),
            Taken::InsulationThickness if made.is_empty() => note("wall-insulation-taken", &vars),
            Taken::InsulationThickness => note("wall-insulation-taken-of", &vars),
            Taken::Gap => {
                let key = match solar_walls(p) {
                    true => "wall-gap-solar",
                    false => "wall-gap-taken",
                };
                let mm = sizes.gap.map_or(0, |g| g.mm);
                note(key, &[("mm", mm.to_string())]);
            }
            _ if made.is_empty() => note("wall-taken", &vars),
            _ => note("wall-taken-of", &vars),
        }
    }
    let said = p.design_settings.wall_layers.as_ref();
    let ins = said.and_then(|s| s.insulation.as_ref());
    let known = ins.and_then(|i| product(i.product.as_deref()?));
    // The columns come through a thin insulation, and heat goes out by them.
    let least = wall_data().insulation_mm.over_columns;
    if let (Some(left), Some(l)) = (m.over_columns, of(LayerOf::Insulation)) {
        if left < least {
            // As much as slabs that are sold can make up, one or two of them.
            let need = l.mm - left + least;
            let need = known.map_or(need, |q| slabs_for(need, &q.mm));
            note("wall-columns-bare", &[("mm", need.to_string())]);
            out["outer"]["insulation_to_cover_columns_mm"] = json!(need);
        }
    }
    // Slabs nobody sells: two of them make up most thicknesses.
    let mm = ins.and_then(|i| i.thickness_mm).map(|t| t.0);
    if let (Some(q), Some(mm)) = (known, mm.filter(|_| of(LayerOf::Insulation).is_some())) {
        if !q.mm.contains(&mm) {
            let mut vars = vec![
                ("what", format!("{} {}", q.brand, q.name)),
                ("mm", mm.to_string()),
                ("made", numbers(&q.mm)),
            ];
            match two_slabs(mm, &q.mm) {
                Some([a, b]) => {
                    vars.extend([("a", a.to_string()), ("b", b.to_string())]);
                    note("wall-two-slabs", &vars);
                }
                None => note("wall-not-sold", &vars),
            }
        }
    }
    // The air the user has named, where it is too little for the facing to dry behind it.
    if let (Some(g), Some(mm)) = (sizes.gap, said.and_then(|s| s.gap_mm)) {
        let vars = [
            ("mm", mm.0.to_string()),
            ("least", g.least_mm.to_string()),
            ("usual", g.mm.to_string()),
        ];
        // Bricks may stand right against the wool, if that is what the user wants.
        if mm.0 < g.least_mm && (mm.0 > 0 || m.held.is_some()) {
            note("wall-gap-thin", &vars);
        } else if solar_walls(p) && mm.0 < g.mm {
            note("wall-gap-hot", &vars);
        }
    }
    if let Some(h) = &m.held {
        out["frame"] = held_json(p, m, h, &mut note);
    }
    if !notes.is_empty() {
        out["notes"] = json!(notes);
    }
    out["sizes"] = sizes.json();
    if let Some(i) = ins {
        let known = i.product.as_deref().and_then(product);
        match known {
            Some(p) => {
                out["product"] = json!({
                    "name": format!("{} {}", p.brand, p.name),
                    "sold_mm": p.mm,
                    "sheet": p.source.doc,
                    "url": p.source.url,
                });
            }
            None => {
                let place = place_of(p);
                let [here, abroad] = sold(i.of, place.code.as_deref());
                let one = |p: &&Product, far: bool| {
                    let mut out = json!({
                        "name": format!("{} {}", p.brand, p.name),
                        "sold_mm": p.mm,
                        "lambda_w_mk": p.lambda_w_mk,
                        "density_kg_m3": p.density_kg_m3,
                    });
                    if far {
                        out["sold_in"] = json!(p.sold_in);
                    }
                    out
                };
                // The user may have it brought from another country.
                let of = [("products", here, false), ("products_abroad", abroad, true)];
                for (key, all, far) in of {
                    if !all.is_empty() {
                        out[key] = json!(all.iter().map(|p| one(p, far)).collect::<Vec<Value>>());
                    }
                }
            }
        }
    }
    out
}

/// Makes the walls of the plan as they are said now, and brings its rooms, its windows, its roof
/// and its place on the plot in line with them; what was done.
pub(crate) fn rebuild(model: &mut Project, before: &Project, origin: &Origin) -> Rewalled {
    if model.design_settings.wall_layers.is_some() {
        let m = made(model);
        lay(model, &m, origin);
    }
    if model.lib.wall_types == before.lib.wall_types || model.arch.walls.is_empty() {
        return Rewalled::default();
    }
    rewalled(model, before)
}

/// What `rebuild` has done to the plan besides the walls, for an answer: into `out`, and into its
/// notes.
pub(crate) fn tell(out: &mut Value, p: &Project, done: &Rewalled) {
    let mut notes: Vec<String> = Vec::new();
    if let Some([dx, dy]) = done.moved_mm {
        let sides = [
            (dy, "wall-moved-n"),
            (-dy, "wall-moved-s"),
            (dx, "wall-moved-e"),
            (-dx, "wall-moved-w"),
        ];
        let far = sides.into_iter().filter(|(mm, _)| *mm > 0);
        let far = far.map(|(mm, key)| reason_text(key).replace("{mm}", &mm.to_string()));
        let far = far.collect::<Vec<String>>().join(list_sep());
        notes.push(reason_text("wall-house-moved").replace("{far}", &far));
        out["house_moved_mm"] = json!([dx, dy]);
    }
    if !done.wider.is_empty() {
        let name = |w: &Wider| {
            let s = p.arch.spaces.iter().find(|s| s.id == w.room);
            s.map_or_else(|| w.room.to_string(), |s| s.name.clone())
        };
        let mut rooms: Vec<String> = done.wider.iter().map(name).collect();
        rooms.dedup();
        let text = reason_text("wall-windows-wider");
        notes.push(text.replace("{rooms}", &rooms.join(list_sep())));
        let one = |w: &Wider| json!({"id": w.id, "room": w.room, "was_mm": w.was, "now_mm": w.now});
        out["windows_wider"] = json!(done.wider.iter().map(one).collect::<Vec<Value>>());
    }
    if !done.stairs.is_empty() {
        notes.push(reason_text("wall-stair-moved").to_string());
        out["stairs_moved"] = json!(done.stairs);
    }
    if !done.tight.is_empty() {
        let ids: Vec<String> = done.tight.iter().map(|id| id.to_string()).collect();
        notes.push(reason_text("wall-stair-tight").replace("{ids}", &ids.join(list_sep())));
        out["stairs_tight"] = json!(done.tight);
    }
    say(out, notes);
}

/// Puts `more` after the notes of an answer.
fn say(out: &mut Value, more: impl IntoIterator<Item = String>) {
    let more: Vec<Value> = more.into_iter().map(Value::String).collect();
    if more.is_empty() {
        return;
    }
    match out.get_mut("notes").and_then(Value::as_array_mut) {
        Some(all) => all.extend(more),
        None => out["notes"] = Value::Array(more),
    }
}

/// What the check of the plan finds in `after` that it did not find in `before`, in words.
fn fresh_issues(before: &Project, after: &Project) -> Vec<Value> {
    let all = |p: &Project| sikkatu_verify::plan_issues(p).0;
    let had: Vec<_> = all(before).into_iter().map(|i| (i.code, i.ids)).collect();
    let fresh = all(after).into_iter();
    let fresh = fresh.filter(|i| !had.contains(&(i.code, i.ids.clone())));
    let one = |i: sikkatu_model::Issue| json!({"code": i.code, "ids": i.ids, "message": i.message, "severity": i.severity});
    fresh.map(one).collect()
}

/// The beams along the top of the outside walls, storey by storey, for the answer of
/// `struct.derive`: they do the work of a ring beam ("armopoyas") that a house of blocks without
/// a frame needs there. A wall without a beam over it is named.
pub(crate) fn belts_answer(p: &Project) -> Value {
    let mut levels: Vec<&Level> = p.levels.iter().collect();
    levels.sort_by_key(|l| (l.elevation_mm.0, l.id.number()));
    let node = |n: &Node| {
        let at = |id: &GrdId| p.grid.iter().find(|g| &g.id == id).map(|g| g.pos_mm.0);
        Some((at(&n.x)?, at(&n.y)?))
    };
    let mut open: Vec<String> = Vec::new();
    let mut out: Vec<Value> = Vec::new();
    for (k, l) in levels.iter().enumerate() {
        let top = l.elevation_mm.0 + l.height_mm.0;
        // Under a pitched roof some of its beams are higher than its walls; those of the storey
        // above are not its own.
        let above = levels.get(k + 1).map(|n| n.elevation_mm.0 + n.height_mm.0);
        let mut on: Vec<String> = Vec::new();
        let walls = p
            .arch
            .walls
            .iter()
            .filter(|w| w.external && w.level == l.id);
        for w in walls {
            let along_x = w.a.1 == w.b.1;
            let of = |q: (i64, i64)| if along_x { (q.1, q.0) } else { (q.0, q.1) };
            let ((pos, a), (_, b)) = (of((w.a.0 .0, w.a.1 .0)), of((w.b.0 .0, w.b.1 .0)));
            let (lo, hi) = (a.min(b), a.max(b));
            // What of the wall has a beam over it.
            let mut parts: Vec<(i64, i64)> = Vec::new();
            for bm in &p.structure.beams {
                let level = p.levels.iter().find(|x| x.id == bm.level);
                let at_top = level.is_some_and(|x| {
                    let at = bm.top(x).0;
                    at >= top && above.is_none_or(|a| at < a)
                });
                let ends = node(&bm.a).zip(node(&bm.b)).filter(|_| at_top);
                let Some((c, d)) = ends else { continue };
                let ((p0, c), (p1, d)) = (of(c), of(d));
                if p0 != pos || p1 != pos || c.min(d) >= hi || c.max(d) <= lo {
                    continue;
                }
                parts.push((c.min(d), c.max(d)));
                if !on.contains(&bm.id.to_string()) {
                    on.push(bm.id.to_string());
                }
            }
            parts.sort_unstable();
            let reach = parts
                .iter()
                .fold(lo, |at, q| if q.0 <= at { at.max(q.1) } else { at });
            if reach < hi {
                open.push(w.id.to_string());
            }
        }
        on.sort_by(|a, b| sikkatu_model::cmp_ids(a, b));
        out.push(json!({"level": l.id, "name": l.name, "beams": on}));
    }
    let note = match open.is_empty() {
        true => reason_text("wall-belts").to_string(),
        false => reason_text("wall-belts-open").replace("{ids}", &open.join(list_sep())),
    };
    json!({"closed": open.is_empty(), "at": out, "note": note})
}

/// The panels the walls are built of, for the answer of `struct.derive`: how many there are when
/// one goes from column to column, the heaviest and the largest; none in walls of anything else.
pub(crate) fn panels_answer(p: &Project) -> Option<Value> {
    let mut all: Vec<(f64, [i64; 2])> = Vec::new();
    for w in &p.arch.walls {
        let Some(t) = p.lib.wall_types.iter().find(|t| t.id == w.wall_type) else {
            continue;
        };
        let m = p.lib.materials.iter().find(|m| m.id == t.material);
        let Some(m) = m.filter(|m| m.kind == MaterialKind::Panel) else {
            continue;
        };
        for q in wall_pieces(p, w) {
            let wide = q.to_mm - q.from_mm;
            let high = (q.height_mm + q.height_to_mm) as f64 / 2.0 - q.base_mm as f64;
            let holes = p.arch.openings.iter().filter(|o| o.host == w.id);
            let open: f64 = holes
                .map(|o| {
                    let (a, b) = (o.offset_mm.0 as f64, (o.offset_mm.0 + o.width_mm.0) as f64);
                    let across = (b.min(q.to_mm) - a.max(q.from_mm)).max(0.0);
                    let up = o.head_mm.0.min(q.height_mm.max(q.height_to_mm));
                    across * (up - o.sill_mm.0.max(q.base_mm)).max(0) as f64
                })
                .sum();
            let kg = (wide * high - open).max(0.0) * t.thickness_mm.0 as f64 * 1e-9;
            let tallest = q.height_mm.max(q.height_to_mm) - q.base_mm;
            all.push((
                kg * m.density_kg_m3.0 / 1000.0,
                [wide.round() as i64, tallest],
            ));
        }
    }
    let heaviest = all.iter().map(|q| q.0).reduce(f64::max)?;
    let largest = all
        .iter()
        .map(|q| q.1)
        .max_by_key(|s| (s[0] * s[1], s[0]))?;
    let heaviest = round(heaviest, 10.0);
    let [w, h] = largest;
    let note = reason_text("wall-panels")
        .replace("{n}", &all.len().to_string())
        .replace("{t}", &num(heaviest))
        .replace("{w}", &w.to_string())
        .replace("{h}", &h.to_string());
    Some(json!({
        "n": all.len(),
        "heaviest_t": heaviest,
        "largest_mm": largest,
        "note": note,
    }))
}

/// What a facing that stands by itself stands on, for the answer of `struct.derive`; none
/// without one.
pub(crate) fn facing_answer(p: &Project) -> Option<Value> {
    let stands = |t: &sikkatu_model::WallType| t.outside.iter().any(|l| l.stands);
    p.lib.wall_types.iter().find(|t| stands(t))?;
    let flanks = p.structure.footings.iter().filter_map(|f| f.flank.as_ref());
    let mut notes = Vec::new();
    let mut out = json!({});
    if let Some(mm) = flanks.map(|f| f.out_mm.0).max() {
        notes.push(reason_text("wall-on-flank").replace("{mm}", &mm.to_string()));
        out["beams_out_mm"] = json!(mm);
    } else if !p.structure.footings.is_empty() {
        notes.push(reason_text("wall-on-raft").to_string());
    }
    let floors = sikkatu_struct::facing_floors(p);
    if !floors.is_empty() {
        let high = wall_data().facing_height_mm / 1000;
        let text = reason_text("wall-on-floors").replace("{high}", &high.to_string());
        notes.push(text.replace("{levels}", &floors.join(list_sep())));
        out["floors"] = json!(floors);
    }
    notes.push(reason_text("wall-ties").to_string());
    out["notes"] = json!(notes);
    Some(out)
}

/// `walls.set`.
fn walls_set(model: &mut Project, args: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    let a: WallsSetArgs = typed(args)?;
    let before = model.clone();
    if a.country.is_some() {
        model.design_settings.country.clone_from(&a.country);
    }
    let source = Source::User {
        op: std::num::NonZeroU64::new(ctx.seq).expect("journal lines start at 1"),
        quote: a.quote.trim().to_string(),
    };
    let mut s = model
        .design_settings
        .wall_layers
        .take()
        .unwrap_or(WallsSaid {
            outer: None,
            inner: None,
            insulation: None,
            gap_mm: None,
            facing: None,
            source: source.clone(),
        });
    s.source = source;
    for part in &a.forget {
        let had = match part {
            WallPart::Outer => s.outer.take().is_some(),
            WallPart::Inner => s.inner.take().is_some(),
            WallPart::Insulation => s.insulation.take().is_some(),
            WallPart::Gap => s.gap_mm.take().is_some(),
            WallPart::Facing => s.facing.take().is_some(),
        };
        if !had {
            let word = serde_json::to_value(part).unwrap_or_default();
            let vars = [("of", word.as_str().unwrap_or_default().to_string())];
            return Err(bad_arg(OP, "/forget", "wall-not-said", &vars));
        }
    }
    if let Some(c) = &a.outer {
        s.outer = Some(core("/outer", c)?);
    }
    if let Some(c) = &a.inner {
        s.inner = Some(core("/inner", c)?);
    }
    if let Some(i) = &a.insulation {
        s.insulation = Some(insulation(i)?);
    }
    let rule = |s: &WallsSaid| {
        let facing = s.facing.as_ref()?;
        wall_data().facings[&facing.of].gap.as_ref()
    };
    let had = rule(&s).map(|g| g.mm);
    if let Some(f) = &a.facing {
        s.facing = Some(facing(f)?);
    }
    let gap = rule(&s);
    // The air goes by the facing: what was said of it behind one says nothing of another.
    if had != gap.map(|g| g.mm) {
        s.gap_mm = None;
    }
    if let Some(g) = a.gap_mm {
        let d = &wall_data().gap_mm;
        s.gap_mm = Some(match g {
            0 => Mm(0),
            g => thick("/gap_mm", part_name("air"), g, [d.least, d.most])?,
        });
        match (&s.facing, gap) {
            (None, _) => return Err(bad_arg(OP, "/gap_mm", "wall-gap-alone", &[])),
            (_, None) if g > 0 => return Err(bad_arg(OP, "/gap_mm", "wall-gap-none", &[])),
            _ => {}
        }
    }
    // What was said of all the walls in one word is said of each of them now.
    if let Some(of) = model.design_settings.walls.take() {
        let word = || CoreSaid {
            of,
            thickness_mm: None,
        };
        s.outer.get_or_insert_with(word);
        s.inner.get_or_insert_with(word);
    }
    model.design_settings.wall_layers = Some(s);
    // How thick the insulation is where nobody has said it: by the climate, once.
    let snow = !matches!(snow_of(model), SnowHere::None);
    let core_mm = made(model).outer.first().map_or(0, |l| l.mm);
    let said = model.design_settings.wall_layers.as_mut();
    if let Some(i) = said.and_then(|s| s.insulation.as_mut()) {
        if i.thickness_mm.is_none() {
            let known = i.product.as_deref().and_then(product);
            i.taken_mm = Some(Mm(usual_insulation(core_mm, snow, known)));
        }
    }
    let done = rebuild(model, &before, &Origin::new(ctx.seq, OP));
    let m = made(model);
    let mut out = made_json(model, &m);
    let place = place_of(model);
    out["country"] = json!({"code": place.code, "by": place.by});
    let said = model.design_settings.wall_layers.as_ref();
    if place.by == FoundBy::Language && said.is_some_and(|s| s.insulation.is_some()) {
        let code = place.code.clone().unwrap_or_default();
        let note = reason_text("wall-country-language").replace("{code}", &code);
        out["country"]["note"] = json!(note);
    }
    // How far from the axes of its outside walls the house ends.
    out["house_out_mm"] = json!({"was": outside_mm(&before), "now": outside_mm(model)});
    tell(&mut out, model, &done);
    let more = faced(&mut out, model);
    say(
        &mut out,
        more.into_iter().map(|key| reason_text(key).to_string()),
    );
    if model.lib.wall_types != before.lib.wall_types && !model.arch.walls.is_empty() {
        // The house that has grown may not fit on its plot, a room may be too small.
        let said = fresh_issues(&before, model);
        if !said.is_empty() {
            out["issues"] = json!(said);
        }
    }
    let error = |i: &Value| i["severity"] == "error";
    if out["issues"]
        .as_array()
        .is_some_and(|all| all.iter().any(error))
    {
        out["next"] = json!(reason_text("wall-plan-again"));
    } else if !model.structure.columns.is_empty() {
        out["next"] = json!(reason_text("wall-frame-stale"));
    }
    Ok(out)
}

/// The operation of the walls.
pub fn ops() -> Vec<OpDef> {
    vec![OpDef {
        name: OP,
        effect: EffectRule::Fixed(Effect::Destructive),
        llm: LlmUse::None,
        agent: true,
        phase: 4,
        kind: Kind::Write(walls_set),
        args: parse_args::<WallsSetArgs>,
        schema: schema_of::<WallsSetArgs>,
        prepare: None,
    }]
}
