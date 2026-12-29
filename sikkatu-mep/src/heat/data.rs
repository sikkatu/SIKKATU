// SPDX-License-Identifier: AGPL-3.0-or-later
//! The numbers of the reckoning, `data/mep/loads.json`: how faces give heat off, what the parts
//! of a house are of where nobody has said it, what people and things give. Each stands under a
//! source.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::Deserialize;
use serde_json::Value;
use sikkatu_model::mep::GlassKind;
use sikkatu_model::{OpeningMaterial, RoofKind, RoomKind};

use super::glass::Told;

/// One number.
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Number {
    pub v: f64,
}

/// A number for places without snow and one for those with it.
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct ByClimate<T> {
    pub warm: T,
    pub snow: T,
}

impl<T> ByClimate<T> {
    pub fn at(&self, snow: bool) -> &T {
        match snow {
            true => &self.snow,
            false => &self.warm,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Indoor {
    pub t_c: f64,
    pub rh_pct: f64,
}

/// A number for a wall, a floor and a ceiling.
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct ByFace {
    pub wall: f64,
    pub floor: f64,
    pub ceiling: f64,
}

#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Inside {
    pub air: ByFace,
    pub emits: f64,
    pub absorbs: ByFace,
    pub holds_j_m2k: Number,
}

#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Outside {
    windward: [f64; 2],
    leeward: [f64; 2],
    free: f64,
    rough: f64,
    station: [f64; 3],
    house: [f64; 3],
    pub emits: f64,
    pub ground: f64,
}

impl Outside {
    /// What a face gives off to the air at the wind of the station, W/(m² K): one of glass and
    /// one of a wall.
    pub fn air(&self, wind_m_s: f64) -> [f64; 2] {
        let [a, deep, high] = self.station;
        let [b, rough_deep, here] = self.house;
        let there = wind_m_s * libm::pow(deep / high, a) * libm::pow(here / rough_deep, b);
        let blown = |[k, n]: [f64; 2]| k * libm::pow(there.max(0.0), n);
        let blown = (blown(self.windward) + blown(self.leeward)) / 2.0;
        let glass = (self.free * self.free + blown * blown).sqrt();
        [glass, self.free + self.rough * (glass - self.free)]
    }
}

/// The air behind a facing on a frame and under tiles on battens.
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Behind {
    pub air: f64,
    pub facade: f64,
    pub roof: f64,
}

#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Stuff {
    pub lambda: f64,
    pub density: f64,
    pub heat: f64,
}

#[derive(Clone, Debug, Deserialize)]
struct Heat {
    by: BTreeMap<String, f64>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Sun {
    walls: BTreeMap<String, f64>,
    roof: BTreeMap<RoofKind_, f64>,
    pub terrace: f64,
    pub light: f64,
    pub dark: f64,
}

/// The kinds of roofs in the order of the data.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "snake_case")]
enum RoofKind_ {
    Flat,
    Shed,
    Gable,
    Hip,
}

#[derive(Clone, Debug, Deserialize)]
struct Panes {
    kinds: BTreeMap<GlassKind, Told>,
    usual: ByClimate<GlassKind>,
}

#[derive(Clone, Copy, Debug, Deserialize)]
struct FrameU {
    aluminium: f64,
    aluminium_snow: f64,
    pvc: f64,
    wood: f64,
}

#[derive(Clone, Copy, Debug, Deserialize)]
struct Frame {
    u: FrameU,
    wide_mm: f64,
    leaf_mm: f64,
}

#[derive(Clone, Copy, Debug, Deserialize)]
struct DoorU {
    aluminium: f64,
    pvc: f64,
    wood: f64,
}

#[derive(Clone, Copy, Debug, Deserialize)]
struct Door {
    u: DoorU,
}

#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Soil {
    pub lambda: f64,
    pub heat_j_m3k: f64,
}

#[derive(Clone, Copy, Debug, Deserialize)]
pub struct SlabMm {
    pub ground: f64,
    pub floor: f64,
}

#[derive(Clone, Copy, Debug, Deserialize)]
pub struct People {
    pub sensible_w: f64,
    pub latent_w: f64,
    pub radiant: f64,
    pub night: [f64; 2],
}

impl People {
    /// Whether they are asleep at `t` of the clock.
    pub fn asleep(&self, t: f64) -> bool {
        let [from, to] = self.night;
        t >= from || t < to
    }
}

/// The hours of a day something goes by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DayOf {
    Lamps,
    Things,
    Cooking,
}

#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Lamps {
    pub w_m2: f64,
    pub radiant: f64,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Things {
    w_m2: BTreeMap<RoomKind_, f64>,
    pub radiant: f64,
    pub latent: f64,
}

#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Fridge {
    pub w: f64,
    pub radiant: f64,
}

