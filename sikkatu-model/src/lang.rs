// SPDX-License-Identifier: AGPL-3.0-or-later
//! The languages of the user (PR 3.17): Russian, English, Chinese (simplified), Thai and
//! Spanish (Mexico). A project keeps its language in `brief.lang`, taken from the first
//! words of the user; every text the program shows is in that language.
//!
//! The language of the texts of a call is the language of this thread while the call
//! runs: the entrance sets it from the project ([`with`]) and every text read below it
//! ([`texts`], the findings, the numbers) follows. Nothing else runs on other threads
//! that writes a text, so a call needs no argument for it. A language without its texts
//! yet reads the English ones ([`Lang::texts`]).

use std::cell::Cell;
use std::sync::OnceLock;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A language of the user.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
pub enum Lang {
    #[serde(rename = "ru")]
    Ru,
    #[serde(rename = "en")]
    En,
    #[serde(rename = "zh-CN")]
    ZhCn,
    #[serde(rename = "th")]
    Th,
    #[serde(rename = "es-MX")]
    EsMx,
}

impl Lang {
    /// Every language, in the order of the files.
    pub const ALL: [Lang; 5] = [Lang::Ru, Lang::En, Lang::ZhCn, Lang::Th, Lang::EsMx];

    /// The tag of the language (BCP 47), as the files and `brief.lang` write it.
    pub fn tag(self) -> &'static str {
        match self {
            Lang::Ru => "ru",
            Lang::En => "en",
            Lang::ZhCn => "zh-CN",
            Lang::Th => "th",
            Lang::EsMx => "es-MX",
        }
    }

    /// The language of a tag.
    pub fn parse(tag: &str) -> Option<Lang> {
        Lang::ALL.into_iter().find(|l| l.tag() == tag)
    }

    fn index(self) -> usize {
        self as usize
    }

    /// The language whose texts are read for this one: each language has its own since
    /// the second part of PR 3.17. A language added later reads English until its texts
    /// are written.
    pub fn texts(self) -> Lang {
        self
    }

    /// Whether the language writes a fraction with a decimal comma (Russian); the others
    /// write a point, Mexico as well.
    pub fn decimal_comma(self) -> bool {
        self == Lang::Ru
    }

    /// The language of words by their letters: Cyrillic is Russian, Thai letters Thai,
    /// Chinese characters Chinese; words in Latin letters are Spanish when they have a
    /// letter or a sign only Spanish has among these languages (`ñ`, `¿`, an accented
    /// vowel) or more Spanish words than English ones of `data/lang_words.json`, else
    /// English.
    pub fn of(text: &str) -> Lang {
        let (mut cyr, mut thai, mut han, mut spanish_letter) = (0usize, 0usize, 0usize, false);
        for c in text.chars() {
            match c {
                '\u{0400}'..='\u{04ff}' => cyr += 1,
                '\u{0e00}'..='\u{0e7f}' => thai += 1,
                '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' => {
                    han += 1
                }
                '\u{f1}' | '\u{d1}' | '\u{bf}' | '\u{a1}' | '\u{e1}' | '\u{e9}' | '\u{ed}'
                | '\u{f3}' | '\u{fa}' | '\u{fc}' => spanish_letter = true,
                _ => {}
            }
        }
        if cyr > 0 && cyr >= thai.max(han) {
            return Lang::Ru;
        }
        if thai > 0 && thai >= han {
            return Lang::Th;
        }
        if han > 0 {
            return Lang::ZhCn;
        }
        if spanish_letter {
            return Lang::EsMx;
        }
        let words = lang_words();
        let (mut es, mut en) = (0usize, 0usize);
        for w in text
            .split(|c: char| !c.is_alphabetic())
            .filter(|w| !w.is_empty())
        {
            let w = w.to_lowercase();
            es += usize::from(words.es.contains(&w));
            en += usize::from(words.en.contains(&w));
        }
        if es > en {
            Lang::EsMx
        } else {
            Lang::En
        }
    }
}

impl std::fmt::Display for Lang {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.tag())
    }
}

#[derive(Deserialize)]
struct LangWords {
    es: Vec<String>,
    en: Vec<String>,
    request: RequestWords,
}

