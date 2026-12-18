// SPDX-License-Identifier: AGPL-3.0-or-later
//! The statements of one reply become facts of `brief` and `site`: the program
//! normalizer. Rust, not the model, decides here:
//!
//! * two different values of one field in one reply are `brief-conflict`: nothing is
//!   applied; a later reply replaces what an earlier one said (the user changed their
//!   mind), and a statement of the user always replaces a default or an assumption;
//! * a reply changes only what it names (PR 3.12). Groups of rooms with `count` restate
//!   how many rooms of their kind there are: the rooms of that kind keep their ids and
//!   everything said of them before, a room of the storey or the name of a group going
//!   on as one of its rooms first; extra ones go, missing ones are added. A group without
//!   `count` lays what it says on rooms of its kind already there: those of its name, else
//!   of its storey, else all of them (one is added when there are none). A room without a
//!   stated area takes the areas of its kind (`data/room_kinds.json`, source `default`); a
//!   stated area is the target and a band of `data/defaults/brief.json` gives min and max
//!   ("not less than" keeps it as the least, "not more than" as the most);
//! * a refusal (`refused_rooms`, `refused_features`) takes away every room or wish of its
//!   kind and keeps it out until the user names it again; refusing and naming one kind in
//!   one reply is `brief-conflict`;
//! * bathrooms the user has not named are one per two bedrooms, at least one, each an
//!   assumption; the setbacks the user has not named are the default of the plot; both
//!   are listed in `brief.assumptions` with `impact: high` until the user names them;
//! * rooms the user did not name get the name of their kind, numbered when there are
//!   several (`Bedroom 1`, `Bedroom 2`), in the language of the brief: that of the text
//!   only while the brief has no rooms yet.

use std::collections::BTreeMap;
use std::num::NonZeroU64;

use serde::Serialize;
use serde_json::{json, Value};
use sikkatu_model::{
    Adjacency, AdjacencyRule, AnyLevel, AreaRange, AsId, Assumption, Budget, Deg, Fact, Footprint,
    FootprintShape, Glazing, Impact, Mm, ProgramLevel, ProgramRoom, Project, Real, RoofWish,
    RoomKind, SchemaVersion, Source, SpcId, Xy, SCHEMA_VERSION,
};

use crate::data::{defaults, fold, kind, kind_key};
use crate::facts::{AreaBound, BriefFacts, RoomSaid, Said};

/// The language names are given in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Ru,
    En,
}

impl Lang {
    /// Russian when the text has a Cyrillic letter, English otherwise.
    pub fn of(text: &str) -> Lang {
        if text.chars().any(|c| ('\u{0400}'..='\u{04ff}').contains(&c)) {
            Lang::Ru
        } else {
            Lang::En
        }
    }
}

/// What a reply changed.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Applied {
    /// The fields of `brief` and `site` that changed (`brief.program`, `site.boundary`).
    pub facts_added: Vec<String>,
    /// The assumptions this reply added or changed.
    pub assumptions: Vec<Value>,
    /// Statements that could not be placed, in words (a link to a room not in the program).
    pub not_placed: Vec<String>,
}

/// Two different values of one field in one reply: the field and the values with their
/// words, for the message of `brief-conflict`.
#[derive(Clone, Debug, PartialEq)]
pub struct Conflict {
    pub field: &'static str,
    pub detail: String,
}

fn user(op: u64, quote: &str) -> Source {
    Source::User {
        op: NonZeroU64::new(op).expect("journal lines start at 1"),
        quote: quote.to_string(),
    }
}

/// The one value of a field, or the conflict between its statements.
fn one<T: Clone + PartialEq + Serialize>(
    field: &'static str,
    said: &[Said<T>],
) -> Result<Option<Said<T>>, Conflict> {
    let Some(first) = said.first() else {
        return Ok(None);
    };
    if let Some(other) = said.iter().find(|s| s.value != first.value) {
        let show = |s: &Said<T>| {
            let v = serde_json::to_string(&s.value).unwrap_or_default();
            format!("{v} \u{00ab}{}\u{00bb}", s.source.quote)
        };
        return Err(Conflict {
            field,
            detail: format!("{field}: {} / {}", show(first), show(other)),
        });
    }
    Ok(Some(first.clone()))
}

/// Metres to whole millimetres.
fn mm(m: f64) -> i64 {
    (m * 1000.0).round() as i64
}

/// A real rounded to tenths.
fn tenth(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

/// The next number of `prefix`, counted in `meta.next_id`.
pub(crate) fn next(p: &mut Project, prefix: &str) -> u64 {
    let n = p.meta.next_id.entry(prefix.to_string()).or_insert(1);
    let id = (*n).max(1);
    *n = id + 1;
    id
}

/// The default name of a kind.
pub fn default_name(k: RoomKind, lang: Lang) -> &'static str {
    let d = kind(k);
    match lang {
        Lang::Ru => &d.name_ru,
        Lang::En => &d.name_en,
    }
}

/// Whether `name` is a default name of `k` (numbered or not, in either language).
fn defaulted(k: RoomKind, name: &str) -> bool {
    [Lang::Ru, Lang::En].iter().any(|&l| {
        let base = default_name(k, l);
        name == base
            || name
                .strip_prefix(base)
                .and_then(|rest| rest.strip_prefix(' '))
                .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    })
}

fn area_default(k: RoomKind) -> AreaRange {
    let a = kind(k).area_m2;
    AreaRange {
        min: Real(a.min),
        target: Real(a.target),
        max: Real(a.max),
    }
}

fn rule_of(k: RoomKind) -> Source {
    Source::Default {
        rule: format!("room_kinds.{}", kind_key(k)),
    }
}

/// A bathroom the brief added by itself: its area is an assumption with this reason.
fn is_default_bathroom(r: &ProgramRoom) -> bool {
    r.kind == RoomKind::Bathroom
        && matches!(&r.area_m2.source, Source::Assumption { reason } if *reason == defaults().texts.bathrooms_reason)
}

const RULE_SETBACK: &str = "brief.setback_mm";
const RULE_BATHROOMS: &str = "brief.bedrooms_per_bathroom";

fn has_rule(a: &Assumption, rule: &str) -> bool {
    matches!(&a.source, Source::Default { rule: r } if r == rule)
}