#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Cooking {
    pub w: f64,
    pub radiant: f64,
    pub latent: f64,
    pub lost: f64,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Gains {
    pub lamps: Lamps,
    pub things: Things,
    pub fridge: Fridge,
    pub cooking: Cooking,
    days: BTreeMap<DayOf, [f64; 24]>,
}

/// The kinds of rooms by their names in the data: `RoomKind` has no order of its own.
type RoomKind_ = String;

/// What is put in place of the parts of a house to tell what they would save.
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Better {
    pub glass: GlassKind,
    pub roof_mm: f64,
    pub walls_mm: f64,
}

#[derive(Clone, Debug, Deserialize)]
struct Specific {
    w_m2: ByClimate<BTreeMap<RoomKind_, f64>>,
    sensible: f64,
}

/// `data/mep/loads.json`.
#[derive(Clone, Debug, Deserialize)]
pub struct Data {
    pub percent: Number,
    pub indoor: Indoor,
    pub inside: Inside,
    pub outside: Outside,
    pub behind: Behind,
    layers: BTreeMap<String, Stuff>,
    heat: Heat,
    pub gap_m2k_w: Number,
    pub sun: Sun,
    pub roof_mm: ByClimate<f64>,
    pub terrace_mm: ByClimate<f64>,
    pub slab_mm: SlabMm,
    pub rafters: Number,
    pub frame_part: Number,
    glass: Panes,
    frame: Frame,
    door: Door,
    pub soil: Soil,
    pub people: People,
    pub gains: Gains,
    pub stairwell_m3_h: Number,
    pub instead: Better,
    specific: Specific,
}

/// The name of a kind of room in the data.
pub fn named(kind: RoomKind) -> String {
    let name = serde_json::to_value(kind).ok();
    let name = name.as_ref().and_then(Value::as_str);
    name.unwrap_or("other").to_string()
}

impl Data {
    /// A layer of floors, ceilings and roofs.
    pub fn stuff(&self, key: &str) -> Option<&Stuff> {
        self.layers.get(key)
    }

    /// What a kilogramme of a layer of the walls takes in, J/K.
    pub fn heat_of(&self, key: &str) -> f64 {
        self.heat.by.get(key).copied().unwrap_or(840.0)
    }

    /// How much of the sun a wall takes in by what it shows outside.
    pub fn wall_takes(&self, facing: Option<&str>) -> f64 {
        let of = |key: &str| self.sun.walls.get(key).copied();
        facing.and_then(of).or_else(|| of("unsaid")).unwrap_or(0.5)
    }

    pub fn roof_takes(&self, kind: RoofKind) -> f64 {
        let kind = match kind {
            RoofKind::Flat => RoofKind_::Flat,
            RoofKind::Shed => RoofKind_::Shed,
            RoofKind::Gable => RoofKind_::Gable,
            RoofKind::Hip => RoofKind_::Hip,
        };
        self.sun.roof[&kind]
    }

    pub fn glass_of(&self, kind: GlassKind) -> Told {
        self.glass.kinds[&kind]
    }

    /// The glass of a place where nobody has said which.
    pub fn usual_glass(&self, snow: bool) -> GlassKind {
        *self.glass.usual.at(snow)
    }

    /// A whole window `width` by `height` mm with this glass in a frame of this material: the
    /// glass and the bars by their areas. A leaf is a metre wide at most.
    pub fn window(&self, glass: Told, of: OpeningMaterial, snow: bool, size: [f64; 2]) -> Told {
        let f = &self.frame;
        let u = match (of, snow) {
            (OpeningMaterial::Aluminium, false) => f.u.aluminium,
            (OpeningMaterial::Aluminium, true) => f.u.aluminium_snow,
            (OpeningMaterial::Pvc, _) => f.u.pvc,
            (OpeningMaterial::Wood, _) => f.u.wood,
        };
        let [w, h] = size;
        let leaves = libm::ceil(w / f.leaf_mm).max(1.0);
        let wide = (w - (leaves + 1.0) * f.wide_mm).max(0.0);
        let high = (h - 2.0 * f.wide_mm).max(0.0);
        let part = (wide * high / (w * h)).clamp(0.0, 1.0);
        // Of the sun on a frame a little comes in: it is warmed and gives off to both sides.
        let by_frame = 0.6 * u / (u + 25.0);
        Told {
            u: part * glass.u + (1.0 - part) * u,
            shgc: part * glass.shgc + (1.0 - part) * by_frame,
        }
    }

    pub fn door_u(&self, of: OpeningMaterial) -> f64 {
        match of {
            OpeningMaterial::Aluminium => self.door.u.aluminium,
            OpeningMaterial::Pvc => self.door.u.pvc,
            OpeningMaterial::Wood => self.door.u.wood,
        }
    }

    /// What the things of a room give by the square metre at their most, W.
    pub fn things_w_m2(&self, kind: RoomKind) -> f64 {
        let w = self.gains.things.w_m2.get(&named(kind));
        w.copied().unwrap_or_default()
    }

