// SPDX-License-Identifier: AGPL-3.0-or-later
//! What is taken from a document of a maker (`data/mep/vendor_kinds.json`): the kinds of
//! documents, the parts of each, the fields of a part with their units, their bounds and the
//! words they are printed under. No number of any equipment is among it.
//!
//! A kind is described by data and not by types, so that a field, a maker's word for it or a
//! language is added without a change of the program, and the reader, the checks, the schemas and
//! the question to the model cannot part from one another.

use std::cell::OnceCell;
use std::collections::BTreeMap;
use std::fmt;
use std::sync::OnceLock;

use schemars::JsonSchema;
use serde::de::{DeserializeOwned, Deserializer, MapAccess, Visitor};
use serde::{Deserialize, Serialize};
use sikkatu_brief::geology_data::unit_key;

/// The kind of a document: what stands in it.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    /// Outdoor units of a VRF system.
    VrfOutdoor,
    /// Its indoor units.
    VrfIndoor,
    /// Modules that heat water from it.
    VrfHydro,
    /// Boxes that part cooling from heating.
    VrfMs,
    /// Branch joints of its pipes.
    VrfJoints,
    /// The rules its pipes are designed by.
    VrfDesign,
    /// Air inlets, fans, hoods.
    Vent,
    /// Copper tubes for water.
    Copper,
    /// Pipes of the sewer inside.
    Drain,
    /// Tanks of hot water.
    Tank,
}

impl Kind {
    pub const ALL: [Kind; 10] = [
        Kind::VrfOutdoor,
        Kind::VrfIndoor,
        Kind::VrfHydro,
        Kind::VrfMs,
        Kind::VrfJoints,
        Kind::VrfDesign,
        Kind::Vent,
        Kind::Copper,
        Kind::Drain,
        Kind::Tank,
    ];

    /// The name in calls, in files and in names of packs.
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::VrfOutdoor => "vrf-outdoor",
            Kind::VrfIndoor => "vrf-indoor",
            Kind::VrfHydro => "vrf-hydro",
            Kind::VrfMs => "vrf-ms",
            Kind::VrfJoints => "vrf-joints",
            Kind::VrfDesign => "vrf-design",
            Kind::Vent => "vent",
            Kind::Copper => "copper",
            Kind::Drain => "drain",
            Kind::Tank => "tank",
        }
    }

    /// What is taken from a document of this kind.
    pub fn spec(self) -> &'static KindSpec {
        data()
            .kinds
            .get(self.as_str())
            .expect("every kind is read with the data")
    }
}

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Named things in the order of their file.
#[derive(Clone, Debug)]
pub struct Named<T>(pub Vec<(String, T)>);

impl<T> Default for Named<T> {
    fn default() -> Named<T> {
        Named(Vec::new())
    }
}

impl<T> Named<T> {
    pub fn get(&self, name: &str) -> Option<&T> {
        self.0.iter().find(|(n, _)| n == name).map(|(_, v)| v)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &T)> {
        self.0.iter().map(|(n, v)| (n.as_str(), v))
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.0.iter().map(|(n, _)| n.as_str())
    }
}

impl<'de, T: DeserializeOwned> Deserialize<'de> for Named<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Named<T>, D::Error> {
        struct All<T>(std::marker::PhantomData<T>);
        impl<'de, T: DeserializeOwned> Visitor<'de> for All<T> {
            type Value = Named<T>;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("an object")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Named<T>, A::Error> {
                let mut out = Vec::new();
                while let Some(one) = map.next_entry::<String, T>()? {
                    out.push(one);
                }
                Ok(Named(out))
            }
        }
        d.deserialize_map(All(std::marker::PhantomData))
    }
}

/// How a field is printed, and what is kept of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Type {
    /// The name of a model.
    Model,
    /// Words as they are printed.
    Text,
    /// A number of its unit.
    Number,
    /// A whole number of things.
    Count,
    /// A number without a unit.
    Plain,
    /// From one to another: `{min, nom, max}`.
    Range,
    /// Several such, each with what it is for.
    Ranges,
    /// Width, height and depth: `{w, h, d}`.
    Sizes,
    /// Several numbers, as of the speeds of a fan.
    List,
    /// What a row of a table is for: `{from, to}`, or `{from, below}` when the end is not in it.
    Span,
    /// How much a pipe falls: `1:100`, `1%`, as the part of one.
    Slope,
    /// One of the words of the data.
    Choice,
    /// What a system is made of, in HP.
    Modules,
    /// The second number of `15 x 1.0`, or a number of its own column.
    Wall,
    /// A number in the name of its row, which is a record by itself: `at 10 Pa`.
    Label,
    /// The numbers beside the rows of a matrix.
    Axis,
    /// The same of whole groups of rows, each a record.
    Group,
    /// The air over its columns: `{db, wb}`, or one temperature.
    Air,
    /// The numbers of the matrix.
    Cells,
    /// The points of a line of a chart: `[[along, up], [along, up]]`.
    Points,
}