/// Sets the assumption of `rule` to `text`, or removes it when `text` is none; the id
/// stays when only the text changes. Returns the assumption when it is new or changed.
fn assume(p: &mut Project, rule: &str, text: Option<String>) -> Option<Value> {
    let at = p.brief.assumptions.iter().position(|a| has_rule(a, rule));
    match (at, text) {
        (None, None) => None,
        (Some(i), None) => {
            p.brief.assumptions.remove(i);
            None
        }
        (Some(i), Some(t)) if p.brief.assumptions[i].text == t => None,
        (Some(i), Some(t)) => {
            p.brief.assumptions[i].text = t;
            Some(assumption_value(&p.brief.assumptions[i]))
        }
        (None, Some(t)) => {
            let id = AsId::new(next(p, "as"));
            let a = Assumption {
                id,
                text: t,
                impact: Impact::High,
                source: Source::Default {
                    rule: rule.to_string(),
                },
            };
            let v = assumption_value(&a);
            p.brief.assumptions.push(a);
            Some(v)
        }
    }
}

fn assumption_value(a: &Assumption) -> Value {
    json!({"id": a.id.as_str(), "text": a.text, "impact": a.impact})
}

/// Applies the statements of one reply (journal line `op`) to the model.
pub fn apply(p: &mut Project, f: &BriefFacts, op: u64, lang: Lang) -> Result<Applied, Conflict> {
    let levels = one("levels_count", &f.levels_count)?;
    let entry = one("entry_side", &f.entry_side)?;
    let plot = one("plot", &f.plot)?;
    let setback = one("setback_m", &f.setback_m)?;
    let total = one("total_area_m2", &f.total_area_m2)?;
    let footprint = one("footprint", &f.footprint)?;
    let roof = one("roof", &f.roof)?;
    let style = one("style", &f.style)?;
    let budget = one("budget", &f.budget)?;
    let storey = one("storey_height_m", &f.storey_height_m)?;
    refusals_conflict(f)?;

    let before = (to_value(&p.site), to_value(&p.brief));
    let mut out = Applied::default();
    let b = &mut p.brief;
    if let Some(s) = levels {
        b.levels_count = Some(Fact::new(s.value, user(op, &s.source.quote)));
    }
    if let Some(s) = entry {
        b.entry_side = Some(Fact::new(s.value, user(op, &s.source.quote)));
    }
    if let Some(s) = total {
        b.total_area_m2 = Some(Fact::new(Real(s.value), user(op, &s.source.quote)));
    }
    if let Some(s) = footprint {
        let v = Footprint {
            max_area_m2: s.value.max_area_m2.map(Real),
            max_side_mm: s.value.max_side_m.map(|m| Mm(mm(m))),
            shape: s.value.shape.unwrap_or(FootprintShape::Any),
        };
        b.footprint = Some(Fact::new(v, user(op, &s.source.quote)));
    }
    if let Some(s) = roof {
        let v = RoofWish {
            kind: s.value.kind,
            slope_deg: s.value.slope_deg.map(Deg),
        };
        b.roof = Some(Fact::new(v, user(op, &s.source.quote)));
    }
    if let Some(s) = style {
        b.style = Some(Fact::new(s.value, user(op, &s.source.quote)));
    }
    if let Some(s) = budget {
        let v = Budget {
            total: Some(Real(s.value.total)),
            currency: s.value.currency.as_str().to_string(),
            per_m2: None,
        };
        b.budget = Some(Fact::new(v, user(op, &s.source.quote)));
    }
    if let Some(s) = storey {
        b.storey_height_mm = Some(Fact::new(Mm(mm(s.value)), user(op, &s.source.quote)));
    }
    // A wish named again is wanted again; a refused one goes and stays out.
    for s in &f.features {
        let name = s.value.as_str();
        b.refused_features.retain(|x| x.value != name);
        if !b.features.iter().any(|x| x.value == name) {
            b.features
                .push(Fact::new(name.to_string(), user(op, &s.source.quote)));
        }
    }
    for s in &f.refused_features {
        let name = s.value.as_str();
        b.features.retain(|x| x.value != name);
        if !b.refused_features.iter().any(|x| x.value == name) {
            b.refused_features
                .push(Fact::new(name.to_string(), user(op, &s.source.quote)));
        }
    }
    for s in &f.notes {
        let text = s.value.trim();
        if !text.is_empty() && !b.notes.iter().any(|x| x.value == text) {
            b.notes
                .push(Fact::new(text.to_string(), user(op, &s.source.quote)));
        }
    }
    if let Some(s) = plot {
        let (w, d) = (mm(s.value.width_m), mm(s.value.depth_m));
        let contour = vec![Xy::new(0, 0), Xy::new(w, 0), Xy::new(w, d), Xy::new(0, d)];
        p.site.boundary = Some(Fact::new(contour, user(op, &s.source.quote)));
    }
    if let Some(s) = setback {
        match p.site.boundary.as_ref().map(|b| b.value.len()) {
            Some(sides) => {
                let v = vec![Mm(mm(s.value)); sides];
                p.site.setbacks = Some(Fact::new(v, user(op, &s.source.quote)));
            }
            None => out
                .not_placed
                .push(format!("setback_m: \u{00ab}{}\u{00bb}", s.source.quote)),
        }
    }
    fit_site(p);

    // Names follow the language of the brief, not of one reply (an "ok" in English does
    // not rename the rooms of a Russian brief).
    let lang = brief_lang(p).unwrap_or(lang);
    if !(f.rooms.is_empty() && f.links.is_empty() && f.refused_rooms.is_empty()) {
        program(p, f, op, lang, &mut out);
    }

    out.assumptions.extend(defaults_of(p));
    let after = (to_value(&p.site), to_value(&p.brief));
    out.facts_added = changed(&before, &after);
    // The brief is written in the schema of this program: a project of an older minor
    // version takes it (schema 1.5: notes, refusals, a second light).
    if !out.facts_added.is_empty() {
        let now = SchemaVersion::parse(SCHEMA_VERSION).expect("valid version");
        if p.meta.schema_version.numbers() < now.numbers() {
            p.meta.schema_version = now;
        }
    }
    Ok(out)
}

pub(crate) fn to_value<T: Serialize>(v: &T) -> Value {
    serde_json::to_value(v).unwrap_or(Value::Null)
}