    /// The share of its most something gives at an hour of the clock.
    pub fn share(&self, day: DayOf, clock: f64) -> f64 {
        self.gains.days[&day][(clock as usize).min(23)]
    }

    /// What a room of this kind takes by the square metre before anything is reckoned, W: what
    /// warms its air and what damps it.
    pub fn rough_w_m2(&self, kind: RoomKind, snow: bool) -> [f64; 2] {
        let by = self.specific.w_m2.at(snow);
        let w = by.get(&named(kind)).or_else(|| by.get("other"));
        let (w, dry) = (w.copied().unwrap_or(100.0), self.specific.sensible);
        [w * dry, w * (1.0 - dry)]
    }
}

/// Every number stands under a source, its own or one of what it is in, and every source names
/// a document of the file and a place in it.
pub fn cited(v: &Value) -> Result<(), String> {
    fn whole(of: &Value, at: &str, documents: &Value) -> Result<(), String> {
        let (doc, clause) = (of["doc"].as_str(), of["clause"].as_str());
        let named = doc.and_then(|d| documents.get(d));
        let words = |v: Option<&str>| v.is_some_and(|v| !v.trim().is_empty());
        let document =
            named.is_some_and(|d| words(d["doc"].as_str()) && words(d["edition"].as_str()));
        match document && words(clause) {
            true => Ok(()),
            false => Err(format!("{at}: a source without its words")),
        }
    }
    fn walk(v: &Value, at: &str, cited: bool, documents: &Value) -> Result<(), String> {
        match v {
            Value::Number(n) if !cited => Err(format!("{at}: {n} has no source")),
            Value::Array(a) => a.iter().try_for_each(|x| walk(x, at, cited, documents)),
            Value::Object(m) => {
                let own = m.get("source");
                own.map_or(Ok(()), |s| whole(s, at, documents))?;
                let cited = cited || own.is_some();
                m.iter()
                    .filter(|(k, _)| *k != "source")
                    .try_for_each(|(k, x)| walk(x, &format!("{at}/{k}"), cited, documents))
            }
            _ => Ok(()),
        }
    }
    walk(v, "", false, &v["documents"])
}

fn read(text: &str) -> Result<Data, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    cited(&v)?;
    serde_json::from_value(v).map_err(|e| e.to_string())
}

/// The numbers, read once.
pub fn data() -> &'static Data {
    static D: OnceLock<Data> = OnceLock::new();
    D.get_or_init(|| {
        read(include_str!("../../../data/mep/loads.json"))
            .unwrap_or_else(|e| panic!("data/mep/loads.json: {e}"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_number_has_its_source() {
        let d = data();
        assert_eq!(d.indoor.t_c, 24.0);
        for kind in [
            RoofKind::Flat,
            RoofKind::Shed,
            RoofKind::Gable,
            RoofKind::Hip,
        ] {
            assert!((0.1..1.0).contains(&d.roof_takes(kind)));
        }
        for key in [
            "tile",
            "screed",
            "falls",
            "concrete",
            "gypsum",
            "insulation",
            "timber",
        ] {
            assert!(d.stuff(key).is_some(), "{key}");
        }
        let bare = serde_json::json!({"documents": {}, "x": {"v": 1}});
        assert!(cited(&bare).unwrap_err().contains("has no source"));
        let half = serde_json::json!({"documents": {"a": {"doc": "A", "edition": ""}},
            "x": {"v": 1, "source": {"doc": "a", "clause": "1"}}});
        assert!(cited(&half).unwrap_err().contains("without its words"));
    }

    #[test]
    fn a_window_is_its_glass_and_its_frame() {
        let d = data();
        let one = d.glass_of(d.usual_glass(false));
        let of = |w: f64, h: f64| d.window(one, OpeningMaterial::Aluminium, false, [w, h]);
        let (small, large) = (of(600.0, 600.0), of(3000.0, 2100.0));
        // The larger, the more of it is glass.
        assert!(small.shgc < large.shgc && large.shgc < one.shgc);
        assert!((0.5..0.6).contains(&small.shgc) && (0.7..0.76).contains(&large.shgc));
        assert!(small.u > one.u && small.u < 5.9);
        // Of plastic it keeps the heat better.
        let two = d.glass_of(GlassKind::DoubleLowE);
        let of = |m| d.window(two, m, true, [1200.0, 1200.0]).u;
        assert!(of(OpeningMaterial::Pvc) < of(OpeningMaterial::Aluminium));
    }

    /// The wind of a station in the open comes to a house among others half as strong.
    #[test]
    fn the_wind_takes_the_heat_away() {
        let o = &data().outside;
        let ([glass, wall], [still, still_wall]) = (o.air(3.4), o.air(0.0));
        assert!(
            (5.5..7.0).contains(&glass) && wall > glass,
            "{glass} {wall}"
        );
        assert_eq!((still, still_wall), (2.8, 2.8));
        assert!(o.air(8.0)[1] > 1.5 * wall);
    }
}