/// Words a field is known by: one of the ways, all parts of it, each by one of its words.
#[derive(Clone, Debug, Default)]
pub struct Words(pub Vec<Vec<Vec<String>>>);

impl Words {
    fn read(all: &[String]) -> Words {
        let words = |part: &str| -> Vec<String> {
            let all = part.split('|').map(|w| w.trim().to_lowercase());
            all.filter(|w| !w.is_empty()).collect()
        };
        let parts = |way: &String| way.split('&').map(words).collect();
        Words(all.iter().map(parts).collect())
    }

    /// How much of `text`, which is in small letters, tells of it: the letters of the words
    /// found. None when it is not of it.
    pub fn found(&self, text: &str) -> Option<usize> {
        // A narrow column breaks a long word: `Combinatio` and `n (%)`.
        let whole: OnceCell<String> = OnceCell::new();
        let broken = |word: &str| {
            let one = word.chars().count() > 7 && word.chars().all(char::is_alphabetic);
            one && whole
                .get_or_init(|| text.split_whitespace().collect())
                .contains(word)
        };
        let of = |way: &Vec<Vec<String>>| -> Option<usize> {
            let longest = |part: &Vec<String>| {
                let found = part.iter().filter(|w| has(text, w) || broken(w));
                found.map(|w| w.chars().count()).max()
            };
            way.iter().map(longest).sum()
        };
        self.0.iter().filter_map(of).max()
    }

    /// How many parts of its best way `text` has.
    pub fn hits(&self, text: &str) -> usize {
        let of = |way: &Vec<Vec<String>>| {
            way.iter()
                .filter(|p| p.iter().any(|w| has(text, w)))
                .count()
        };
        self.0.iter().map(of).max().unwrap_or(0)
    }

    /// Whether `text` has every part of one of its ways.
    pub fn whole(&self, text: &str) -> bool {
        self.0
            .iter()
            .any(|way| way.iter().all(|p| p.iter().any(|w| has(text, w))))
    }