/// The fields of `site` and `brief` whose values differ.
pub(crate) fn changed(before: &(Value, Value), after: &(Value, Value)) -> Vec<String> {
    let mut out = Vec::new();
    for (block, a, b) in [
        ("site", &before.0, &after.0),
        ("brief", &before.1, &after.1),
    ] {
        let empty = serde_json::Map::new();
        let (ma, mb) = (
            a.as_object().unwrap_or(&empty),
            b.as_object().unwrap_or(&empty),
        );
        let mut keys: Vec<&String> = ma.keys().chain(mb.keys()).collect();
        keys.sort();
        keys.dedup();
        for k in keys {
            if k == "assumptions" || k == "open_questions" || k == "confirmed" {
                continue;
            }
            if ma.get(k) != mb.get(k) {
                out.push(format!("{block}.{k}"));
            }
        }
    }
    out
}

/// Keeps `road_edge` and `setbacks` in step with the sides of the boundary: a road edge
/// beyond the sides goes; setbacks of another count are spread when they are all equal,
/// dropped otherwise (the default then takes their place).
pub fn fit_site(p: &mut Project) {
    let sides = p.site.boundary.as_ref().map(|b| b.value.len());
    if let Some(r) = &p.site.road_edge {
        if sides.is_none_or(|n| r.value as usize >= n) {
            p.site.road_edge = None;
        }
    }
    if let (Some(s), Some(n)) = (&mut p.site.setbacks, sides) {
        if s.value.len() != n {
            let first = s.value.first().copied();
            if first.is_some_and(|f| s.value.iter().all(|x| *x == f)) {
                s.value = vec![first.expect("checked"); n];
            } else {
                p.site.setbacks = None;
            }
        }
    }
}

/// The defaults the brief takes by itself: setbacks of a plot without them, bathrooms
/// of bedrooms without them. Returns the assumptions added or changed.
pub fn defaults_of(p: &mut Project) -> Vec<Value> {
    let d = defaults();
    let mut out = Vec::new();
    // Setbacks.
    let sides = p.site.boundary.as_ref().map(|b| b.value.len());
    if let (Some(n), None) = (sides, &p.site.setbacks) {
        let rule = Source::Default {
            rule: RULE_SETBACK.to_string(),
        };
        p.site.setbacks = Some(Fact::new(vec![Mm(d.setback_mm); n], rule));
    }
    let by_default = p
        .site
        .setbacks
        .as_ref()
        .is_some_and(|s| matches!(&s.source, Source::Default { rule } if rule == RULE_SETBACK));
    let text = by_default.then(|| d.texts.setback.replace("{mm}", &d.setback_mm.to_string()));
    out.extend(assume(p, RULE_SETBACK, text));

    // Bathrooms: only while the user has named none.
    let named = p
        .brief
        .program
        .iter()
        .any(|r| r.kind == RoomKind::Bathroom && !is_default_bathroom(r));
    let bedrooms = p
        .brief
        .program
        .iter()
        .filter(|r| r.kind == RoomKind::Bedroom)
        .count() as u32;
    let refused = p
        .brief
        .refused_rooms
        .iter()
        .any(|r| r.value == RoomKind::Bathroom);
    let want = if named || refused || bedrooms == 0 {
        0
    } else {
        bedrooms.div_ceil(d.bedrooms_per_bathroom).max(1) as usize
    };
    let mut have: Vec<usize> = (0..p.brief.program.len())
        .filter(|&i| is_default_bathroom(&p.brief.program[i]))
        .collect();
    while have.len() > want {
        let i = have.pop().expect("more than wanted");
        p.brief.program.remove(i);
    }
    for _ in have.len()..want {
        let id = SpcId::new(next(p, "spc"));
        p.brief.program.push(ProgramRoom {
            id,
            kind: RoomKind::Bathroom,
            name: String::new(),
            level: ProgramLevel::Any(AnyLevel::Any),
            area_m2: Fact::new(
                area_default(RoomKind::Bathroom),
                Source::Assumption {
                    reason: d.texts.bathrooms_reason.clone(),
                },
            ),
            min_width_mm: None,
            adjacent: Vec::new(),
            daylight: None,
            glazing: None,
            ensuite_of: None,
            double_height: None,
            contour: None,
        });
    }
    let text = (want > 0).then(|| {
        d.texts
            .bathrooms
            .replace("{n}", &want.to_string())
            .replace("{per}", &d.bedrooms_per_bathroom.to_string())
    });
    out.extend(assume(p, RULE_BATHROOMS, text));
    name_rooms(p, None);
    drop_dangling(p);
    out
}

/// Gives every room without a name of the user the name of its kind, numbered within
/// its kind when there are several. `lang` is the language of the reply; without one
/// the language of the names already there is kept.
pub(crate) fn name_rooms(p: &mut Project, lang: Option<Lang>) {
    let lang = lang.unwrap_or_else(|| {
        let names: String = p.brief.program.iter().map(|r| r.name.as_str()).collect();
        if names.is_empty() {
            Lang::Ru
        } else {
            Lang::of(&names)
        }
    });
    let mut by_kind: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (i, r) in p.brief.program.iter().enumerate() {
        if r.name.is_empty() || defaulted(r.kind, &r.name) {
            by_kind.entry(kind_key(r.kind)).or_default().push(i);
        }
    }
    for idx in by_kind.values() {
        let mut idx = idx.clone();
        idx.sort_by(|&a, &b| p.brief.program[a].id.cmp(&p.brief.program[b].id));
        for (n, &i) in idx.iter().enumerate() {
            let base = default_name(p.brief.program[i].kind, lang);
            p.brief.program[i].name = if idx.len() > 1 {
                format!("{base} {}", n + 1)
            } else {
                base.to_string()
            };
        }
    }
}

/// Adjacency and ensuite pointing at rooms no longer in the program go.
fn drop_dangling(p: &mut Project) {
    let ids: Vec<SpcId> = p.brief.program.iter().map(|r| r.id.clone()).collect();
    for r in &mut p.brief.program {
        r.adjacent.retain(|a| ids.contains(&a.to));
        if r.ensuite_of.as_ref().is_some_and(|e| !ids.contains(e)) {
            r.ensuite_of = None;
        }
    }
}