/// The beginnings of the words by which a user asks for another language.
#[derive(Deserialize)]
struct RequestWords {
    names: Vec<String>,
    talk: Vec<String>,
    not: Vec<String>,
}

/// Whether `text` asks the program to speak a language ("can we continue in English?"):
/// it names one of the five and talks of talking, and not of a style (PR 3.16). Whether
/// it says something of the house as well is for the reader of briefs to see.
pub fn asks_for_a_language(text: &str) -> bool {
    let t = text.to_lowercase();
    let r = &lang_words().request;
    // Thai and Chinese write words without spaces: only the words of the other scripts
    // are looked for at the beginning of a word.
    let unspaced = |c: char| is_thai(c) || is_han(c);
    let has = |v: &[String]| {
        v.iter().any(|w| {
            let anywhere = w.chars().any(unspaced);
            t.match_indices(w.as_str()).any(|(i, _)| {
                let before = t[..i].chars().next_back();
                anywhere || !before.is_some_and(|c| c.is_alphabetic() && !unspaced(c))
            })
        })
    };
    has(&r.names) && has(&r.talk) && !has(&r.not)
}

fn is_thai(c: char) -> bool {
    matches!(c, '\u{0e00}'..='\u{0e7f}')
}

fn is_han(c: char) -> bool {
    matches!(c, '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{f900}'..='\u{faff}')
}

/// Whether `text` is written in the letters of the language: Cyrillic, Chinese, Thai or
/// Latin ones. Words without letters fit every language.
pub fn in_letters_of(l: Lang, text: &str) -> bool {
    if !text.chars().any(char::is_alphabetic) {
        return true;
    }
    match (Lang::of(text), l) {
        (Lang::En | Lang::EsMx, Lang::En | Lang::EsMx) => true,
        (a, b) => a == b,
    }
}

/// The common words that tell Spanish from English (`data/lang_words.json`).
fn lang_words() -> &'static LangWords {
    static W: OnceLock<LangWords> = OnceLock::new();
    W.get_or_init(|| {
        serde_json::from_str(include_str!("../../data/lang_words.json"))
            .expect("data/lang_words.json has the words of es and en")
    })
}

thread_local! {
    static CURRENT: Cell<Lang> = const { Cell::new(Lang::Ru) };
}

/// The language of the texts on this thread: Russian unless a call set another.
pub fn current() -> Lang {
    CURRENT.with(Cell::get)
}

/// Sets the language of the texts on this thread until the [`with`] around it ends:
/// `brief.parse` sets the language its first words name.
pub fn set(l: Lang) {
    CURRENT.with(|c| c.set(l));
}

/// Runs `f` with the texts in `l`; the language before comes back after, also when `f`
/// panics.
pub fn with<R>(l: Lang, f: impl FnOnce() -> R) -> R {
    struct Back(Lang);
    impl Drop for Back {
        fn drop(&mut self) {
            set(self.0);
        }
    }
    let _back = Back(current());
    set(l);
    f()
}

/// Sets the language of the texts on this thread until the scope is dropped; the
/// language before comes back then.
#[must_use = "the language comes back when the scope is dropped"]
pub struct Scope(Lang);

impl Scope {
    pub fn enter(l: Lang) -> Scope {
        let back = Scope(current());
        set(l);
        back
    }
}

impl Drop for Scope {
    fn drop(&mut self) {
        set(self.0);
    }
}

/// The language of a project: `brief.lang`; a project of an older schema without it
/// speaks the language of the names of its rooms, and Russian without them. A function
/// of the model alone, so a replay of the journal writes the texts of each line in the
/// language the line was written in.
pub fn of_project(p: &crate::Project) -> Lang {
    if let Some(l) = p.brief.lang {
        return l;
    }
    let names: String = p.brief.program.iter().map(|r| r.name.as_str()).collect();
    if names.chars().any(char::is_alphabetic) {
        Lang::of(&names)
    } else {
        Lang::Ru
    }
}