    /// Where in `text` the first of its words stands.
    pub fn at(&self, text: &str) -> Option<usize> {
        let words = self.0.iter().flatten().flatten();
        words.filter_map(|w| find(text, w)).min()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// Where `word` is in `text`. A word of up to three Latin letters, or two of Russian, is a whole
/// word: `tc` is not in `watch`; three of Russian begin one. A word that ends with `$` is all of
/// the text.
pub fn find(text: &str, word: &str) -> Option<usize> {
    if let Some(all) = word.strip_suffix('$') {
        return (text.trim() == all).then_some(0);
    }
    let letters = word.chars().count();
    let russian = word.chars().all(|c| ('\u{400}'..'\u{500}').contains(&c));
    let short = (letters < 4 && word.chars().all(|c| c.is_ascii_alphanumeric()))
        || (letters < 3 && russian);
    let first = letters < 4 && russian;
    let letter = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    let mut from = 0;
    while let Some(at) = text[from..].find(word) {
        let at = from + at;
        let (before, after) = (&text[..at], &text[at + word.len()..]);
        let (within, goes_on) = (
            letter(before.chars().next_back()),
            letter(after.chars().next()),
        );
        if !((short || first) && within || short && goes_on) {
            return Some(at);
        }
        from = at + word.len();
    }
    None
}

fn has(text: &str, word: &str) -> bool {
    find(text, word).is_some()
}

/// A field of a part.
#[derive(Clone, Debug, Deserialize)]
#[serde(from = "FieldFile")]
pub struct Field {
    pub kind: Type,
    /// Its quantity in the data.
    pub of: Option<String>,
    pub range: Option<[f64; 2]>,
    /// Without it a record says nothing.
    pub must: bool,
    /// Without it something cannot be designed (`data/mep/vendor_required.json`).
    pub need: bool,
    /// It is said in the text, not in a table.
    pub text: bool,
    /// A record that has it is of another part.
    pub drop: bool,
    /// Its choice is told only by a text that tells no other.
    pub only: bool,
    /// Which of the numbers of its cell it is, from 1.
    pub nth: Option<usize>,
    /// The field it is the same as where a document tells no difference.
    pub like: Option<String>,
    pub words: Words,
    pub not: Words,
    /// What the sentence that says it has besides, before the number or after it.
    pub near: Words,
    /// For the model, what it is.
    pub hint: String,
    pub choices: Vec<(String, Words)>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FieldFile {
    #[serde(rename = "type")]
    kind: Type,
    #[serde(default)]
    of: Option<String>,
    #[serde(default)]
    range: Option<[f64; 2]>,
    #[serde(default)]
    must: bool,
    #[serde(default)]
    text: bool,
    #[serde(default)]
    drop: bool,
    #[serde(default)]
    only: bool,
    #[serde(default)]
    nth: Option<usize>,
    #[serde(default)]
    like: Option<String>,
    words: Vec<String>,
    #[serde(default)]
    not: String,
    #[serde(default)]
    near: String,
    #[serde(default)]
    hint: String,
    #[serde(default)]
    choices: Named<String>,
}

fn any_of(text: String) -> Words {
    let some = Some(text).filter(|t| !t.is_empty());
    Words::read(&some.into_iter().collect::<Vec<_>>())
}

impl From<FieldFile> for Field {
    fn from(f: FieldFile) -> Field {
        Field {
            kind: f.kind,
            of: f.of,
            range: f.range,
            must: f.must,
            need: f.must,
            text: f.text,
            drop: f.drop,
            only: f.only,
            nth: f.nth,
            like: f.like,
            words: Words::read(&f.words),
            not: any_of(f.not),
            near: any_of(f.near),
            hint: f.hint,
            choices: f
                .choices
                .0
                .into_iter()
                .map(|(n, w)| (n, any_of(w)))
                .collect(),
        }
    }
}

impl Field {
    /// Its quantity.
    pub fn quantity(&self) -> Option<&'static Quantity> {
        data().quantities.get(self.of.as_ref()?)
    }

    /// Whether `v` can be a value of it at all.
    pub fn takes(&self, v: f64) -> bool {
        self.range.is_none_or(|[a, b]| v >= a && v <= b)
    }

    /// How much of the name `text` tells of it.
    pub fn named(&self, text: &str) -> Option<usize> {
        let no = self.not.found(text).is_some();
        self.words.found(text).filter(|_| !no)
    }
}

/// A part of a kind: records of the same fields.
#[derive(Clone, Debug, Deserialize)]
#[serde(from = "PartFile")]
pub struct Part {
    pub hint: String,
    /// Without it something cannot be designed.
    pub need: bool,
    /// The fields by which one record is not another.
    pub key: Vec<String>,
    /// The field a table may give in place of the name of a model: the horse power of a unit.
    pub alias: Option<String>,
    /// What a cubic metre of its tubes weighs, kg: with it the size of a tube tells what a metre
    /// of it weighs and holds.
    pub metal: Option<f64>,
    /// Words of the titles of its tables; none when the fields tell.
    pub title: Words,
    /// Words of titles its tables never have.
    pub not: Words,
    /// It is one record.
    pub one: bool,
    /// Its numbers are a matrix.
    pub matrix: bool,
    /// Its records are the lines of a chart ([`crate::charts`]): words of the titles of such.
    pub chart: Words,
    pub fields: Named<Field>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PartFile {
    hint: String,
    key: Vec<String>,
    #[serde(default)]
    alias: Option<String>,
    #[serde(default)]
    metal: Option<f64>,
    #[serde(default)]
    title: String,
    #[serde(default)]
    not: String,
    #[serde(default)]
    one: bool,
    #[serde(default)]
    matrix: bool,
    #[serde(default)]
    chart: String,
    fields: Named<Field>,
}

impl Part {
    /// Whether tables are looked at for it.
    pub fn of_tables(&self) -> bool {
        !self.one && self.chart.is_empty()
    }

    /// The fields that tell one record from another: its key, and what whole groups of rows of a
    /// table of capacities are for.
    pub fn ident(&self) -> impl Iterator<Item = &str> {
        let group =
            |(n, f): (&str, &Field)| f.kind == Type::Group && !self.key.iter().any(|k| k == n);
        let more = self
            .fields
            .0
            .iter()
            .filter(move |(n, f)| group((n, f)))
            .map(|(n, _)| &n[..]);
        self.key.iter().map(|k| &k[..]).chain(more)
    }

    /// What a record that has only the fields of `has` lacks to be known by: nobody can say what
    /// its numbers are of. Nothing where it has its name, or needs none.
    pub fn unnamed(&self, has: impl Fn(&str) -> bool) -> Vec<&str> {
        if self.one {
            return Vec::new();
        }
        let must = |k: &str| self.fields.get(k).is_some_and(|f| f.must);
        let gone = self.key.iter().map(|k| &k[..]).filter(|k| !has(k));
        let gone: Vec<&str> = gone.collect();
        let whole = gone.len() == self.key.len();
        match gone.iter().any(|k| must(k)) {
            true => gone.into_iter().filter(|k| must(k)).collect(),
            false if whole => gone,
            false => Vec::new(),
        }
    }

    /// The field that is the name of a model, when records are told by it.
    pub fn named(&self) -> Option<&str> {
        let is = |k: &&str| {
            self.fields
                .get(k)
                .is_some_and(|f| matches!(f.kind, Type::Model | Type::Text))
        };
        self.key
            .iter()
            .map(|k| &k[..])
            .filter(|k| *k == "model")
            .find(is)
    }
}

impl From<PartFile> for Part {
    fn from(p: PartFile) -> Part {
        Part {
            hint: p.hint,
            need: false,
            key: p.key,
            alias: p.alias,
            metal: p.metal,
            title: any_of(p.title),
            not: any_of(p.not),
            one: p.one,
            matrix: p.matrix,
            chart: Words::read(
                &Some(p.chart)
                    .filter(|c| !c.is_empty())
                    .into_iter()
                    .collect::<Vec<_>>(),
            ),
            fields: p.fields,
        }
    }
}

/// A curve that a document may only draw: where the program cannot read it, a person is told of it.
#[derive(Clone, Debug, Deserialize)]
#[serde(from = "CurveFile")]
pub struct Curve {
    pub hint: String,
    /// The part its points are kept in.
    pub part: String,
    pub words: Words,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CurveFile {
    hint: String,
    part: String,
    words: Vec<String>,
}

impl From<CurveFile> for Curve {
    fn from(c: CurveFile) -> Curve {
        Curve {
            hint: c.hint,
            part: c.part,
            words: Words::read(&c.words),
        }
    }
}

/// What a kind of documents gives.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KindSpec {
    pub hint: String,
    pub parts: Named<Part>,
    #[serde(default)]
    pub curves: Named<Curve>,
}

/// A quantity: the unit its values are kept in, and the units it is printed in.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Quantity {
    pub unit: String,
    /// The decimals a converted value is kept with.
    pub places: u32,
    /// It is printed without a unit as often as with one.
    #[serde(default)]
    pub bare: bool,
    #[serde(rename = "as")]
    units: BTreeMap<String, f64>,
}

impl Quantity {
    /// How many of its unit one `unit`, as it is printed, is.
    pub fn factor(&self, unit: &str) -> Option<f64> {
        let key = unit_key(unit);
        self.units.get(&key).copied()
    }

    /// The factors of all the units it is printed in.
    pub fn factors(&self) -> impl Iterator<Item = f64> + '_ {
        self.units.values().copied()
    }
}

/// The data.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Data {
    #[allow(dead_code)]
    note: String,
    pub quantities: BTreeMap<String, Quantity>,
    pub checks: Checks,
    pub kinds: Named<KindSpec>,
}