/// A kind refused and named in one reply, or a wish refused and wished: `brief-conflict`.
fn refusals_conflict(f: &BriefFacts) -> Result<(), Conflict> {
    for r in &f.refused_rooms {
        if let Some(g) = f.rooms.iter().find(|g| g.kind == r.value) {
            return Err(Conflict {
                field: "refused_rooms",
                detail: format!(
                    "refused_rooms: {} \u{00ab}{}\u{00bb} / rooms: \u{00ab}{}\u{00bb}",
                    kind_key(r.value),
                    r.source.quote,
                    g.source.quote
                ),
            });
        }
    }
    for r in &f.refused_features {
        if let Some(w) = f.features.iter().find(|w| w.value == r.value) {
            return Err(Conflict {
                field: "refused_features",
                detail: format!(
                    "refused_features: {} \u{00ab}{}\u{00bb} / features: \u{00ab}{}\u{00bb}",
                    r.value.as_str(),
                    r.source.quote,
                    w.source.quote
                ),
            });
        }
    }
    Ok(())
}

/// The language of the names of the rooms already in the brief.
fn brief_lang(p: &Project) -> Option<Lang> {
    let names: String = p.brief.program.iter().map(|r| r.name.as_str()).collect();
    (!names.is_empty()).then(|| Lang::of(&names))
}

/// The area a user names, with its band.
fn stated_area(a: f64, bound: Option<AreaBound>) -> AreaRange {
    let d = defaults();
    let band = match bound.unwrap_or(AreaBound::About) {
        AreaBound::About => d.area_band,
        AreaBound::AtLeast => d.area_at_least,
        AreaBound::AtMost => d.area_at_most,
    };
    AreaRange {
        min: Real(tenth(a * band.min)),
        target: Real(a),
        max: Real(tenth(a * band.max)),
    }
}

/// A room of kind `k` nothing is said of yet.
fn fresh(id: SpcId, k: RoomKind) -> ProgramRoom {
    ProgramRoom {
        id,
        kind: k,
        name: String::new(),
        level: ProgramLevel::Any(AnyLevel::Any),
        area_m2: Fact::new(area_default(k), rule_of(k)),
        min_width_mm: None,
        adjacent: Vec::new(),
        daylight: None,
        glazing: None,
        ensuite_of: None,
        double_height: None,
        contour: None,
    }
}

/// The storey of a room as the user counts it, from 1.
fn on_floor(r: &ProgramRoom, floor: Option<u8>) -> bool {
    floor.is_none_or(|n| r.level == ProgramLevel::Index(n.saturating_sub(1)))
}

/// Whether a room has the name the user gives, in any case.
fn named(r: &ProgramRoom, name: &str) -> bool {
    fold(r.name.trim()) == fold(name.trim())
}

/// Lays what a group says on a room; what it does not say stays as it was.
fn lay(r: &mut ProgramRoom, g: &RoomSaid, op: u64) {
    let quote = &g.source.quote;
    // A room the brief assumed by itself is the user's once they name it.
    if matches!(r.area_m2.source, Source::Assumption { .. }) {
        r.area_m2 = Fact::new(area_default(r.kind), rule_of(r.kind));
    }
    if let Some(n) = g.name.as_ref().filter(|n| !n.trim().is_empty()) {
        r.name = n.trim().to_string();
    }
    if let Some(n) = g.floor {
        r.level = ProgramLevel::Index(n.saturating_sub(1));
    }
    if let Some(a) = g.area_m2 {
        // The contour of the sketch stays linked when the area becomes the user's.
        if let Source::Sketch { handle, .. } = &r.area_m2.source {
            if r.contour.is_none() {
                r.contour = Some(handle.clone());
            }
        }
        r.area_m2 = Fact::new(stated_area(a, g.area_bound), user(op, quote));
    }
    if let Some(d) = g.daylight {
        r.daylight = Some(Fact::new(d, user(op, quote)));
    }
    if let Some(gl) = &g.glazing {
        let mut v = r
            .glazing
            .as_ref()
            .map(|x| x.value.clone())
            .unwrap_or(Glazing {
                share: None,
                to_floor: None,
                operation: None,
                side: None,
            });
        if let Some(s) = gl.share {
            v.share = Some(Real(s));
        }
        if let Some(t) = gl.to_floor {
            v.to_floor = Some(t);
        }
        if let Some(o) = gl.operation {
            v.operation = Some(o);
        }
        if let Some(s) = gl.side {
            v.side = Some(s);
        }
        r.glazing = Some(Fact::new(v, user(op, &gl.source.quote)));
    }
    if let Some(h) = g.double_height {
        r.double_height = Some(Fact::new(h, user(op, quote)));
    }
    if g.ensuite == Some(false) {
        r.ensuite_of = None;
    }
}

