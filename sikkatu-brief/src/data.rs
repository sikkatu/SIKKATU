// SPDX-License-Identifier: AGPL-3.0-or-later
//! The data the brief is read with, compiled in: the kinds of rooms
//! (`data/room_kinds.json`), the names of rooms (`data/room_names.json`) and the
//! defaults of the brief (`data/defaults/brief.json`). A file that does not fit its
//! type fails the first test that touches it, not a user's call.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::Deserialize;
use serde_json::Value;
use sikkatu_model::RoomKind;

/// The areas of a kind, m².
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Areas {
    pub min: f64,
    pub target: f64,
    pub max: f64,
}

/// One kind of room.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KindData {
    pub name_ru: String,
    pub name_en: String,
    #[serde(rename = "name_zh-CN")]
    pub name_zh_cn: String,
    pub name_th: String,
    #[serde(rename = "name_es-MX")]
    pub name_es_mx: String,
    pub habitable: bool,
    pub wet: bool,
    pub needs_daylight: bool,
    pub area_m2: Areas,
    pub min_width_mm: i64,
    pub door_width_mm: Option<i64>,
}

impl KindData {
    /// The name in the language `l` (PR 3.17).
    pub fn name(&self, l: sikkatu_model::Lang) -> &str {
        match l {
            sikkatu_model::Lang::Ru => &self.name_ru,
            sikkatu_model::Lang::En => &self.name_en,
            sikkatu_model::Lang::ZhCn => &self.name_zh_cn,
            sikkatu_model::Lang::Th => &self.name_th,
            sikkatu_model::Lang::EsMx => &self.name_es_mx,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct KindsFile {
    #[allow(dead_code)]
    note: String,
    kinds: BTreeMap<String, KindData>,
}

/// The name of a kind as `data/room_kinds.json` keys it (`bedroom`).
pub fn kind_key(kind: RoomKind) -> String {
    serde_json::to_value(kind)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default()
}

/// The data of `kind`.
pub fn kind(kind: RoomKind) -> &'static KindData {
    static K: OnceLock<BTreeMap<String, KindData>> = OnceLock::new();
    let all = K.get_or_init(|| {
        let f: KindsFile = serde_json::from_str(include_str!("../../data/room_kinds.json"))
            .expect("data/room_kinds.json: note and kinds");
        f.kinds
    });
    all.get(&kind_key(kind))
        .unwrap_or_else(|| panic!("data/room_kinds.json has no {}", kind_key(kind)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NamesFile {
    #[allow(dead_code)]
    note: String,
    stems: Vec<(String, RoomKind)>,
    compounds: Vec<(String, String, RoomKind, String)>,
}

/// The names of rooms: stems and compounds (two stems, the kind, the name of the room).
pub struct Names {
    /// Longest stem first.
    pub stems: Vec<(String, RoomKind)>,
    pub compounds: Vec<(String, String, RoomKind, String)>,
}

/// The table of `data/room_names.json`.
pub fn names() -> &'static Names {
    static N: OnceLock<Names> = OnceLock::new();
    N.get_or_init(|| {
        let f: NamesFile = serde_json::from_str(include_str!("../../data/room_names.json"))
            .expect("data/room_names.json: note, stems and compounds");
        let mut stems = f.stems;
        stems.sort_by(|a, b| {
            b.0.chars()
                .count()
                .cmp(&a.0.chars().count())
                .then(a.0.cmp(&b.0))
        });
        Names {
            stems,
            compounds: f.compounds,
        }
    })
}

/// A word in the form the names are matched in: lowercase, Cyrillic yo (U+0451) as ye
/// (U+0435).
pub fn fold(word: &str) -> String {
    word.to_lowercase().replace('\u{0451}', "\u{0435}")
}

/// The kind a word names, if the table knows it.
pub fn kind_of_word(word: &str) -> Option<RoomKind> {
    room_of_word(word).map(|(k, _)| k)
}

/// Whether `c` is a letter of a script written without spaces between words (Chinese,
/// Japanese kana, Thai): a stem in such a script may stand anywhere in a word.
pub fn unspaced(c: char) -> bool {
    matches!(c,
        '\u{0e00}'..='\u{0e7f}'   // Thai
        | '\u{3040}'..='\u{30ff}' // kana
        | '\u{3400}'..='\u{4dbf}' // CJK extension A
        | '\u{4e00}'..='\u{9fff}' // CJK unified ideographs
        | '\u{f900}'..='\u{faff}' // CJK compatibility ideographs
    )
}

/// The kind a word names and, for a compound (a kitchen-living room), the name of the room.
/// A word starts with its stem; a stem in Chinese or Thai, which put no spaces between
/// words, may stand anywhere in it (`主卧室`, `ห้องนอนใหญ่`). The longest stem wins.
pub fn room_of_word(word: &str) -> Option<(RoomKind, Option<&'static str>)> {
    let w = fold(word);
    let n = names();
    if let Some((first, second)) = w.split_once('-') {
        for (a, b, k, name) in &n.compounds {
            if first.starts_with(a.as_str()) && second.starts_with(b.as_str()) {
                return Some((*k, Some(name.as_str())));
            }
        }
    }
    n.stems
        .iter()
        .find(|(stem, _)| {
            if stem.chars().any(unspaced) {
                w.contains(stem.as_str())
            } else {
                w.starts_with(stem.as_str())
            }
        })
        .map(|(_, k)| (*k, None))
}

/// A question of `brief.missing`: its text, the choices and the one taken by default.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuestionData {
    pub text: String,
    pub options: Vec<OptionData>,
    pub default: usize,
}

#[derive(Clone, Debug, Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct OptionData {
    pub label: String,
    pub value: Value,
}

/// The defaults of the brief.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Defaults {
    #[allow(dead_code)]
    note: String,
    pub setback_mm: i64,
    /// By country, two lower case letters (PR 5.7).
    pub setback_by_country: BTreeMap<String, i64>,
    pub bedrooms_per_bathroom: u32,
    pub area_band: Band,
    /// The band of an area named as "not less than" (PR 3.12).
    pub area_at_least: Band,
    /// The band of an area named as "not more than" (PR 3.12).
    pub area_at_most: Band,
    pub questions_per_round: usize,
}

/// The texts of the defaults of the brief (`data/texts_<lang>.json`, object
/// `brief_defaults`): the assumptions, the names of the fields, the questions.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DefaultsTexts {
    pub texts: Texts,
    pub labels: BTreeMap<String, String>,
    pub questions: BTreeMap<String, QuestionData>,
}