/// The language of the user's `words` to a project: `brief.lang` once it is set; the
/// language of the words while the brief is empty (they are its first words), none yet
/// when they have no letters; else the language of the project ([`of_project`]).
pub fn for_words(p: &crate::Project, words: &str) -> Option<Lang> {
    if let Some(l) = p.brief.lang {
        return Some(l);
    }
    let empty =
        serde_json::to_value(&p.brief).ok() == serde_json::to_value(crate::Brief::default()).ok();
    if !empty {
        Some(of_project(p))
    } else if words.chars().any(char::is_alphabetic) {
        Some(Lang::of(words))
    } else {
        None
    }
}

/// A value read once for each language: the texts of a file in the current language.
pub struct ByLang<T> {
    cells: [OnceLock<T>; 5],
}

impl<T> ByLang<T> {
    pub const fn new() -> ByLang<T> {
        ByLang {
            cells: [
                OnceLock::new(),
                OnceLock::new(),
                OnceLock::new(),
                OnceLock::new(),
                OnceLock::new(),
            ],
        }
    }

    /// The value of the current language, made by `init` the first time.
    pub fn get(&self, init: impl FnOnce(Lang) -> T) -> &T {
        let l = current().texts();
        self.cells[l.index()].get_or_init(|| init(l))
    }
}

impl<T> Default for ByLang<T> {
    fn default() -> ByLang<T> {
        ByLang::new()
    }
}

/// A file of texts, one per language (`data/<name>_<lang>.json`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextFile {
    /// `messages_*.json`: findings, calls, reasons, the command line, the dialogue.
    Messages,
    /// `brief_summary_*.json`: the summary of the brief.
    Summary,
    /// `plan_texts_*.json`: the texts of plans and their sheet.
    Plan,
    /// `texts_*.json`: the texts of the other data files (the check of the brief, the
    /// sketch, the defaults of the brief, the house program, what is not checked).
    Texts,
}

impl TextFile {
    /// Every file of texts.
    pub const ALL: [TextFile; 4] = [
        TextFile::Messages,
        TextFile::Summary,
        TextFile::Plan,
        TextFile::Texts,
    ];

    /// The name of the file without its language: `messages`.
    pub fn stem(self) -> &'static str {
        match self {
            TextFile::Messages => "messages",
            TextFile::Summary => "brief_summary",
            TextFile::Plan => "plan_texts",
            TextFile::Texts => "texts",
        }
    }

    /// The JSON of the file in language `l` (its texts language).
    pub fn source(self, l: Lang) -> &'static str {
        match (self, l.texts()) {
            (TextFile::Messages, Lang::Ru) => include_str!("../../data/messages_ru.json"),
            (TextFile::Messages, Lang::En) => include_str!("../../data/messages_en.json"),
            (TextFile::Messages, Lang::ZhCn) => include_str!("../../data/messages_zh-CN.json"),
            (TextFile::Messages, Lang::Th) => include_str!("../../data/messages_th.json"),
            (TextFile::Messages, Lang::EsMx) => include_str!("../../data/messages_es-MX.json"),
            (TextFile::Summary, Lang::Ru) => include_str!("../../data/brief_summary_ru.json"),
            (TextFile::Summary, Lang::En) => include_str!("../../data/brief_summary_en.json"),
            (TextFile::Summary, Lang::ZhCn) => {
                include_str!("../../data/brief_summary_zh-CN.json")
            }
            (TextFile::Summary, Lang::Th) => include_str!("../../data/brief_summary_th.json"),
            (TextFile::Summary, Lang::EsMx) => {
                include_str!("../../data/brief_summary_es-MX.json")
            }
            (TextFile::Plan, Lang::Ru) => include_str!("../../data/plan_texts_ru.json"),
            (TextFile::Plan, Lang::En) => include_str!("../../data/plan_texts_en.json"),
            (TextFile::Plan, Lang::ZhCn) => include_str!("../../data/plan_texts_zh-CN.json"),
            (TextFile::Plan, Lang::Th) => include_str!("../../data/plan_texts_th.json"),
            (TextFile::Plan, Lang::EsMx) => include_str!("../../data/plan_texts_es-MX.json"),
            (TextFile::Texts, Lang::Ru) => include_str!("../../data/texts_ru.json"),
            (TextFile::Texts, Lang::En) => include_str!("../../data/texts_en.json"),
            (TextFile::Texts, Lang::ZhCn) => include_str!("../../data/texts_zh-CN.json"),
            (TextFile::Texts, Lang::Th) => include_str!("../../data/texts_th.json"),
            (TextFile::Texts, Lang::EsMx) => include_str!("../../data/texts_es-MX.json"),
        }
    }

    /// The file parsed, in the current language.
    pub fn value(self) -> &'static serde_json::Value {
        static FILES: [ByLang<serde_json::Value>; 4] =
            [ByLang::new(), ByLang::new(), ByLang::new(), ByLang::new()];
        FILES[self as usize].get(|l| {
            serde_json::from_str(self.source(l))
                .unwrap_or_else(|e| panic!("data/{}_{}.json: {e}", self.stem(), l.tag()))
        })
    }
}