/// The rooms of the reply: refusals first, then each kind it names.
fn program(p: &mut Project, f: &BriefFacts, op: u64, lang: Lang, out: &mut Applied) {
    for s in &f.refused_rooms {
        let k = s.value;
        p.brief.program.retain(|r| r.kind != k);
        if !p.brief.refused_rooms.iter().any(|x| x.value == k) {
            p.brief
                .refused_rooms
                .push(Fact::new(k, user(op, &s.source.quote)));
        }
    }
    let mut kinds: Vec<RoomKind> = Vec::new();
    for g in &f.rooms {
        if !kinds.contains(&g.kind) {
            kinds.push(g.kind);
        }
    }
    // The bathrooms the reply says belong to bedrooms.
    let mut ensuite: Vec<SpcId> = Vec::new();
    for k in kinds {
        // A kind named again is wanted again.
        p.brief.refused_rooms.retain(|x| x.value != k);
        let counted: Vec<&RoomSaid> = f
            .rooms
            .iter()
            .filter(|g| g.kind == k && g.count.is_some())
            .collect();
        if !counted.is_empty() {
            // How many rooms of the kind: the rooms there go on in id order, the one of
            // the storey or the name of a group first.
            let mut pool: Vec<ProgramRoom> = Vec::new();
            let mut i = 0;
            while i < p.brief.program.len() {
                if p.brief.program[i].kind == k {
                    pool.push(p.brief.program.remove(i));
                } else {
                    i += 1;
                }
            }
            pool.sort_by(|a, b| a.id.cmp(&b.id));
            for g in counted {
                for _ in 0..g.count.unwrap_or(1) {
                    let at = pool
                        .iter()
                        .position(|r| g.floor.is_some() && on_floor(r, g.floor))
                        .or_else(|| {
                            let n = g.name.as_deref()?;
                            pool.iter().position(|r| named(r, n))
                        })
                        .or_else(|| (!pool.is_empty()).then_some(0));
                    let mut r = match at {
                        Some(i) => pool.remove(i),
                        None => fresh(SpcId::new(next(p, "spc")), k),
                    };
                    lay(&mut r, g, op);
                    if g.ensuite == Some(true) {
                        ensuite.push(r.id.clone());
                    }
                    p.brief.program.push(r);
                }
            }
        }
        // Words about rooms of the kind without how many: on those of the name, else of
        // the storey, else on all of them; one is added when there are none.
        for g in f.rooms.iter().filter(|g| g.kind == k && g.count.is_none()) {
            let of_kind: Vec<usize> = (0..p.brief.program.len())
                .filter(|&i| p.brief.program[i].kind == k)
                .collect();
            let by_name: Vec<usize> = g.name.as_deref().map_or_else(Vec::new, |n| {
                of_kind
                    .iter()
                    .copied()
                    .filter(|&i| named(&p.brief.program[i], n))
                    .collect()
            });
            let by_floor: Vec<usize> = of_kind
                .iter()
                .copied()
                .filter(|&i| g.floor.is_some() && on_floor(&p.brief.program[i], g.floor))
                .collect();
            let free = |i: &usize| {
                let r = &p.brief.program[*i];
                r.name.is_empty() || defaulted(r.kind, &r.name)
            };
            let targets: Vec<usize> = if !by_name.is_empty() {
                by_name
            } else if !by_floor.is_empty() {
                by_floor
            } else if g.name.is_some() {
                // A name not in the brief is one room: one without a name of the user.
                of_kind.iter().copied().find(free).into_iter().collect()
            } else if g.floor.is_some() {
                // A storey none of them is on moves one room there.
                let any = of_kind
                    .iter()
                    .copied()
                    .find(|&i| matches!(p.brief.program[i].level, ProgramLevel::Any(_)));
                any.or_else(|| of_kind.first().copied())
                    .into_iter()
                    .collect()
            } else {
                of_kind
            };
            let targets = if targets.is_empty() {
                let id = SpcId::new(next(p, "spc"));
                p.brief.program.push(fresh(id, k));
                vec![p.brief.program.len() - 1]
            } else {
                targets
            };
            for i in targets {
                lay(&mut p.brief.program[i], g, op);
                if g.ensuite == Some(true) {
                    ensuite.push(p.brief.program[i].id.clone());
                }
            }
        }
    }
    p.brief.program.sort_by(|a, b| a.id.cmp(&b.id));
    ensuites(p, &ensuite, out);
    links(p, f, op, out);
    name_rooms(p, Some(lang));
    drop_dangling(p);
}

/// Each bathroom said to belong to a bedroom and not yet belonging to one gets a bedroom
/// without one, of its storey first, in id order.
fn ensuites(p: &mut Project, baths: &[SpcId], out: &mut Applied) {
    for b in baths {
        let Some(bath) = p.brief.program.iter().find(|r| r.id == *b) else {
            continue;
        };
        if bath.ensuite_of.is_some() {
            continue;
        }
        let level = bath.level.clone();
        let taken: Vec<SpcId> = p
            .brief
            .program
            .iter()
            .filter_map(|r| r.ensuite_of.clone())
            .collect();
        let free: Vec<&ProgramRoom> = p
            .brief
            .program
            .iter()
            .filter(|r| r.kind == RoomKind::Bedroom && !taken.contains(&r.id))
            .collect();
        let pick = free
            .iter()
            .find(|r| matches!(level, ProgramLevel::Index(_)) && r.level == level)
            .or_else(|| free.first())
            .map(|r| r.id.clone());
        match pick {
            Some(bed) => {
                if let Some(r) = p.brief.program.iter_mut().find(|r| r.id == *b) {
                    r.ensuite_of = Some(bed);
                }
            }
            None => out
                .not_placed
                .push(format!("ensuite {}: no bedroom without one", b.as_str())),
        }
    }
}