/// What the numbers of a pack are compared with.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Checks {
    /// The outside diameters of refrigerant tubes.
    pub tube_mm: Vec<f64>,
    /// The cooling of an outdoor unit for each horse power of its name.
    pub kw_per_hp: f64,
    /// The capacity index of a kilowatt.
    pub index_per_kw: f64,
    /// How far from these a number may be, a part of it.
    pub near: f64,
}

/// `data/mep/vendor_required.json`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Required {
    #[allow(dead_code)]
    note: String,
    kinds: BTreeMap<String, RequiredKind>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RequiredKind {
    parts: BTreeMap<String, Vec<String>>,
}

/// Marks what cannot be done without.
fn require(data: &mut Data, text: &str) -> Result<(), String> {
    let file: Required = serde_json::from_str(text).map_err(|e| e.to_string())?;
    fn get<'a, T>(all: &'a mut Named<T>, name: &str) -> Result<&'a mut T, String> {
        let own = all.0.iter_mut().find(|(n, _)| n == name);
        own.map(|(_, v)| v)
            .ok_or(format!("vendor_required.json: no {name}"))
    }
    for (kind, of) in file.kinds {
        let spec = get(&mut data.kinds, &kind)?;
        for (part, fields) in of.parts {
            let part = get(&mut spec.parts, &part)?;
            part.need = true;
            for f in fields {
                get(&mut part.fields, &f)?.need = true;
            }
        }
    }
    Ok(())
}