/// The object `name` of a file of texts in the current language, parsed as `T`, read
/// once per language: `texts::<Texts>(TextFile::Texts, "sketch", &CELL)`.
pub fn object<T: serde::de::DeserializeOwned>(
    file: TextFile,
    name: &str,
    cell: &'static ByLang<T>,
) -> &'static T {
    cell.get(|l| {
        let v = serde_json::from_str::<serde_json::Value>(file.source(l))
            .unwrap_or_else(|e| panic!("data/{}_{}.json: {e}", file.stem(), l.tag()));
        let part = if name.is_empty() { v } else { v[name].clone() };
        serde_json::from_value(part)
            .unwrap_or_else(|e| panic!("data/{}_{}.json, {name}: {e}", file.stem(), l.tag()))
    })
}

/// The word of a unit (`mm`, `m`, `m2`) in the current language (`texts_*.json`, object
/// `units`); the key itself when the file has none.
pub fn unit(key: &str) -> &'static str {
    static U: ByLang<std::collections::BTreeMap<String, String>> = ByLang::new();
    object(TextFile::Texts, "units", &U)
        .get(key)
        .map_or_else(|| unit_key(key), String::as_str)
}

/// The mark between the items of a list in the current language (`texts_*.json`,
/// `list_separator`): a comma and a space, and `、` in Chinese (PR 3.17).
pub fn list_sep() -> &'static str {
    static S: ByLang<String> = ByLang::new();
    object(TextFile::Texts, "list_separator", &S)
}

fn unit_key(key: &str) -> &'static str {
    match key {
        "mm" => "mm",
        "m" => "m",
        "m2" => "m\u{b2}",
        _ => "",
    }
}

/// A number as the texts of the current language write it: tenths at most, a decimal
/// comma in Russian and a point in the others, no separator of thousands.
pub fn num(x: f64) -> String {
    let r = (x * 10.0).round() / 10.0;
    let s = if r.fract() == 0.0 {
        format!("{}", r as i64)
    } else {
        format!("{r:.1}")
    };
    if current().decimal_comma() {
        s.replace('.', ",")
    } else {
        s
    }
}

/// A sum of money (PR 3.17): a whole sum from 10 000 up in groups of three digits, parted
/// by a narrow no-break space in Russian and by a comma in the other languages, as each
/// writes money; any other sum as [`num`] writes it.
pub fn money(x: f64) -> String {
    let whole = x.round();
    if (x - whole).abs() > 1e-9 || !(10_000.0..1e15).contains(&whole.abs()) {
        return num(x);
    }
    let digits = format!("{}", whole.abs() as i64);
    let sep = if current() == Lang::Ru {
        '\u{202f}'
    } else {
        ','
    };
    let mut out = String::new();
    for (i, d) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(sep);
        }
        out.push(d);
    }
    if whole < 0.0 {
        out.insert(0, '-');
    }
    out
}