/// Rooms of kind `a` (of storey `a_floor` when given) get their link to rooms of kind `b`
/// (of storey `b_floor`): to every one of them when apart, else to the one on their own
/// storey, else the first.
fn links(p: &mut Project, f: &BriefFacts, op: u64, out: &mut Applied) {
    for l in &f.links {
        let tos: Vec<(SpcId, ProgramLevel)> = p
            .brief
            .program
            .iter()
            .filter(|r| r.kind == l.b && on_floor(r, l.b_floor))
            .map(|r| (r.id.clone(), r.level.clone()))
            .collect();
        let froms: Vec<usize> = (0..p.brief.program.len())
            .filter(|&i| p.brief.program[i].kind == l.a && on_floor(&p.brief.program[i], l.a_floor))
            .collect();
        if tos.is_empty() || froms.is_empty() || l.a == l.b {
            out.not_placed.push(format!(
                "link {}-{}: \u{00ab}{}\u{00bb}",
                kind_key(l.a),
                kind_key(l.b),
                l.source.quote
            ));
            continue;
        }
        for i in froms {
            let level = p.brief.program[i].level.clone();
            let to: Vec<SpcId> = if l.rel == AdjacencyRule::Avoid {
                tos.iter().map(|(id, _)| id.clone()).collect()
            } else {
                let same = tos.iter().find(|(_, lv)| *lv == level);
                vec![same.unwrap_or(&tos[0]).0.clone()]
            };
            let adj = &mut p.brief.program[i].adjacent;
            for t in to {
                adj.retain(|a| a.to != t);
                adj.push(Adjacency {
                    to: t,
                    rel: l.rel,
                    source: user(op, &l.source.quote),
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::facts::{Feature, GlazingSaid, LinkSaid, Plot, Quote, RoomSaid};
    use sikkatu_model::{Facade, Timestamp, Title, Uuid};

    fn project() -> Project {
        Project::new(
            Uuid::parse("00000000-0000-4000-8000-000000000001").unwrap(),
            Title::parse("t").unwrap(),
            Timestamp::parse("2026-01-01T00:00:00Z").unwrap(),
        )
    }

    fn group(kind: RoomKind, count: u8, quote: &str) -> RoomSaid {
        RoomSaid {
            kind,
            count: Some(count),
            name: None,
            floor: None,
            area_m2: None,
            area_bound: None,
            ensuite: None,
            daylight: None,
            glazing: None,
            double_height: None,
            source: Quote::new(quote),
        }
    }

    #[test]
    fn rooms_are_restated_and_bathrooms_default() {
        let mut p = project();
        let mut f = BriefFacts::default();
        f.rooms.push(group(RoomKind::Bedroom, 3, "three bedrooms"));
        f.rooms.push(group(RoomKind::Living, 1, "living room"));
        let a = apply(&mut p, &f, 1, Lang::En).unwrap();
        assert_eq!(a.facts_added, ["brief.program"]);
        let names: Vec<&str> = p.brief.program.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "Bedroom 1",
                "Bedroom 2",
                "Bedroom 3",
                "Living room",
                "Bathroom 1",
                "Bathroom 2"
            ]
        );
        assert_eq!(p.brief.assumptions.len(), 1);
        assert_eq!(p.brief.assumptions[0].id.as_str(), "as-1");
        // The user names one bathroom and two bedrooms: the defaults go, ids stay.
        let mut f = BriefFacts::default();
        f.rooms.push(group(RoomKind::Bedroom, 2, "two bedrooms"));
        f.rooms.push(group(RoomKind::Bathroom, 1, "a bathroom"));
        apply(&mut p, &f, 2, Lang::En).unwrap();
        let ids: Vec<(&str, &str)> = p
            .brief
            .program
            .iter()
            .map(|r| (r.id.as_str(), r.name.as_str()))
            .collect();
        assert_eq!(
            ids,
            [
                ("spc-1", "Bedroom 1"),
                ("spc-2", "Bedroom 2"),
                ("spc-4", "Living room"),
                ("spc-5", "Bathroom")
            ]
        );
        assert!(p.brief.assumptions.is_empty());
        assert!(
            sikkatu_model::validate(&p).is_empty(),
            "{:?}",
            sikkatu_model::validate(&p)
        );
    }

    #[test]
    fn two_values_of_one_field_conflict() {
        let mut p = project();
        let mut f = BriefFacts::default();
        f.levels_count.push(Said::new(2, "two-storey"));
        f.levels_count.push(Said::new(3, "three floors"));
        let e = apply(&mut p, &f, 1, Lang::En).unwrap_err();
        assert_eq!(e.field, "levels_count");
        assert!(e.detail.contains("two-storey") && e.detail.contains("three floors"));
        assert_eq!(p, project(), "nothing is applied");
    }

    #[test]
    fn a_plot_gets_default_setbacks_until_the_user_names_them() {
        let mut p = project();
        let mut f = BriefFacts::default();
        let plot = Plot {
            width_m: 20.0,
            depth_m: 30.0,
        };
        f.plot.push(Said::new(plot, "plot 20 by 30"));
        apply(&mut p, &f, 1, Lang::En).unwrap();
        let s = p.site.setbacks.clone().unwrap();
        assert_eq!(s.value, vec![Mm(2000); 4]);
        assert_eq!(p.brief.assumptions.len(), 1);
        let mut f = BriefFacts::default();
        f.setback_m.push(Said::new(3.0, "setbacks of 3 m"));
        let a = apply(&mut p, &f, 2, Lang::En).unwrap();
        assert_eq!(a.facts_added, ["site.setbacks"]);
        assert_eq!(p.site.setbacks.unwrap().value, vec![Mm(3000); 4]);
        assert!(p.brief.assumptions.is_empty());
    }

    /// A group of `kind` without a count.
    fn about(kind: RoomKind, quote: &str) -> RoomSaid {
        RoomSaid {
            count: None,
            ..group(kind, 1, quote)
        }
    }

    fn room<'a>(p: &'a Project, id: &str) -> &'a ProgramRoom {
        p.brief
            .program
            .iter()
            .find(|r| r.id.as_str() == id)
            .unwrap_or_else(|| panic!("{id}"))
    }

    fn floor(n: u8) -> ProgramLevel {
        ProgramLevel::Index(n - 1)
    }

    fn link(a: RoomKind, b: RoomKind, rel: AdjacencyRule, b_floor: Option<u8>) -> LinkSaid {
        LinkSaid {
            a,
            b,
            rel,
            a_floor: None,
            b_floor,
            source: Quote::new("link"),
        }
    }

    /// The bedrooms of the owner's house of 18 December: two of at least 25 m2 upstairs,
    /// one of at least 25 m2 downstairs, each with its bathroom of at least 10 m2.
    fn three_bedrooms() -> BriefFacts {
        let mut f = BriefFacts::default();
        for (n, fl) in [(2, 2), (1, 1)] {
            f.rooms.push(RoomSaid {
                floor: Some(fl),
                area_m2: Some(25.0),
                area_bound: Some(AreaBound::AtLeast),
                ..group(RoomKind::Bedroom, n, "bedrooms of not less than 25")
            });
            f.rooms.push(RoomSaid {
                floor: Some(fl),
                area_m2: Some(10.0),
                area_bound: Some(AreaBound::AtLeast),
                ensuite: Some(true),
                ..group(RoomKind::Bathroom, n, "bathrooms of not less than 10")
            });
        }
        f
    }

    /// A reply changes only what it names (PR 3.12): words about rooms without a count lay
    /// on the rooms of their name or storey, a count restates the rooms and keeps what was
    /// said of them, "not less than" keeps the area named as the least.
    #[test]
    fn a_reply_changes_only_what_it_names() {
        let mut p = project();
        apply(&mut p, &three_bedrooms(), 1, Lang::En).unwrap();
        let ids = |p: &Project, k: RoomKind| -> Vec<String> {
            p.brief
                .program
                .iter()
                .filter(|r| r.kind == k)
                .map(|r| r.id.as_str().to_string())
                .collect()
        };
        assert_eq!(ids(&p, RoomKind::Bedroom), ["spc-1", "spc-2", "spc-3"]);
        let a = &room(&p, "spc-1").area_m2.value;
        assert_eq!((a.min.0, a.target.0, a.max.0), (25.0, 25.0, 37.5));
        // Each bathroom belongs to a bedroom of its storey.
        let owner = |p: &Project, id: &str| {
            room(p, id)
                .ensuite_of
                .as_ref()
                .unwrap()
                .as_str()
                .to_string()
        };
        assert_eq!(owner(&p, "spc-4"), "spc-1");
        assert_eq!(owner(&p, "spc-6"), "spc-3");
        // Windows to the floor in the bedrooms: on every bedroom, the rest stays.
        let mut f = BriefFacts::default();
        let mut g = about(RoomKind::Bedroom, "windows to the floor in the bedrooms");
        g.glazing = Some(GlazingSaid {
            share: None,
            to_floor: Some(true),
            operation: None,
            side: Some(Facade::Front),
            source: Quote::new("windows to the floor in the bedrooms"),
        });
        f.rooms.push(g);
        let before = p.brief.program.clone();
        apply(&mut p, &f, 2, Lang::En).unwrap();
        assert_eq!(ids(&p, RoomKind::Bedroom), ["spc-1", "spc-2", "spc-3"]);
        for (old, new) in before.iter().zip(&p.brief.program) {
            assert_eq!((&old.level, &old.area_m2), (&new.level, &new.area_m2));
            assert_eq!(old.ensuite_of, new.ensuite_of);
            let glass = new
                .glazing
                .as_ref()
                .map(|g| (g.value.to_floor, g.value.side));
            if new.kind == RoomKind::Bedroom {
                assert_eq!(glass, Some((Some(true), Some(Facade::Front))));
            } else {
                assert_eq!(glass, None);
            }
        }
        // The bathroom downstairs without windows: only that one.
        let mut f = BriefFacts::default();
        f.rooms.push(RoomSaid {
            floor: Some(1),
            daylight: Some(false),
            ..about(
                RoomKind::Bathroom,
                "the bathroom downstairs without windows",
            )
        });
        apply(&mut p, &f, 3, Lang::En).unwrap();
        let dark: Vec<&str> = p
            .brief
            .program
            .iter()
            .filter(|r| r.daylight.as_ref().is_some_and(|d| !d.value))
            .map(|r| r.id.as_str())
            .collect();
        assert_eq!(dark, ["spc-6"]);
        // Four bedrooms: three as they were, one more.
        let mut f = BriefFacts::default();
        f.rooms.push(group(RoomKind::Bedroom, 4, "four bedrooms"));
        apply(&mut p, &f, 4, Lang::En).unwrap();
        assert_eq!(
            ids(&p, RoomKind::Bedroom),
            ["spc-1", "spc-2", "spc-3", "spc-7"]
        );
        assert_eq!(room(&p, "spc-3").level, floor(1));
        assert_eq!(room(&p, "spc-1").area_m2.value.min.0, 25.0);
        assert!(room(&p, "spc-1").glazing.is_some());
        // A master bedroom of 30 m2: one bedroom without a name of the user takes it.
        let mut f = BriefFacts::default();
        f.rooms.push(RoomSaid {
            name: Some("Master bedroom".into()),
            area_m2: Some(30.0),
            ..about(RoomKind::Bedroom, "a master bedroom of 30 m2")
        });
        apply(&mut p, &f, 5, Lang::En).unwrap();
        assert_eq!(room(&p, "spc-1").name, "Master bedroom");
        assert_eq!(room(&p, "spc-1").area_m2.value.target.0, 30.0);
        assert_eq!(room(&p, "spc-2").area_m2.value.min.0, 25.0);
        assert_eq!(ids(&p, RoomKind::Bedroom).len(), 4);
        assert!(
            sikkatu_model::validate(&p).is_empty(),
            "{:?}",
            sikkatu_model::validate(&p)
        );
    }

    /// Links find the room of the storey the user names; "apart" keeps away from every
    /// room of the kind (PR 3.12): the kitchen of 18 December went to the first bedroom,
    /// upstairs, instead of the bedroom downstairs.
    #[test]
    fn links_find_the_room_of_their_storey() {
        let mut p = project();
        let mut f = three_bedrooms();
        f.rooms.push(RoomSaid {
            floor: Some(1),
            ..group(RoomKind::Kitchen, 1, "kitchen downstairs")
        });
        f.links.push(link(
            RoomKind::Kitchen,
            RoomKind::Bedroom,
            AdjacencyRule::Avoid,
            Some(1),
        ));
        apply(&mut p, &f, 1, Lang::En).unwrap();
        let kitchen = p
            .brief
            .program
            .iter()
            .find(|r| r.kind == RoomKind::Kitchen)
            .unwrap();
        let to: Vec<&str> = kitchen.adjacent.iter().map(|a| a.to.as_str()).collect();
        assert_eq!(to, ["spc-3"]);
        // Apart from the bedrooms, without a storey: from all of them.
        let mut f = BriefFacts::default();
        f.links.push(link(
            RoomKind::Kitchen,
            RoomKind::Bedroom,
            AdjacencyRule::Avoid,
            None,
        ));
        apply(&mut p, &f, 2, Lang::En).unwrap();
        let kitchen = p
            .brief
            .program
            .iter()
            .find(|r| r.kind == RoomKind::Kitchen)
            .unwrap();
        let mut to: Vec<&str> = kitchen.adjacent.iter().map(|a| a.to.as_str()).collect();
        to.sort_unstable();
        assert_eq!(to, ["spc-1", "spc-2", "spc-3"]);
        // A storey without such a room is not placed, never the first room of the kind.
        let mut f = BriefFacts::default();
        f.links.push(link(
            RoomKind::Kitchen,
            RoomKind::Bathroom,
            AdjacencyRule::Prefer,
            Some(3),
        ));
        let a = apply(&mut p, &f, 3, Lang::En).unwrap();
        assert_eq!(
            a.not_placed,
            ["link kitchen-bathroom: \u{00ab}link\u{00bb}"]
        );
    }

    /// A refusal takes the rooms and wishes away and keeps them out until the user names
    /// them again; refusing and naming one kind at once is a conflict (PR 3.12).
    #[test]
    fn refusals_take_rooms_and_wishes_away() {
        let mut p = project();
        let mut f = BriefFacts::default();
        f.rooms.push(group(RoomKind::Bedroom, 2, "two bedrooms"));
        f.rooms.push(group(RoomKind::Carport, 1, "a carport"));
        f.features.push(Said::new(Feature::Pool, "a pool"));
        apply(&mut p, &f, 1, Lang::En).unwrap();
        let mut f = BriefFacts::default();
        f.refused_rooms
            .push(Said::new(RoomKind::Carport, "no carport"));
        f.refused_rooms
            .push(Said::new(RoomKind::Bathroom, "no bathroom"));
        f.refused_features
            .push(Said::new(Feature::Pool, "without a pool"));
        let a = apply(&mut p, &f, 2, Lang::En).unwrap();
        assert!(a.facts_added.contains(&"brief.refused_rooms".to_string()));
        let kinds: Vec<RoomKind> = p.brief.program.iter().map(|r| r.kind).collect();
        assert_eq!(kinds, [RoomKind::Bedroom, RoomKind::Bedroom]);
        assert!(p.brief.features.is_empty());
        assert_eq!(p.brief.refused_rooms.len(), 2);
        assert_eq!(p.brief.refused_features[0].value, "pool");
        // No bathroom is assumed for the bedrooms of a brief that refused them.
        assert!(p.brief.assumptions.is_empty());
        // Named again, wanted again.
        let mut f = BriefFacts::default();
        f.rooms
            .push(group(RoomKind::Carport, 1, "a carport after all"));
        f.features
            .push(Said::new(Feature::Pool, "a pool after all"));
        apply(&mut p, &f, 3, Lang::En).unwrap();
        assert!(p.brief.program.iter().any(|r| r.kind == RoomKind::Carport));
        assert_eq!(p.brief.refused_rooms.len(), 1);
        assert!(p.brief.refused_features.is_empty());
        assert_eq!(p.brief.features[0].value, "pool");
        // Both at once.
        let mut f = BriefFacts::default();
        f.rooms.push(group(RoomKind::Carport, 1, "a carport"));
        f.refused_rooms
            .push(Said::new(RoomKind::Carport, "no carport"));
        let e = apply(&mut p, &f, 4, Lang::En).unwrap_err();
        assert_eq!(e.field, "refused_rooms");
    }

    /// Names follow the language of the brief, and a reply without rooms leaves them as
    /// they are (PR 3.12): an "ok" in English renamed a Russian brief.
    #[test]
    fn names_keep_the_language_of_the_brief() {
        let mut p = project();
        let mut f = BriefFacts::default();
        f.rooms.push(group(RoomKind::Bedroom, 2, "two bedrooms"));
        apply(&mut p, &f, 1, Lang::Ru).unwrap();
        let names = |p: &Project| -> Vec<String> {
            p.brief.program.iter().map(|r| r.name.clone()).collect()
        };
        let ru = names(&p);
        assert_eq!(
            ru[0],
            format!("{} 1", default_name(RoomKind::Bedroom, Lang::Ru))
        );
        let mut f = BriefFacts::default();
        f.features.push(Said::new(Feature::Garden, "a garden"));
        apply(&mut p, &f, 2, Lang::En).unwrap();
        assert_eq!(names(&p), ru);
        let mut f = BriefFacts::default();
        f.rooms.push(group(RoomKind::Bedroom, 3, "three bedrooms"));
        apply(&mut p, &f, 3, Lang::En).unwrap();
        assert!(names(&p)
            .iter()
            .all(|n| n.starts_with(default_name(RoomKind::Bedroom, Lang::Ru))
                || n.starts_with(default_name(RoomKind::Bathroom, Lang::Ru))));
    }

    /// Words with no field of their own, the storey height, a second light, and an area
    /// named for a room of a sketch, which keeps its contour (PR 3.12).
    #[test]
    fn every_word_has_its_place() {
        let mut p = project();
        let mut f = BriefFacts::default();
        f.notes.push(Said::new("a lift".to_string(), "with a lift"));
        f.storey_height_m.push(Said::new(3.3, "storeys of 3.3 m"));
        f.rooms.push(RoomSaid {
            double_height: Some(true),
            ..about(RoomKind::Living, "a second light")
        });
        apply(&mut p, &f, 1, Lang::En).unwrap();
        assert_eq!(p.brief.notes[0].value, "a lift");
        assert_eq!(p.brief.storey_height_mm.as_ref().unwrap().value, Mm(3300));
        let living = &p.brief.program[0];
        assert_eq!(living.kind, RoomKind::Living);
        assert!(living.double_height.as_ref().unwrap().value);
        // A room of a sketch.
        p.brief.program[0].area_m2.source = Source::Sketch {
            file: "s.dxf".into(),
            handle: "2A".into(),
        };
        let mut f = BriefFacts::default();
        f.rooms.push(RoomSaid {
            area_m2: Some(40.0),
            ..about(RoomKind::Living, "a living room of 40 m2")
        });
        apply(&mut p, &f, 2, Lang::En).unwrap();
        let living = &p.brief.program[0];
        assert_eq!(living.contour.as_deref(), Some("2A"));
        assert!(matches!(living.area_m2.source, Source::User { .. }));
        assert!(living.double_height.as_ref().unwrap().value);
        // At most: the area named is the most.
        let mut f = BriefFacts::default();
        f.rooms.push(RoomSaid {
            area_m2: Some(12.0),
            area_bound: Some(AreaBound::AtMost),
            ..group(RoomKind::Office, 1, "an office of at most 12 m2")
        });
        apply(&mut p, &f, 3, Lang::En).unwrap();
        let office = p
            .brief
            .program
            .iter()
            .find(|r| r.kind == RoomKind::Office)
            .unwrap();
        let a = &office.area_m2.value;
        assert_eq!((a.min.0, a.target.0, a.max.0), (8.4, 12.0, 12.0));
        // A project of schema 1.4 takes the brief in the schema of the program.
        p.meta.schema_version = SchemaVersion::parse("1.4.0").unwrap();
        let mut f = BriefFacts::default();
        f.notes
            .push(Said::new("a wine cellar".to_string(), "a wine cellar"));
        apply(&mut p, &f, 4, Lang::En).unwrap();
        assert_eq!(p.meta.schema_version.to_string(), SCHEMA_VERSION);
    }
}