fn read(text: &str) -> Result<Data, String> {
    let mut data: Data = serde_json::from_str(text).map_err(|e| e.to_string())?;
    // The units as they are compared.
    for q in data.quantities.values_mut() {
        q.units = q.units.iter().map(|(u, f)| (unit_key(u), *f)).collect();
    }
    for kind in Kind::ALL {
        let spec = data.kinds.get(kind.as_str()).ok_or(format!("no {kind}"))?;
        for (curve, c) in spec.curves.iter() {
            spec.parts
                .get(&c.part)
                .ok_or(format!("{kind}: the curve {curve} has no part"))?;
        }
        for (part, p) in spec.parts.iter() {
            let at = format!("{kind}/{part}");
            for name in &p.key {
                p.fields
                    .get(name)
                    .ok_or(format!("{at}: the key {name} is no field"))?;
            }
            for (name, f) in p.fields.iter() {
                if let Some(q) = f.of.as_ref().filter(|q| !data.quantities.contains_key(*q)) {
                    return Err(format!("{at}/{name}: no quantity {q}"));
                }
                if let Some(l) = f.like.as_ref().filter(|l| p.fields.get(l).is_none()) {
                    return Err(format!("{at}/{name}: like no field {l}"));
                }
                if f.range.is_some_and(|[a, b]| a >= b) {
                    return Err(format!("{at}/{name}: bounds"));
                }
                if (f.kind == Type::Choice) == f.choices.is_empty() {
                    return Err(format!("{at}/{name}: a choice has its words"));
                }
            }
        }
    }
    if data.kinds.0.len() != Kind::ALL.len() {
        return Err("a kind the program does not know".to_string());
    }
    Ok(data)
}

/// `data/mep/vendor_kinds.json`.
pub fn data() -> &'static Data {
    static D: OnceLock<Data> = OnceLock::new();
    D.get_or_init(|| {
        let mut data = read(include_str!("../../data/mep/vendor_kinds.json"))
            .unwrap_or_else(|e| panic!("data/mep/vendor_kinds.json: {e}"));
        require(
            &mut data,
            include_str!("../../data/mep/vendor_required.json"),
        )
        .unwrap_or_else(|e| panic!("data/mep/{e}"));
        data
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_data_holds_together() {
        let d = data();
        assert_eq!(d.kinds.0.len(), 10);
        for kind in Kind::ALL {
            assert!(!kind.spec().hint.is_empty());
            assert!(
                kind.spec().parts.iter().any(|(_, p)| p.need),
                "{kind}: nothing is needed"
            );
            for (part, p) in kind.spec().parts.iter() {
                let musts = p.fields.iter().any(|(_, f)| f.must);
                assert!(musts, "{kind}/{part}: a record of nothing");
                assert!(p.one || !p.key.is_empty(), "{kind}/{part}");
            }
        }
        assert!(read("{}").is_err());
    }

    #[test]
    fn a_field_is_known_by_its_words() {
        let items = Kind::VrfOutdoor.spec().parts.get("items").unwrap();
        let named = |field: &str, text: &str| items.fields.get(field).unwrap().named(text);
        assert!(named("cooling_kw", "cooling capacity kw").is_some());
        assert!(named("cooling_kw", "cooling power input kw").is_none());
        assert!(named("cooling_input_kw", "cooling power input kw").is_some());
        assert!(named("gas_low_mm", "pipe connections low pressure gas pipe mm").is_some());
        assert!(named("gas_mm", "pipe connections low pressure gas pipe mm").is_none());
        // A short word is a whole one, and one with a dollar all of the text.
        assert_eq!(find("watch the tc of it", "tc"), Some(10));
        assert_eq!(find("watch it", "tc"), None);
        assert_eq!(find("g1 to g3", "g1$"), None);
        assert_eq!(find("g1", "g1$"), Some(0));
        // A long word is known where a narrow column has broken it.
        let ratio = Kind::VrfOutdoor
            .spec()
            .parts
            .get("cooling")
            .unwrap()
            .fields
            .get("cr_pct")
            .unwrap();
        assert!(ratio.named("combinatio n (%) (capacity index)").is_some());
    }

    #[test]
    fn units_are_known_as_they_are_printed() {
        let of = |q: &str, unit: &str| data().quantities[q].factor(unit);
        assert_eq!(of("kw", "kW"), Some(1.0));
        assert_eq!(of("kw", "W"), Some(0.001));
        assert_eq!(of("m3h", "m\u{b3}/h"), Some(1.0));
        assert_eq!(of("db", "dB (A)"), Some(1.0));
        assert_eq!(of("c", "\u{b0}C(DB)"), Some(1.0));
        assert_eq!(of("kw", "mm"), None);
    }
}