/// Hundredths as [`num`] writes tenths.
pub fn num2(x: f64) -> String {
    let s = format!("{:.2}", (x * 100.0).round() / 100.0);
    if current().decimal_comma() {
        s.replace('.', ",")
    } else {
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_language_of_words_is_told_by_their_letters() {
        for (text, want) in [
            ("\u{414}\u{43e}\u{43c} 150 \u{43c}\u{b2}, \u{442}\u{440}\u{438} \u{441}\u{43f}\u{430}\u{43b}\u{44c}\u{43d}\u{438}", Lang::Ru),
            ("A house of 150 m2 with three bedrooms", Lang::En),
            ("\u{6211}\u{4eec}\u{60f3}\u{8981}\u{4e09}\u{95f4}\u{5367}\u{5ba4}", Lang::ZhCn),
            ("\u{e1a}\u{e49}\u{e32}\u{e19} 3 \u{e2b}\u{e49}\u{e2d}\u{e07}\u{e19}\u{e2d}\u{e19}", Lang::Th),
            ("Casa de 150 m2 con tres rec\u{e1}maras", Lang::EsMx),
            ("Una casa con tres recamaras y dos banos", Lang::EsMx),
            ("ok", Lang::En),
        ] {
            assert_eq!(Lang::of(text), want, "{text}");
        }
        for l in Lang::ALL {
            assert_eq!(Lang::parse(l.tag()), Some(l));
            assert_eq!(serde_json::to_value(l).unwrap(), l.tag());
        }
    }

    #[test]
    fn a_call_reads_its_texts_in_its_language_and_gives_the_language_back() {
        assert_eq!(current(), Lang::Ru);
        assert_eq!(num(2.25), "2,3");
        // Money in groups of three digits from 10 000 up (PR 3.17).
        assert_eq!(money(5_000_000.0), "5\u{202f}000\u{202f}000");
        assert_eq!(money(2500.0), "2500");
        assert_eq!(money(12_500.5), "12500,5");
        // Items of a list: a comma in most languages, an enumeration comma in Chinese.
        assert_eq!(list_sep(), ", ");
        with(Lang::ZhCn, || assert_eq!(list_sep(), "\u{3001}"));
        with(Lang::EsMx, || {
            assert_eq!(num(2.25), "2.3");
            assert_eq!(num2(0.125), "0.13");
            assert_eq!(money(5_000_000.0), "5,000,000");
            assert_eq!(money(150_000.0), "150,000");
            with(Lang::Ru, || assert_eq!(num(14.0), "14"));
            assert_eq!(current(), Lang::EsMx);
        });
        assert_eq!(current(), Lang::Ru);
        let r = std::panic::catch_unwind(|| with(Lang::Th, || panic!("in a call")));
        assert!(r.is_err());
        assert_eq!(current(), Lang::Ru);
    }

    /// Every file of texts of another language has the keys of the Russian one, the same
    /// placeholders in each text, the same values that are not texts and no Cyrillic
    /// letter; the note of a file is its own (PR 3.17). A word the program reads back,
    /// the same in Russian and English and without a space (`N`, `bedroom`, `?`), is the
    /// same in every language; a Russian text with a word in it is written in Chinese
    /// characters in the Chinese file and in Thai letters in the Thai one. The letters of the
    /// marks of parts are those the drawings of the country have: Latin ones there too.
    #[test]
    fn the_texts_of_every_language_match_the_russian_ones() {
        use serde_json::Value;
        fn holes(s: &str) -> std::collections::BTreeSet<&str> {
            s.split('{')
                .skip(1)
                .filter_map(|rest| rest.split_once('}').map(|(name, _)| name))
                .filter(|name| {
                    name.starts_with(|c: char| c.is_ascii_lowercase() || c == '_')
                        && name
                            .chars()
                            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
                })
                .collect()
        }
        fn cyrillic(c: char) -> bool {
            ('\u{400}'..='\u{52f}').contains(&c)
        }
        // A word of the program: printable ASCII without a space.
        fn machine(s: &str) -> bool {
            !s.is_empty() && s.chars().all(|c| c.is_ascii_graphic())
        }
        // Marks and units are written in Latin letters elsewhere too: `kW`, `mm`.
        fn sign(path: &str) -> bool {
            let signs = [
                "/marks/",
                "/vendor/units/",
                "/terrace/marks/",
                "/arch/marks/",
                "/arch/told/mm",
            ];
            signs.iter().any(|own| path.starts_with(own))
        }
        // A Russian text with a word of two letters or more in it.
        fn has_words(s: &str) -> bool {
            let c: Vec<char> = s.chars().collect();
            c.windows(2).any(|w| cyrillic(w[0]) && cyrillic(w[1]))
        }
        fn own_script(l: Lang, s: &str) -> bool {
            match l {
                Lang::ZhCn => s.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c)),
                Lang::Th => s.chars().any(|c| ('\u{e00}'..='\u{e7f}').contains(&c)),
                _ => true,
            }
        }
        struct Files<'a> {
            ru: &'a Value,
            en: &'a Value,
            other: &'a Value,
        }
        fn walk(f: Files<'_>, l: Lang, path: &str, out: &mut Vec<String>) {
            match (f.ru, f.other) {
                (Value::Object(a), Value::Object(b)) => {
                    for (k, v) in a.iter().filter(|(k, _)| *k != "note") {
                        match b.get(k) {
                            Some(w) => {
                                let next = Files {
                                    ru: v,
                                    en: &f.en[k],
                                    other: w,
                                };
                                walk(next, l, &format!("{path}/{k}"), out)
                            }
                            None => out.push(format!("{path}/{k}: missing")),
                        }
                    }
                    for k in b.keys().filter(|k| *k != "note" && !a.contains_key(*k)) {
                        out.push(format!("{path}/{k}: not in the Russian file"));
                    }
                }
                (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
                    for (i, (v, w)) in a.iter().zip(b).enumerate() {
                        let next = Files {
                            ru: v,
                            en: &f.en[i],
                            other: w,
                        };
                        walk(next, l, &format!("{path}[{i}]"), out);
                    }
                }
                (Value::String(a), Value::String(b)) => {
                    if holes(a) != holes(b) {
                        out.push(format!(
                            "{path}: placeholders {:?} / {:?}",
                            holes(a),
                            holes(b)
                        ));
                    }
                    if b.chars().any(cyrillic) {
                        out.push(format!("{path}: Cyrillic"));
                    }
                    if f.en.as_str() == Some(a.as_str()) && machine(a) && a != b {
                        out.push(format!(
                            "{path}: the word {a:?} of the program became {b:?}"
                        ));
                    }
                    if has_words(a) && !own_script(l, b) && !sign(path) {
                        out.push(format!("{path}: not written in {}", l.tag()));
                    }
                }
                (a, b) if a == b => {}
                _ => out.push(format!("{path}: differs")),
            }
        }
        let mut checked = 0;
        for file in TextFile::ALL {
            let ru: Value = serde_json::from_str(file.source(Lang::Ru)).unwrap();
            let en: Value = serde_json::from_str(file.source(Lang::En)).unwrap();
            for l in Lang::ALL
                .into_iter()
                .filter(|l| *l != Lang::Ru && l.texts() == *l)
            {
                let other: Value = serde_json::from_str(file.source(l)).unwrap();
                let mut out = Vec::new();
                let files = Files {
                    ru: &ru,
                    en: &en,
                    other: &other,
                };
                walk(files, l, "", &mut out);
                assert!(
                    out.is_empty(),
                    "data/{}_{}.json: {out:#?}",
                    file.stem(),
                    l.tag()
                );
                checked += 1;
            }
        }
        // Every language reads its own texts since the second part of PR 3.17.
        assert_eq!(checked, TextFile::ALL.len() * (Lang::ALL.len() - 1));
        // The check sees what it looks for.
        assert_eq!(holes("{n} of {total} m, {x y}").len(), 2);
        assert!(machine("bedroom") && machine("?") && !machine("a room") && !machine(""));
        assert!(has_words("\u{43c}\u{43c}") && !has_words("\u{410}") && !has_words("{n} m"));
        assert!(own_script(Lang::ZhCn, "\u{623f}\u{95f4} {n}") && !own_script(Lang::ZhCn, "room"));
        assert!(
            own_script(Lang::Th, "\u{e2b}\u{e49}\u{e2d}\u{e07}") && !own_script(Lang::Th, "room")
        );
    }
}