/// The texts of the assumptions the brief makes by itself.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Texts {
    /// `{mm}`.
    pub setback: String,
    /// That of the country of the plot: `{mm}`, `{country}`, the name of one of `countries`.
    pub setback_country: String,
    pub countries: BTreeMap<String, String>,
    /// `{n}`, `{per}`.
    pub bathrooms: String,
    /// The reason of the area of a bathroom added by default.
    pub bathrooms_reason: String,
}

impl DefaultsTexts {
    /// The label of a field of `brief.missing`.
    pub fn label(&self, field: &str) -> String {
        self.labels
            .get(field)
            .cloned()
            .unwrap_or_else(|| field.to_string())
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Band {
    pub min: f64,
    pub max: f64,
}

/// The texts of the defaults in the language of the call (PR 3.17).
pub fn defaults_texts() -> &'static DefaultsTexts {
    static T: sikkatu_model::lang::ByLang<DefaultsTexts> = sikkatu_model::lang::ByLang::new();
    sikkatu_model::lang::object(sikkatu_model::lang::TextFile::Texts, "brief_defaults", &T)
}

/// `data/defaults/brief.json`.
pub fn defaults() -> &'static Defaults {
    static D: OnceLock<Defaults> = OnceLock::new();
    D.get_or_init(|| {
        serde_json::from_str(include_str!("../../data/defaults/brief.json"))
            .expect("data/defaults/brief.json fits Defaults")
    })
}

/// Where a country of `data/countries/` lies, a rectangle in degrees; the rest of its file
/// is not the business of the brief (PR 5.7).
#[derive(Clone, Debug, Deserialize)]
pub struct Land {
    pub country: String,
    bounds: Bounds,
}

#[derive(Clone, Copy, Debug, Deserialize)]
struct Bounds {
    lat: [f64; 2],
    lon: [f64; 2],
}

impl Land {
    pub fn holds(&self, lat: f64, lon: f64) -> bool {
        let (a, b) = (self.bounds.lat, self.bounds.lon);
        (a[0]..=a[1]).contains(&lat) && (b[0]..=b[1]).contains(&lon)
    }
}

/// The countries of `data/countries/`.
pub fn lands() -> &'static [Land] {
    static L: OnceLock<Vec<Land>> = OnceLock::new();
    L.get_or_init(|| {
        let files = [
            include_str!("../../data/countries/ru.json"),
            include_str!("../../data/countries/th.json"),
        ];
        let read = |t: &&str| serde_json::from_str(t).expect("data/countries/ fits Land");
        files.iter().map(read).collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [RoomKind; 15] = [
        RoomKind::Living,
        RoomKind::Dining,
        RoomKind::Kitchen,
        RoomKind::Bedroom,
        RoomKind::Bathroom,
        RoomKind::Toilet,
        RoomKind::Hall,
        RoomKind::Corridor,
        RoomKind::Stair,
        RoomKind::Terrace,
        RoomKind::Carport,
        RoomKind::Storage,
        RoomKind::Utility,
        RoomKind::Office,
        RoomKind::Other,
    ];

    #[test]
    fn every_kind_has_its_data_in_order() {
        for k in ALL {
            let d = kind(k);
            let a = d.area_m2;
            assert!(
                0.0 < a.min && a.min <= a.target && a.target <= a.max,
                "{k:?}"
            );
            assert!(d.min_width_mm > 0, "{k:?}");
            assert_eq!(d.habitable, k.habitable(), "{k:?}");
        }
        let d = defaults();
        assert!(d.setback_mm > 0 && d.bedrooms_per_bathroom > 0);
        for (code, mm) in &d.setback_by_country {
            assert!(*mm > 0 && defaults_texts().texts.countries.contains_key(code));
            assert!(lands().iter().any(|l| l.country == *code));
        }
        assert!(d.area_band.min < 1.0 && d.area_band.max > 1.0);
        assert!(d.area_at_least.min == 1.0 && d.area_at_least.max > 1.0);
        assert!(d.area_at_most.min < 1.0 && d.area_at_most.max == 1.0);
        for (field, q) in &defaults_texts().questions {
            assert!((2..=4).contains(&q.options.len()), "{field}");
            assert!(q.default < q.options.len(), "{field}");
        }
    }

    #[test]
    fn words_name_kinds() {
        // The cases are in a file of their own: the sources stay English.
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../tests/briefs/words.json");
        let text = std::fs::read_to_string(path).unwrap();
        let cases: Vec<(String, Option<RoomKind>)> = serde_json::from_str(&text).unwrap();
        assert!(cases.len() >= 10);
        for (w, k) in cases {
            assert_eq!(kind_of_word(&w), k, "{w}");
        }
    }
}
