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
use sikkatu_geom::utm::inverse;
use sikkatu_model::{
    Adjacency, AdjacencyRule, AnyLevel, AreaRange, AsId, Assumption, Budget, Deg, EavesWish,
    EdgeWish, Fact, Footprint, FootprintShape, Glazing, Hemisphere, Impact, Mm, ProgramLevel,
    ProgramRoom, Project, Real, RoofWish, RoofWishKind, RoomKind, SchemaVersion, Source, SpcId, Xy,
    SCHEMA_VERSION,
};

use crate::data::{defaults, fold, kind, kind_key};
use crate::facts::{AreaBound, BriefFacts, FootprintSaid, RoofPart, RoofSaid, RoomSaid, Said};

/// The language names are given in: the language of the brief (PR 3.17).
pub use sikkatu_model::Lang;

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

/// The wish for a roof after the statements of one reply about it (PR 5.7): each may say a
/// part ("a hip roof", "short eaves"), two that differ in the same part are a conflict, and
/// what none of them says stays as it `was`.
fn roof_wish(
    said: &[Said<RoofSaid>],
    was: Option<&Fact<RoofWish>>,
    op: u64,
) -> Result<Option<Fact<RoofWish>>, Conflict> {
    use RoofPart::*;
    if said.is_empty() {
        return Ok(None);
    }
    let mut kind = RoofWishKind::Any;
    let mut slope = None;
    let mut parts: BTreeMap<RoofPart, Option<f64>> = BTreeMap::new();
    let mut agree = true;
    for s in said {
        let v = &s.value;
        if v.kind != RoofWishKind::Any {
            agree &= kind == RoofWishKind::Any || kind == v.kind;
            kind = v.kind;
        }
        if let Some(d) = v.slope_deg {
            agree &= slope.is_none_or(|x| x == d);
            slope = Some(d);
        }
        // A part that has a number and is said without one says nothing.
        for m in v.more.iter().filter(|m| m.n.is_some() || !m.what.counted()) {
            let n = m.n.filter(|_| m.what.counted());
            agree &= parts.insert(m.what, n).is_none_or(|x| x == n);
        }
    }
    let edges = [GentleEdges, EdgeSlopeDeg, EdgeM];
    let edges = edges.iter().any(|p| parts.contains_key(p));
    agree &= !(edges && parts.contains_key(&OneSlope));
    agree &= !(parts.contains_key(&ShortEaves) && parts.contains_key(&LongEaves));
    let mut pavings = parts.keys().filter_map(|p| p.paving());
    let paving = pavings.next();
    agree &= pavings.next().is_none();
    if !agree {
        one("roof", said)?;
    }
    let n = |p: RoofPart| parts.get(&p).copied().flatten();
    // "Any roof" and nothing more takes back what was said of it.
    let part = kind != RoofWishKind::Any || slope.is_some() || !parts.is_empty();
    let old = was.filter(|_| part);
    let mut w = old.map_or(RoofWish::of(RoofWishKind::Any), |f| f.value.clone());
    if kind != RoofWishKind::Any {
        w.kind = kind;
    }
    if let Some(d) = slope {
        w.slope_deg = Some(Deg(d));
    }
    if parts.contains_key(&OneSlope) {
        w.edge = None;
    } else if edges {
        let e = w.edge.get_or_insert_with(EdgeWish::default);
        e.slope_deg = n(EdgeSlopeDeg).map(Deg).or(e.slope_deg);
        e.width_mm = n(EdgeM).map(|m| Mm(mm(m))).or(e.width_mm);
    }
    // The later of a number and of "shorter" speaks; of both in one reply, the number.
    let short = [(ShortEaves, EavesWish::Short), (LongEaves, EavesWish::Long)];
    let word = short.iter().find(|x| parts.contains_key(&x.0));
    if let Some(m) = n(OverhangM) {
        (w.overhang_mm, w.eaves) = (Some(Mm(mm(m))), None);
    } else if let Some((_, e)) = word {
        (w.overhang_mm, w.eaves) = (None, Some(*e));
    }
    if let Some(m) = n(TopM) {
        w.top_mm = Some(Mm(mm(m)));
    }
    if let Some(v) = paving {
        w.paving = Some(v);
    }
    if w.kind == RoofWishKind::Flat {
        w.edge = None;
        w.slope_deg = slope.map(Deg);
    }
    if let Some(f) = old.filter(|f| f.value == w) {
        return Ok(Some(f.clone()));
    }
    // The words of what stays with those of what is new.
    let mut words: Vec<&str> = Vec::new();
    if let Some(Source::User { quote, .. }) = old.map(|f| &f.source) {
        words.push(quote);
    }
    for s in said {
        if !words.contains(&s.source.quote.as_str()) {
            words.push(&s.source.quote);
        }
    }
    Ok(Some(Fact::new(w, user(op, &words.join("; ")))))
}

/// A house in the shape of a U is told part by part (PR 5.7): "the bar has two storeys under a hip
/// roof, the wings one under a flat one". The storeys of the house are those of its bar, and the
/// roof is the one over it: the flat roofs of the wings are terraces.
fn wings_by_their_words(f: &mut BriefFacts, p: &Project) {
    let said = f.footprint.iter().find_map(|s| s.value.shape);
    let was = p.brief.footprint.as_ref().map(|f| f.value.shape);
    if said.or(was) != Some(FootprintShape::U) {
        return;
    }
    if let Some(most) = f.levels_count.iter().map(|s| s.value).max() {
        f.levels_count.retain(|s| s.value == most);
    }
    let pitched =
        |s: &Said<RoofSaid>| !matches!(s.value.kind, RoofWishKind::Flat | RoofWishKind::Any);
    if f.roof.iter().any(pitched) {
        f.roof.retain(|s| s.value.kind != RoofWishKind::Flat);
    }
}

/// The outline of the house after the statements of one reply about it: its limits, its shape
/// and where the yard of an L looks, each its own part (PR 5.7). Two that differ in the same
/// part are a conflict; what none of them says stays as it `was`, but a rectangle has no
/// yard.
fn footprint_wish(
    said: &[Said<FootprintSaid>],
    was: Option<&Fact<Footprint>>,
    op: u64,
) -> Result<Option<Fact<Footprint>>, Conflict> {
    if said.is_empty() {
        return Ok(None);
    }
    fn part<T: Copy + PartialEq>(
        said: &[Said<FootprintSaid>],
        of: impl Fn(&FootprintSaid) -> Option<T>,
        agree: &mut bool,
    ) -> Option<T> {
        let mut all = said.iter().filter_map(|s| of(&s.value));
        let first = all.next()?;
        *agree &= all.all(|v| v == first);
        Some(first)
    }
    let mut agree = true;
    let area = part(said, |v| v.max_area_m2, &mut agree);
    let side = part(said, |v| v.max_side_m, &mut agree);
    let shape = part(said, |v| v.shape, &mut agree);
    let yard = part(said, |v| v.yard, &mut agree);
    if !agree {
        one("footprint", said)?;
    }
    let old = was.map(|f| &f.value);
    // A yard to the sun is that of an L.
    let shape = shape
        .or(yard.map(|_| FootprintShape::L))
        .or(old.map(|o| o.shape))
        .unwrap_or(FootprintShape::Any);
    let v = Footprint {
        max_area_m2: area.map(Real).or(old.and_then(|o| o.max_area_m2)),
        max_side_mm: side.map(|m| Mm(mm(m))).or(old.and_then(|o| o.max_side_mm)),
        shape,
        yard: yard
            .or(old.and_then(|o| o.yard))
            .filter(|_| shape != FootprintShape::Rect),
    };
    if let Some(f) = was.filter(|f| f.value == v) {
        return Ok(Some(f.clone()));
    }
    let mut words: Vec<&str> = Vec::new();
    if let Some(Source::User { quote, .. }) = was.map(|f| &f.source) {
        words.push(quote);
    }
    for s in said {
        if !words.contains(&s.source.quote.as_str()) {
            words.push(&s.source.quote);
        }
    }
    Ok(Some(Fact::new(v, user(op, &words.join("; ")))))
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
    kind(k).name(lang)
}

/// Whether `name` is a default name of `k` (numbered or not, in either language).
fn defaulted(k: RoomKind, name: &str) -> bool {
    Lang::ALL.iter().any(|&l| {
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
        && matches!(&r.area_m2.source, Source::Assumption { reason }
        if crate::program::said_in_any_lang(reason, || {
            crate::data::defaults_texts().texts.bathrooms_reason.clone()
        }))
}

const RULE_WINGS: &str = "brief.wings_two_storeys";
const RULE_SETBACK: &str = "brief.setback_mm";
const RULE_BATHROOMS: &str = "brief.bedrooms_per_bathroom";

fn has_rule(a: &Assumption, rule: &str) -> bool {
    matches!(&a.source, Source::Default { rule: r } if r == rule)
}

/// Sets the assumption of `rule` to `text`, or removes it when `text` is none; the id
/// stays when only the text changes. Returns the assumption when it is new or changed.
pub(crate) fn assume(p: &mut Project, rule: &str, text: Option<String>) -> Option<Value> {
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

/// Applies the statements of one reply (journal line `op`) to the model. A name that
/// names the whole kind of its group ("living rooms" said of bedrooms) is no name, a
/// name of `same_names` is in the language of the brief, and bedrooms the model took for
/// living rooms are bedrooms (PR 3.12).
pub fn apply(p: &mut Project, f: &BriefFacts, op: u64, lang: Lang) -> Result<Applied, Conflict> {
    let mut named = f.clone();
    bedrooms_by_their_words(&mut named);
    for g in &mut named.rooms {
        if g.name
            .as_deref()
            .is_some_and(|n| crate::fallback::names_its_kind(g.kind, n))
        {
            g.name = None;
        }
        if let Some(n) = &g.name {
            g.name = Some(crate::fallback::name_in(n, lang));
        }
    }
    wings_by_their_words(&mut named, p);
    let f = &named;
    let levels = one("levels_count", &f.levels_count)?;
    let entry = one("entry_side", &f.entry_side)?;
    let plot = one("plot", &f.plot)?;
    let setback = one("setback_m", &f.setback_m)?;
    let total = one("total_area_m2", &f.total_area_m2)?;
    let footprint = footprint_wish(&f.footprint, p.brief.footprint.as_ref(), op)?;
    let roof = roof_wish(&f.roof, p.brief.roof.as_ref(), op)?;
    let style = one("style", &f.style)?;
    let budget = one("budget", &f.budget)?;
    let storey = one("storey_height_m", &f.storey_height_m)?;
    let occupants = one("occupants", &f.occupants)?;
    refusals_conflict(f)?;
    counts_conflict(f)?;

    // The program asked what fills the rest of the area before this reply (PR 3.15).
    let asked = crate::summary::missing(p)
        .questions
        .iter()
        .any(|q| q.field == crate::summary::AREA_FIELD);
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
    if let Some(wish) = footprint {
        // The middle part of a U has two storeys: nobody is asked how many.
        if wish.value.shape == FootprintShape::U && b.levels_count.is_none() {
            let rule = RULE_WINGS.to_string();
            b.levels_count = Some(Fact::new(2, Source::Default { rule }));
        }
        b.footprint = Some(wish);
    }
    if let Some(wish) = roof {
        b.roof = Some(wish);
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
    if let Some(s) = occupants {
        b.occupants = Some(Fact::new(s.value, user(op, &s.source.quote)));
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
    // "Larger rooms", the answer to the question on the rest of the area, is no wish of
    // its own: the assumption on the rest says it (PR 3.15).
    let larger = f
        .notes
        .iter()
        .any(|s| crate::program::says_larger(&s.value));
    for s in &f.notes {
        // Words to the program ("can we continue in English?") are no wish for the
        // house, unless they say something of it as well (PR 3.16).
        let quote = s.source.quote.trim();
        if sikkatu_model::lang::asks_for_a_language(quote)
            && crate::fallback::parse_fallback(quote).count() == 0
        {
            continue;
        }
        // A note goes into the summary and the explanations of the plans: one a reader
        // wrote in the letters of another language stays in the user's own words.
        let speaks = b.lang.unwrap_or(lang);
        let fits = |t: &str| sikkatu_model::lang::in_letters_of(speaks, t);
        let text = match s.value.trim() {
            t if !fits(t) && fits(quote) => quote,
            t => t,
        };
        if crate::program::says_larger(text) {
            continue;
        }
        // A tank or a piano is no wish of the plan: `loads.extra` writes it down (PR 4.8).
        if crate::fallback::only_heavy_things(quote) {
            continue;
        }
        if !text.is_empty() && !b.notes.iter().any(|x| x.value == text) {
            b.notes
                .push(Fact::new(text.to_string(), user(op, &s.source.quote)));
        }
    }
    if let Some(s) = plot {
        let (w, d) = (mm(s.value.width_m), mm(s.value.depth_m));
        let contour = vec![Xy::new(0, 0), Xy::new(w, 0), Xy::new(w, d), Xy::new(0, d)];
        // "25 by 40" of a plot whose contour is known says the same thing less exactly: the
        // contour stays (PR 4.8). `site.set` replaces it.
        if crate::plot::known_better(&p.site, &contour) {
            out.not_placed
                .push(format!("plot: \u{00ab}{}\u{00bb}", s.source.quote));
        } else {
            let was = p.site.boundary.as_ref().map(|b| b.value.clone());
            p.site.boundary = Some(Fact::new(contour, user(op, &s.source.quote)));
            crate::plot::keep_place(p, was.as_deref());
        }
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
    // The question on the rest of the area is asked once: a reply that says something
    // and leaves the rooms short of the house takes the rest as larger rooms (PR 3.15).
    if f.count() > 0 {
        out.assumptions
            .extend(crate::program::settle_rest(p, asked || larger));
    }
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

/// The setback of a plot nobody has named one for, and the country it is usual in: the one
/// the user has named or the plot lies in by its place on the map (PR 5.7). The language of
/// the user says nothing of where he builds.
fn setback_of(p: &Project) -> (i64, Option<String>) {
    let d = defaults();
    let own = |c: String| Some((*d.setback_by_country.get(&c)?, Some(c)));
    country_of(p).and_then(own).unwrap_or((d.setback_mm, None))
}

/// The country the user has named, else the one a borehole or the plot lies in by its place
/// on the map.
fn country_of(p: &Project) -> Option<String> {
    if let Some(c) = &p.design_settings.country {
        return Some(c.clone());
    }
    let mut holes = p.geology.boreholes.iter();
    let hole = holes.find_map(|b| Some((b.lat?.0, b.lon?.0)));
    let plot = || {
        let o = &p.site.utm_origin.as_ref()?.value;
        let south = o.hemisphere == Hemisphere::S;
        let (e, n) = (o.east_mm as f64 / 1000.0, o.north_mm as f64 / 1000.0);
        Some(inverse(o.zone, south, e, n))
    };
    let (lat, lon) = hole.or_else(plot)?;
    let there = crate::data::lands().iter().find(|l| l.holds(lat, lon));
    there.map(|l| l.country.clone())
}

/// The defaults the brief takes by itself: setbacks of a plot without them, bathrooms
/// of bedrooms without them, and the knowledge of an architect (`crate::program`: the
/// living room, the rooms of the size of the house). Returns the assumptions added or
/// changed.
pub fn defaults_of(p: &mut Project) -> Vec<Value> {
    let d = defaults();
    let mut out = Vec::new();
    // Setbacks: those of the country, once it is known (PR 5.7).
    let (setback, country) = setback_of(p);
    let sides = p.site.boundary.as_ref().map(|b| b.value.len());
    if let (Some(n), None) = (sides, &p.site.setbacks) {
        let rule = Source::Default {
            rule: RULE_SETBACK.to_string(),
        };
        p.site.setbacks = Some(Fact::new(vec![Mm(setback); n], rule));
    }
    let ours = p.site.setbacks.as_mut();
    let ours =
        ours.filter(|s| matches!(&s.source, Source::Default { rule } if rule == RULE_SETBACK));
    let text = ours.map(|s| {
        s.value.iter_mut().for_each(|m| *m = Mm(setback));
        let t = &crate::data::defaults_texts().texts;
        let mm = setback.to_string();
        match country.and_then(|c| t.countries.get(&c)) {
            Some(name) => t
                .setback_country
                .replace("{mm}", &mm)
                .replace("{country}", name),
            None => t.setback.replace("{mm}", &mm),
        }
    });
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
                    reason: crate::data::defaults_texts().texts.bathrooms_reason.clone(),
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
        crate::data::defaults_texts()
            .texts
            .bathrooms
            .replace("{n}", &want.to_string())
            .replace("{per}", &d.bedrooms_per_bathroom.to_string())
    });
    out.extend(assume(p, RULE_BATHROOMS, text));
    // The knowledge of an architect: the living room, the rooms of the size of the house.
    let lang = brief_lang(p).unwrap_or(Lang::Ru);
    out.extend(crate::program::architect(p, lang));
    name_rooms(p, None);
    drop_dangling(p);
    out
}

/// The brief in another language `l` (PR 3.17): `brief.lang`, the rooms named by their
/// kind named in `l`, the assumptions of the defaults written in `l` (the call must be in
/// `l`). Names the user gave stay as they are. Returns the assumptions written anew.
pub fn speak(p: &mut Project, l: Lang) -> Vec<Value> {
    p.brief.lang = Some(l);
    name_rooms(p, Some(l));
    defaults_of(p)
}

/// Gives every room without a name of the user the name of its kind, numbered within
/// its kind when there are several. `lang` is the language of the reply; without one
/// the language of the names already there is kept.
pub(crate) fn name_rooms(p: &mut Project, lang: Option<Lang>) {
    let lang = lang.unwrap_or_else(|| sikkatu_model::lang::of_project(p));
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
    // One name of the user for several rooms (the owner's "living rooms" for three
    // bedrooms) is numbered within it, as names of a kind are (PR 3.12).
    let mut by_name: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (i, r) in p.brief.program.iter().enumerate() {
        if !r.name.trim().is_empty() && !defaulted(r.kind, &r.name) {
            by_name.entry(fold(r.name.trim())).or_default().push(i);
        }
    }
    for idx in by_name.values().filter(|v| v.len() > 1) {
        let mut idx = idx.clone();
        idx.sort_by(|&a, &b| p.brief.program[a].id.cmp(&p.brief.program[b].id));
        let base = p.brief.program[idx[0]].name.trim().to_string();
        for (n, &i) in idx.iter().enumerate() {
            p.brief.program[i].name = format!("{base} {}", n + 1);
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

/// The language of the brief: `brief.lang`, else that of the names of its rooms
/// (a project of an older schema).
fn brief_lang(p: &Project) -> Option<Lang> {
    if p.brief.lang.is_some() {
        return p.brief.lang;
    }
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
    // A room the brief assumed by itself is the user's once they name it: a room added
    // for the size of the house keeps its areas, by the rule that added it (PR 3.13).
    if matches!(r.area_m2.source, Source::Assumption { .. }) {
        r.area_m2 = match crate::program::adopted_source(r) {
            Some(source) => Fact::new(r.area_m2.value.clone(), source),
            None => Fact::new(area_default(r.kind), rule_of(r.kind)),
        };
    }
    if let Some(n) = g.name.as_ref().filter(|n| !n.trim().is_empty()) {
        r.name = n.trim().to_string();
    }
    if let Some(n) = g.floor {
        r.level = ProgramLevel::Index(n.saturating_sub(1));
    }
    // A room of kind `other` no one gave an area for takes the usual areas of its name (a
    // gym of 25 m2, not 6) and the kind's again when its name no longer names one
    // (PR 3.15).
    if r.kind == RoomKind::Other
        && matches!(&r.area_m2.source, Source::Default { rule }
            if rule.starts_with(crate::program::RULE_NAMED) || *rule == format!("room_kinds.{}", kind_key(r.kind)))
    {
        let (a, source) = crate::program::usual_area(r.kind, &r.name);
        r.area_m2 = Fact::new(a, source);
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
                sides: None,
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
        if let Some(n) = gl.sides {
            v.sides = Some(n);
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

/// A group of bathrooms (or toilets) that belong to bedrooms. A bedroom "with its own
/// bathroom" says it of the bedroom, not of a bathroom: the bathrooms say it themselves.
fn own_bath(g: &RoomSaid) -> bool {
    g.ensuite == Some(true) && matches!(g.kind, RoomKind::Bathroom | RoomKind::Toilet)
}

/// A group with neither storey nor name: of the whole kind.
fn is_plain(g: &RoomSaid) -> bool {
    g.floor.is_none() && g.name.is_none()
}

/// A group with a storey and no name: the rooms of the kind on one storey.
fn is_storey(g: &RoomSaid) -> bool {
    g.floor.is_some() && g.name.is_none()
}

/// The rooms the counted groups of one kind make together, `plain` ones or those of
/// a storey.
fn counted_sum(counted: &[&RoomSaid], which: fn(&RoomSaid) -> bool) -> u32 {
    counted
        .iter()
        .filter(|g| which(g))
        .map(|g| u32::from(g.count.unwrap_or(1)))
        .sum()
}

/// Whether the counted groups of one kind name a whole number and the storeys of its rooms
/// (the owner's "three rooms ... two of them upstairs ... the other one downstairs", read
/// as three groups): groups of a storey under a group with neither storey nor name.
fn parts(counted: &[&RoomSaid]) -> bool {
    counted.iter().any(|g| is_plain(g)) && counted.iter().any(|g| is_storey(g))
}

/// How many rooms each counted group of one kind makes. Groups add up; but when the
/// storeys are parts of a whole number, the groups of a storey make theirs first and the
/// groups of the whole only the rest. A group with a name always adds its rooms.
fn makers<'a>(counted: &[&'a RoomSaid]) -> Vec<(&'a RoomSaid, u8)> {
    let count = |g: &RoomSaid| g.count.unwrap_or(1);
    if !parts(counted) {
        return counted.iter().map(|g| (*g, count(g))).collect();
    }
    let mut rest = counted_sum(counted, is_plain).saturating_sub(counted_sum(counted, is_storey));
    let mut out: Vec<(&RoomSaid, u8)> = counted
        .iter()
        .filter(|g| !is_plain(g))
        .map(|g| (*g, count(g)))
        .collect();
    for g in counted.iter().filter(|g| is_plain(g)) {
        let n = rest.min(u32::from(count(g)));
        rest -= n;
        out.push((*g, u8::try_from(n).unwrap_or(u8::MAX)));
    }
    out
}

/// The storeys of a whole number that hold more rooms than it: `brief-conflict`.
fn counts_conflict(f: &BriefFacts) -> Result<(), Conflict> {
    let mut kinds: Vec<RoomKind> = Vec::new();
    for g in &f.rooms {
        if !kinds.contains(&g.kind) {
            kinds.push(g.kind);
        }
    }
    for k in kinds {
        let counted: Vec<&RoomSaid> = f
            .rooms
            .iter()
            .filter(|g| g.kind == k && g.count.is_some() && g.of_them.is_none())
            .collect();
        if !parts(&counted) {
            continue;
        }
        let whole = counted_sum(&counted, is_plain);
        let storeys = counted_sum(&counted, is_storey);
        if storeys > whole {
            let quotes: Vec<String> = counted
                .iter()
                .filter(|g| is_plain(g) || is_storey(g))
                .map(|g| format!("\u{00ab}{}\u{00bb}", g.source.quote))
                .collect();
            return Err(Conflict {
                field: "rooms",
                detail: format!(
                    "rooms: {} {whole} in all, {storeys} by storeys: {}",
                    kind_key(k),
                    quotes.join(", ")
                ),
            });
        }
    }
    Ok(())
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
    // The words of the reply that name one room alone, by room: a bedroom and a
    // bathroom named in the same words belong together.
    let mut alone: BTreeMap<SpcId, Vec<String>> = BTreeMap::new();
    for k in kinds {
        // A kind named again is wanted again.
        p.brief.refused_rooms.retain(|x| x.value != k);
        let counted: Vec<&RoomSaid> = f
            .rooms
            .iter()
            .filter(|g| g.kind == k && g.count.is_some() && g.of_them.is_none())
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
            let makers = makers(&counted);
            // The one group of the whole number, when the storeys are parts of it: what it
            // says holds for every room, what a storey says for its own.
            let plain: Vec<&RoomSaid> = counted.iter().copied().filter(|g| is_plain(g)).collect();
            let whole = (parts(&counted) && plain.len() == 1).then(|| plain[0]);
            for (g, n) in makers {
                for _ in 0..n {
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
                    let said = whole.filter(|w| !std::ptr::eq(*w, g));
                    for g in said.into_iter().chain([g]) {
                        lay(&mut r, g, op);
                        if own_bath(g) && !ensuite.contains(&r.id) {
                            ensuite.push(r.id.clone());
                        }
                    }
                    if n == 1 {
                        alone
                            .entry(r.id.clone())
                            .or_default()
                            .push(g.source.quote.clone());
                    }
                    p.brief.program.push(r);
                }
            }
        }
        // Words about rooms of the kind without how many, in the order of the reply. A part
        // of those counted (`of_them`) takes so many rooms: of its name or storey, or of no
        // storey yet when it names one, and among them those other parts of the reply took
        // least ("one of the rooms upstairs ... the other one": a bathroom an earlier part
        // put upstairs is not "the other" one), those already there before those it moves
        // there, then ones nothing marks; it adds rooms only when the kind has fewer. Words
        // without a number go on the rooms of the name, else of the storey, else on all of
        // them; one is added when there are none.
        let mut taken: Vec<SpcId> = Vec::new();
        for g in f.rooms.iter().filter(|g| g.kind == k && g.count.is_none()) {
            let of_kind: Vec<usize> = (0..p.brief.program.len())
                .filter(|&i| p.brief.program[i].kind == k)
                .collect();
            let fits = |i: usize| {
                let r = &p.brief.program[i];
                match (&g.name, g.floor) {
                    (Some(n), _) => named(r, n),
                    (None, Some(_)) => on_floor(r, g.floor),
                    (None, None) => false,
                }
            };
            let free = |i: &usize| {
                let r = &p.brief.program[*i];
                r.name.is_empty() || defaulted(r.kind, &r.name)
            };
            if let Some(n) = g.of_them {
                let rank = |i: usize| {
                    let r = &p.brief.program[i];
                    let times = taken.iter().filter(|t| **t == r.id).count();
                    let unmarked = free(&i) && matches!(r.level, ProgramLevel::Any(_));
                    let movable = g.name.is_none()
                        && g.floor.is_some()
                        && matches!(r.level, ProgramLevel::Any(_));
                    (!(fits(i) || movable), times, !fits(i), !unmarked, !free(&i))
                };
                let mut order: Vec<usize> = of_kind.clone();
                order.sort_by_key(|&i| rank(i));
                let mut targets: Vec<usize> = order.into_iter().take(usize::from(n)).collect();
                while targets.len() < usize::from(n) {
                    let id = SpcId::new(next(p, "spc"));
                    p.brief.program.push(fresh(id, k));
                    targets.push(p.brief.program.len() - 1);
                }
                let one = targets.len() == 1;
                for i in targets {
                    lay(&mut p.brief.program[i], g, op);
                    taken.push(p.brief.program[i].id.clone());
                    if own_bath(g) {
                        ensuite.push(p.brief.program[i].id.clone());
                    }
                    if one {
                        alone
                            .entry(p.brief.program[i].id.clone())
                            .or_default()
                            .push(g.source.quote.clone());
                    }
                }
                continue;
            }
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
            let one = targets.len() == 1;
            for i in targets {
                lay(&mut p.brief.program[i], g, op);
                if own_bath(g) {
                    ensuite.push(p.brief.program[i].id.clone());
                }
                if one {
                    alone
                        .entry(p.brief.program[i].id.clone())
                        .or_default()
                        .push(g.source.quote.clone());
                }
            }
        }
    }
    p.brief.program.sort_by(|a, b| a.id.cmp(&b.id));
    // The living room the brief assumes is there before the links: "a door from the
    // bathroom to the gallery" finds it.
    crate::program::ensure_living(p);
    ensuites(p, &ensuite, &alone, out);
    links(p, f, op, out);
    name_rooms(p, Some(lang));
    drop_dangling(p);
}

/// Whether two quotes of one reply are the same words, one within the other: the words
/// that name one room alone and those that name another alone ("the other room upstairs,
/// the one with the plain bathroom, looks to the front" and "the other room upstairs, the
/// one with the plain bathroom"). Twelve letters at least, so that a word or two shared
/// by chance do not count.
fn same_words(a: &str, b: &str) -> bool {
    let norm = |s: &str| {
        s.to_lowercase()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    };
    let (a, b) = (norm(a), norm(b));
    let (short, long) = if a.chars().count() <= b.chars().count() {
        (a, b)
    } else {
        (b, a)
    };
    short.chars().count() >= 12 && long.contains(&short)
}

/// Each bathroom said to belong to a bedroom and not yet belonging to one gets a bedroom
/// without one. First the bathrooms named alone in the words that name a bedroom alone
/// get that bedroom (the words of the reply, `alone`). Then the others, never with a
/// bedroom whose words set it apart while another is free ("one of the rooms" and "the
/// other room"): a bedroom of their storey first, and among them one the user named (a
/// master bedroom is the one with its own bathroom), else the first. A bathroom of no storey goes on the storey of its
/// bedroom: its door opens from it.
fn ensuites(
    p: &mut Project,
    baths: &[SpcId],
    alone: &BTreeMap<SpcId, Vec<String>>,
    out: &mut Applied,
) {
    let words = |id: &SpcId| alone.get(id).map_or(&[][..], Vec::as_slice);
    for b in baths {
        let Some(bath) = p.brief.program.iter().find(|r| r.id == *b) else {
            continue;
        };
        if bath.ensuite_of.is_some() || words(b).is_empty() {
            continue;
        }
        let level = bath.level.clone();
        let taken: Vec<SpcId> = p
            .brief
            .program
            .iter()
            .filter_map(|r| r.ensuite_of.clone())
            .collect();
        let fits: Vec<(SpcId, ProgramLevel)> = p
            .brief
            .program
            .iter()
            .filter(|r| r.kind == RoomKind::Bedroom && !taken.contains(&r.id))
            .filter(|r| {
                matches!(level, ProgramLevel::Any(_))
                    || matches!(r.level, ProgramLevel::Any(_))
                    || r.level == level
            })
            .filter(|r| {
                words(&r.id)
                    .iter()
                    .any(|w| words(b).iter().any(|q| same_words(w, q)))
            })
            .map(|r| (r.id.clone(), r.level.clone()))
            .collect();
        if let [(bed, storey)] = fits.as_slice() {
            if let Some(r) = p.brief.program.iter_mut().find(|r| r.id == *b) {
                r.ensuite_of = Some(bed.clone());
                if matches!(r.level, ProgramLevel::Any(_)) {
                    r.level = storey.clone();
                }
            }
        }
    }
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
        // A bedroom whose words set it apart from the bathroom's ("the other room" and
        // "one of the rooms") is not its pair while another is free (PR 3.12).
        let apart = |r: &ProgramRoom| {
            words(&r.id)
                .iter()
                .any(|w| words(b).iter().any(|q| crate::fallback::contrast(w, q)))
        };
        let near: Vec<&ProgramRoom> = free.iter().copied().filter(|r| !apart(r)).collect();
        let free = if near.is_empty() { free } else { near };
        let same = |r: &&&ProgramRoom| matches!(level, ProgramLevel::Index(_)) && r.level == level;
        let own = |r: &&&ProgramRoom| !r.name.is_empty() && !defaulted(r.kind, &r.name);
        let pick = free
            .iter()
            .find(|r| same(r) && own(r))
            .or_else(|| free.iter().find(same))
            .or_else(|| free.iter().find(own))
            .or_else(|| free.first())
            .map(|r| (r.id.clone(), r.level.clone()));
        match pick {
            Some((bed, storey)) => {
                if let Some(r) = p.brief.program.iter_mut().find(|r| r.id == *b) {
                    r.ensuite_of = Some(bed);
                    if matches!(r.level, ProgramLevel::Any(_)) {
                        r.level = storey;
                    }
                }
            }
            None => out
                .not_placed
                .push(format!("ensuite {}: no bedroom without one", b.as_str())),
        }
    }
}

/// The rooms of kind `k` of storey `floor`, or, when none is there and the brief has one
/// room of the kind with no storey yet, that one: it goes on the storey the words name
/// ("a door from the bathroom downstairs to the gallery downstairs" puts the living room
/// downstairs, PR 3.12).
fn of_floor(p: &mut Project, k: RoomKind, floor: Option<u8>) -> Vec<usize> {
    let on: Vec<usize> = (0..p.brief.program.len())
        .filter(|&i| p.brief.program[i].kind == k && on_floor(&p.brief.program[i], floor))
        .collect();
    let Some(n) = floor.filter(|_| on.is_empty()) else {
        return on;
    };
    let all: Vec<usize> = (0..p.brief.program.len())
        .filter(|&i| p.brief.program[i].kind == k)
        .collect();
    match all.as_slice() {
        [i] if matches!(p.brief.program[*i].level, ProgramLevel::Any(_)) => {
            p.brief.program[*i].level = ProgramLevel::Index(n.saturating_sub(1));
            vec![*i]
        }
        _ => Vec::new(),
    }
}

/// A counted group the model read as living rooms whose words name bedrooms and not the
/// living room ("with 3 living rooms" in the Russian sense, where a living room is one to
/// sleep in) is bedrooms, and so are the parts of it (`of_them`) and the links whose
/// words name bedrooms; words of the living room ("a so-called second light") stay its
/// own (PR 3.12).
fn bedrooms_by_their_words(f: &mut BriefFacts) {
    use crate::fallback::says_bedrooms;
    let counted = f.rooms.iter().any(|g| {
        g.kind == RoomKind::Living
            && g.count.is_some()
            && g.of_them.is_none()
            && says_bedrooms(&g.source.quote)
    });
    if !counted {
        return;
    }
    for g in &mut f.rooms {
        let whole = g.count.is_some() && g.of_them.is_none() && says_bedrooms(&g.source.quote);
        if g.kind == RoomKind::Living && (whole || g.of_them.is_some()) {
            g.kind = RoomKind::Bedroom;
        }
    }
    for l in &mut f.links {
        if says_bedrooms(&l.source.quote) {
            if l.a == RoomKind::Living {
                l.a = RoomKind::Bedroom;
            }
            if l.b == RoomKind::Living {
                l.b = RoomKind::Bedroom;
            }
        }
    }
}

/// Rooms of kind `a` (of storey `a_floor` when given) get their link to rooms of kind `b`
/// (of storey `b_floor`): to every one of them when apart, else to the one on their own
/// storey, else the first.
fn links(p: &mut Project, f: &BriefFacts, op: u64, out: &mut Applied) {
    for l in &f.links {
        // A room the words of a link name is there, unless refused: "the kitchen next to
        // the living room" names a kitchen the reading left out of the rooms (PR 3.12).
        // Not a hall, a corridor or a stair: the plan makes those.
        for k in [l.a, l.b] {
            let made_by_plan = matches!(k, RoomKind::Hall | RoomKind::Corridor | RoomKind::Stair);
            let refused = p.brief.refused_rooms.iter().any(|x| x.value == k);
            if l.a != l.b
                && !made_by_plan
                && !refused
                && !p.brief.program.iter().any(|r| r.kind == k)
            {
                let id = SpcId::new(next(p, "spc"));
                p.brief.program.push(fresh(id, k));
            }
        }
        let tos: Vec<(SpcId, ProgramLevel)> = if l.a == l.b {
            Vec::new()
        } else {
            of_floor(p, l.b, l.b_floor)
                .into_iter()
                .map(|i| {
                    (
                        p.brief.program[i].id.clone(),
                        p.brief.program[i].level.clone(),
                    )
                })
                .collect()
        };
        let froms: Vec<usize> = if tos.is_empty() {
            Vec::new()
        } else {
            of_floor(p, l.a, l.a_floor)
        };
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
    use sikkatu_model::{Facade, Side, Timestamp, Title, UtmOrigin, Uuid, YardWish};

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
            of_them: None,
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

    /// A roof is said in pieces, over several replies (PR 5.7): each changes what it names,
    /// the rest stays, and the summary says all of it.
    #[test]
    fn a_roof_is_put_together_from_what_is_said_of_it() {
        use RoofPart::*;
        let mut p = project();
        let mut op = 0;
        let mut say = |p: &mut Project, said: &[(RoofSaid, &str)]| {
            op += 1;
            let mut f = BriefFacts::default();
            let of = |(r, q): &(RoofSaid, &str)| Said::new(r.clone(), q);
            f.roof = said.iter().map(of).collect();
            apply(p, &f, op, Lang::En).map(|a| a.facts_added)
        };
        let any = |what, n| RoofSaid::of(RoofWishKind::Any).and(what, n);
        let roof = |p: &Project| p.brief.roof.clone().unwrap();
        let line = |p: &Project| {
            sikkatu_model::lang::with(Lang::En, || {
                let lines = crate::summary::state_lines(p);
                let roof = lines.iter().find(|l| l.starts_with("Roof")).cloned();
                roof.unwrap()
            })
        };
        assert_eq!(line(&p), "Roof not named, shed by default.");
        say(&mut p, &[(RoofSaid::of(RoofWishKind::Hip), "a hip roof")]).unwrap();
        assert_eq!(line(&p), "Roof: hip.");
        let mut slope = any(EdgeSlopeDeg, Some(20.0));
        slope.slope_deg = Some(35.0);
        let eaves = any(OverhangM, Some(0.6));
        say(
            &mut p,
            &[(slope, "35, at the edges 20"), (eaves, "eaves 60 cm")],
        )
        .unwrap();
        let r = roof(&p);
        assert_eq!(r.value.kind, RoofWishKind::Hip);
        assert_eq!(r.value.overhang_mm, Some(Mm(600)));
        assert_eq!(
            r.source,
            user(2, "a hip roof; 35, at the edges 20; eaves 60 cm")
        );
        assert_eq!(
            line(&p),
            "Roof: hip, a slope of 35\u{b0}, 20\u{b0} along the edges, eaves 0.6 m beyond the wall."
        );
        // Shorter still, no higher than so much; then the same again changes nothing.
        let low = [(
            any(ShortEaves, None).and(TopM, Some(8.0)),
            "shorter, to 8 m",
        )];
        say(&mut p, &low).unwrap();
        let r = roof(&p);
        assert_eq!(
            (r.value.overhang_mm, r.value.eaves),
            (None, Some(EavesWish::Short))
        );
        assert_eq!(r.value.top_mm, Some(Mm(8_000)));
        assert!(say(&mut p, &low).unwrap().is_empty());
        assert_eq!(roof(&p), r);
        // One slope again; a flat roof has none of it; any roof is any.
        say(&mut p, &[(any(OneSlope, None), "one slope")]).unwrap();
        assert_eq!(
            (roof(&p).value.edge, roof(&p).value.slope_deg),
            (None, Some(Deg(35.0)))
        );
        say(&mut p, &[(RoofSaid::of(RoofWishKind::Flat), "flat")]).unwrap();
        assert_eq!(roof(&p).value.slope_deg, None);
        say(&mut p, &[(RoofSaid::of(RoofWishKind::Any), "any roof")]).unwrap();
        assert_eq!(roof(&p).value, RoofWish::of(RoofWishKind::Any));
        // Two that do not agree are the user's to settle.
        for (a, b) in [
            (any(OneSlope, None), any(GentleEdges, None)),
            (any(ShortEaves, None), any(LongEaves, None)),
            (any(TopM, Some(8.0)), any(TopM, Some(9.0))),
            (
                RoofSaid::of(RoofWishKind::Hip),
                RoofSaid::of(RoofWishKind::Gable),
            ),
        ] {
            let c = say(&mut p, &[(a, "one"), (b, "another")]).unwrap_err();
            assert_eq!(c.field, "roof");
        }
    }

    /// The outline of the house is said in pieces too (PR 5.7): a limit stays when a shape is
    /// named, a yard makes an L, a rectangle has none; two shapes at once are the user's to
    /// settle.
    #[test]
    fn the_outline_is_put_together_from_what_is_said_of_it() {
        let mut p = project();
        let mut op = 0;
        let mut say = |p: &mut Project, said: &[(FootprintSaid, &str)]| {
            op += 1;
            let f = BriefFacts {
                footprint: said.iter().map(|(v, q)| Said::new(v.clone(), q)).collect(),
                ..BriefFacts::default()
            };
            apply(p, &f, op, Lang::En).map(|a| a.facts_added)
        };
        let of = |max_area_m2, shape, yard| FootprintSaid {
            max_area_m2,
            max_side_m: None,
            shape,
            yard,
        };
        let line = |p: &Project| {
            sikkatu_model::lang::with(Lang::En, || {
                let lines = crate::summary::state_lines(p);
                lines.into_iter().find(|l| l.starts_with("Shape"))
            })
        };
        say(
            &mut p,
            &[(of(Some(150.0), None, None), "no more than 150 m2")],
        )
        .unwrap();
        assert_eq!(line(&p), None);
        say(
            &mut p,
            &[(of(None, None, Some(YardWish::Sun)), "a yard to the sun")],
        )
        .unwrap();
        let f = p.brief.footprint.clone().unwrap();
        assert_eq!(f.value.max_area_m2, Some(Real(150.0)));
        assert_eq!(f.value.shape, FootprintShape::L);
        assert_eq!(f.source, user(2, "no more than 150 m2; a yard to the sun"));
        assert_eq!(
            line(&p).unwrap(),
            "Shape of the house: an L, the yard to the sun."
        );
        let rect = of(None, Some(FootprintShape::Rect), None);
        say(&mut p, &[(rect.clone(), "a rectangle")]).unwrap();
        let v = p.brief.footprint.clone().unwrap().value;
        assert_eq!((v.shape, v.yard), (FootprintShape::Rect, None));
        assert_eq!(line(&p).unwrap(), "Shape of the house: a rectangle.");
        assert!(say(&mut p, &[(rect.clone(), "a rectangle")])
            .unwrap()
            .is_empty());
        let l = of(None, Some(FootprintShape::L), None);
        let c = say(&mut p, &[(rect, "a rectangle"), (l, "an L")]).unwrap_err();
        assert_eq!(c.field, "footprint");
    }

    /// A U is told part by part (PR 5.7): the storeys are those of its bar, the flat roofs of the
    /// wings are terraces and no wish for its roof, and nobody is asked how many storeys it has.
    #[test]
    fn a_house_with_two_wings_is_told_in_parts() {
        let shape = |s| FootprintSaid {
            max_area_m2: None,
            max_side_m: None,
            shape: Some(s),
            yard: None,
        };
        let mut p = project();
        let mut f = BriefFacts::default();
        f.footprint.push(Said::new(shape(FootprintShape::U), "a U"));
        f.levels_count.push(Said::new(2, "the bar has two storeys"));
        f.levels_count.push(Said::new(1, "the wings one"));
        let hip = RoofSaid::of(RoofWishKind::Hip);
        let flat = RoofSaid::of(RoofWishKind::Flat);
        f.roof.push(Said::new(hip, "under a hip roof"));
        f.roof.push(Said::new(flat, "a flat roof to walk on"));
        apply(&mut p, &f, 1, Lang::En).unwrap();
        assert_eq!(p.brief.levels_count.as_ref().unwrap().value, 2);
        assert_eq!(p.brief.roof.as_ref().unwrap().value.kind, RoofWishKind::Hip);
        // Its terraces are paved as he says next, and the roof stays.
        let mut f = BriefFacts::default();
        let boards = RoofSaid::of(RoofWishKind::Any).and(RoofPart::TerraceDecking, None);
        f.roof.push(Said::new(boards, "boards on the terraces"));
        apply(&mut p, &f, 2, Lang::En).unwrap();
        let roof = &p.brief.roof.as_ref().unwrap().value;
        assert_eq!(roof.kind, RoofWishKind::Hip);
        assert_eq!(roof.paving, Some(sikkatu_model::Paving::Decking));
        // The shape alone is a house of two storeys.
        let mut p = project();
        let mut f = BriefFacts::default();
        f.footprint.push(Said::new(shape(FootprintShape::U), "a U"));
        apply(&mut p, &f, 1, Lang::En).unwrap();
        assert_eq!(p.brief.levels_count.as_ref().unwrap().value, 2);
        // Another shape is told as before: two numbers of storeys are the user's to settle.
        let mut p = project();
        let mut f = BriefFacts::default();
        f.levels_count.push(Said::new(2, "two storeys"));
        f.levels_count.push(Said::new(1, "one storey"));
        assert!(apply(&mut p, &f, 1, Lang::En).is_err());
    }

    /// The shape of the house is asked for where an L is worth it, before the roof over it
    /// (PR 5.7).
    #[test]
    fn the_shape_of_a_large_one_storey_house_is_asked_for() {
        let asked = |storeys: u8, area: f64, shape: Option<FootprintShape>| -> Vec<String> {
            let mut p = project();
            let mut f = BriefFacts::default();
            f.levels_count.push(Said::new(storeys, "storeys"));
            f.total_area_m2.push(Said::new(area, "area"));
            f.entry_side.push(Said::new(Side::S, "south"));
            f.plot.push(Said::new(
                crate::facts::Plot {
                    width_m: 30.0,
                    depth_m: 40.0,
                },
                "30 by 40 m",
            ));
            f.rooms.push(group(RoomKind::Bedroom, 3, "three bedrooms"));
            if let Some(s) = shape {
                f.footprint.push(Said::new(
                    FootprintSaid {
                        max_area_m2: None,
                        max_side_m: None,
                        shape: Some(s),
                        yard: None,
                    },
                    "shape",
                ));
            }
            apply(&mut p, &f, 1, Lang::En).unwrap();
            let q = crate::summary::missing(&p).questions;
            q.into_iter().map(|q| q.field).collect()
        };
        let has = |v: Vec<String>| {
            let at = |f: &str| v.iter().position(|x| x == f);
            assert!(at("shape").is_none_or(|a| at("roof").is_some_and(|b| a < b)));
            at("shape").is_some()
        };
        assert!(has(asked(1, 160.0, None)));
        assert!(!has(asked(1, 100.0, None)));
        assert!(!has(asked(2, 160.0, None)));
        // One of two storeys where wings are worth it, and then what their terraces are of.
        assert!(has(asked(2, 200.0, None)));
        assert!(!has(asked(3, 300.0, None)));
        let paved = |v: Vec<String>| v.iter().any(|x| x == "paving");
        assert!(!paved(asked(2, 200.0, None)));
        assert!(paved(asked(2, 200.0, Some(FootprintShape::U))));
        assert!(!has(asked(1, 160.0, Some(FootprintShape::L))));
        assert!(!has(asked(1, 160.0, Some(FootprintShape::Any))));
    }

    /// The setback of a plot nobody has named is that of its country, once the user names the
    /// country or the plot is on the map; the language of the user says nothing (PR 5.7).
    #[test]
    fn the_setback_is_that_of_the_country() {
        let mut p = project();
        p.brief.lang = Some(Lang::Ru);
        let mut f = BriefFacts::default();
        f.plot.push(Said::new(
            crate::facts::Plot {
                width_m: 20.0,
                depth_m: 30.0,
            },
            "20 by 30 m",
        ));
        apply(&mut p, &f, 1, Lang::Ru).unwrap();
        let now = |p: &Project| {
            let s = p.site.setbacks.clone().unwrap();
            let told = p
                .brief
                .assumptions
                .iter()
                .find(|a| has_rule(a, RULE_SETBACK));
            (s.value[0].0, told.map(|a| a.text.clone()))
        };
        let (mm, common) = now(&p);
        assert_eq!(mm, 2000);
        p.design_settings.country = Some("ru".into());
        defaults_of(&mut p);
        let (mm, told) = now(&p);
        assert_eq!(mm, 3000);
        assert_ne!(told, common);
        p.design_settings.country = Some("th".into());
        defaults_of(&mut p);
        assert_eq!(now(&p).0, 2000);
        assert_ne!(now(&p).1, common);
        // By the place on the map: by Moscow, on Phuket and in Mexico, whose is not known.
        p.design_settings.country = None;
        let source = Source::Assumption {
            reason: "test".into(),
        };
        let mut at = |zone, east_m: i64, north_m: i64| {
            let there = UtmOrigin {
                zone,
                hemisphere: Hemisphere::N,
                east_mm: east_m * 1000,
                north_mm: north_m * 1000,
                grid_angle_deg: Default::default(),
            };
            p.site.utm_origin = Some(Fact::new(there, source.clone()));
            defaults_of(&mut p);
            (now(&p).0, now(&p).1 == common)
        };
        assert_eq!(at(37, 413_000, 6_180_000), (3000, false));
        assert_eq!(at(47, 430_000, 870_000), (2000, false));
        assert_eq!(at(14, 486_000, 2_148_000), (2000, true));
        p.site.utm_origin = None;
        // What the user names stays.
        let mut f = BriefFacts::default();
        f.setback_m.push(Said::new(4.0, "4 m"));
        apply(&mut p, &f, 2, Lang::Ru).unwrap();
        p.design_settings.country = Some("ru".into());
        defaults_of(&mut p);
        assert_eq!(now(&p), (4000, None));
    }

    /// The program asks for the roof once it knows what it cannot do without, and not when it
    /// has been told (PR 5.7).
    #[test]
    fn the_roof_is_asked_for() {
        let mut p = project();
        let asked = |p: &Project| -> Vec<String> {
            let q = crate::summary::missing(p).questions;
            q.into_iter().map(|q| q.field).collect()
        };
        assert!(!asked(&p).contains(&"roof".to_string()));
        let mut f = BriefFacts::default();
        f.levels_count.push(Said::new(1, "one storey"));
        f.total_area_m2.push(Said::new(100.0, "100 m2"));
        f.plot.push(Said::new(
            Plot {
                width_m: 20.0,
                depth_m: 30.0,
            },
            "20 by 30",
        ));
        f.entry_side.push(Said::new(Side::S, "south"));
        f.rooms.push(group(RoomKind::Bedroom, 2, "two bedrooms"));
        apply(&mut p, &f, 1, Lang::En).unwrap();
        assert_eq!(asked(&p).last().unwrap(), "roof");
        assert!(crate::summary::missing(&p).blocking.is_empty());
        let mut f = BriefFacts::default();
        let hip = RoofSaid::of(RoofWishKind::Hip);
        f.roof.push(Said::new(hip, "a hip roof"));
        apply(&mut p, &f, 2, Lang::En).unwrap();
        assert!(!asked(&p).contains(&"roof".to_string()));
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
            sides: None,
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
        // Four bedrooms: three as they were, one more (spc-7 is the living room the
        // brief assumed).
        let mut f = BriefFacts::default();
        f.rooms.push(group(RoomKind::Bedroom, 4, "four bedrooms"));
        apply(&mut p, &f, 4, Lang::En).unwrap();
        assert_eq!(
            ids(&p, RoomKind::Bedroom),
            ["spc-1", "spc-2", "spc-3", "spc-8"]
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
        assert_eq!(
            kinds,
            [RoomKind::Bedroom, RoomKind::Bedroom, RoomKind::Living]
        );
        assert!(p.brief.features.is_empty());
        assert_eq!(p.brief.refused_rooms.len(), 2);
        assert_eq!(p.brief.refused_features[0].value, "pool");
        // No bathroom is assumed for the bedrooms of a brief that refused them; the living
        // room is.
        let rules: Vec<&Source> = p.brief.assumptions.iter().map(|a| &a.source).collect();
        assert_eq!(
            rules,
            [&Source::Default {
                rule: crate::program::RULE_LIVING.to_string()
            }]
        );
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
        assert!(names(&p).iter().all(|n| [
            RoomKind::Bedroom,
            RoomKind::Bathroom,
            RoomKind::Living
        ]
        .iter()
        .any(|&k| n.starts_with(default_name(k, Lang::Ru)))));
    }

    /// Words with no field of their own, the storey height, a second light, and an area
    /// named for a room of a sketch, which keeps its contour (PR 3.12).
    #[test]
    fn every_word_has_its_place() {
        let mut p = project();
        let mut f = BriefFacts::default();
        f.notes.push(Said::new("a lift".to_string(), "with a lift"));
        f.storey_height_m.push(Said::new(3.3, "storeys of 3.3 m"));
        f.occupants.push(Said::new(4, "a couple with two children"));
        f.rooms.push(RoomSaid {
            double_height: Some(true),
            ..about(RoomKind::Living, "a second light")
        });
        apply(&mut p, &f, 1, Lang::En).unwrap();
        assert_eq!(p.brief.notes[0].value, "a lift");
        assert_eq!(p.brief.storey_height_mm.as_ref().unwrap().value, Mm(3300));
        assert_eq!(p.brief.occupants.as_ref().unwrap().value, 4);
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

    /// Words to the program about the language are no wish for the house; a wish that names
    /// a language stays; a note written in other letters than the project speaks becomes
    /// the user's own words (PR 3.16).
    #[test]
    fn a_request_to_the_program_is_no_note() {
        let notes = |lang: Lang, value: &str, quote: &str| -> Vec<String> {
            let mut p = project();
            p.brief.lang = Some(lang);
            let mut f = BriefFacts::default();
            f.notes.push(Said::new(value.to_string(), quote));
            apply(&mut p, &f, 2, lang).unwrap();
            p.brief.notes.iter().map(|n| n.value.clone()).collect()
        };
        for (lang, quote) in [
            (Lang::EsMx, "Can we continue in English, please?"),
            (Lang::En, "\u{41f}\u{43e}\u{433}\u{43e}\u{432}\u{43e}\u{440}\u{438}\u{43c} \u{43f}\u{43e}-\u{440}\u{443}\u{441}\u{441}\u{43a}\u{438}"),
            (Lang::En, "\u{8bf7}\u{7528}\u{4e2d}\u{6587}\u{56de}\u{7b54}"),
            (Lang::En, "\u{e04}\u{e38}\u{e22}\u{e40}\u{e1b}\u{e47}\u{e19}\u{e20}\u{e32}\u{e29}\u{e32}\u{e44}\u{e17}\u{e22}\u{e44}\u{e14}\u{e49}\u{e44}\u{e2b}\u{e21}"),
            (Lang::En, "\u{bf}Seguimos en espa\u{f1}ol, por favor? Contesta en espa\u{f1}ol"),
        ] {
            assert_eq!(notes(lang, "a note", quote), Vec::<String>::new(), "{quote}");
        }
        for quote in [
            "a facade in English style",
            "a kitchen where we speak English with the children",
            "a big library",
        ] {
            assert_eq!(notes(Lang::En, quote, quote), [quote]);
        }
        // The reader wrote Russian into an English brief.
        let russian = "\u{43f}\u{43e}\u{43b}\u{430}\u{43a}\u{440}\u{430}";
        assert_eq!(
            notes(Lang::En, russian, "on a half-acre lot"),
            ["on a half-acre lot"]
        );
        assert_eq!(notes(Lang::Ru, russian, "half an acre"), [russian]);
    }

    /// The rooms of the owner's description of 18 December as the model read them with the
    /// template of version 6: three rooms in all, then two of them upstairs and one
    /// downstairs, each a group with its count. Storeys under a whole number are its parts:
    /// three bedrooms, not six (PR 3.12).
    #[test]
    fn storeys_under_a_whole_number_are_its_parts() {
        let mut p = project();
        let mut f = BriefFacts::default();
        let at_least = |kind, area, quote| RoomSaid {
            area_m2: Some(area),
            area_bound: Some(AreaBound::AtLeast),
            ..about(kind, quote)
        };
        f.rooms.push(group(RoomKind::Bedroom, 3, "with 3 rooms"));
        f.rooms.push(RoomSaid {
            ensuite: Some(true),
            ..group(RoomKind::Bathroom, 3, "each room its own bathroom")
        });
        f.rooms.push(RoomSaid {
            floor: Some(2),
            ..group(RoomKind::Bedroom, 2, "two rooms upstairs")
        });
        f.rooms.push(RoomSaid {
            double_height: Some(true),
            ..about(RoomKind::Living, "a second light")
        });
        f.rooms.push(RoomSaid {
            floor: Some(1),
            ..group(RoomKind::Bedroom, 1, "the other room downstairs")
        });
        f.rooms.push(RoomSaid {
            floor: Some(1),
            ensuite: Some(true),
            ..about(RoomKind::Bathroom, "its bathroom has two doors")
        });
        f.rooms.push(at_least(
            RoomKind::Bathroom,
            10.0,
            "bathrooms of at least 10",
        ));
        f.rooms
            .push(at_least(RoomKind::Bedroom, 25.0, "rooms of at least 25"));
        f.rooms.push(RoomSaid {
            floor: Some(1),
            ..at_least(RoomKind::Kitchen, 20.0, "a kitchen downstairs")
        });
        f.rooms.push(RoomSaid {
            floor: Some(1),
            daylight: Some(false),
            ..about(
                RoomKind::Bathroom,
                "the bathroom downstairs without windows",
            )
        });
        f.links.push(LinkSaid {
            a_floor: Some(1),
            ..link(
                RoomKind::Bathroom,
                RoomKind::Living,
                AdjacencyRule::Must,
                None,
            )
        });
        f.links.push(LinkSaid {
            a_floor: Some(1),
            ..link(
                RoomKind::Kitchen,
                RoomKind::Bedroom,
                AdjacencyRule::Avoid,
                Some(1),
            )
        });
        apply(&mut p, &f, 1, Lang::En).unwrap();
        let of = |k: RoomKind| -> Vec<&ProgramRoom> {
            p.brief.program.iter().filter(|r| r.kind == k).collect()
        };
        let bedrooms = of(RoomKind::Bedroom);
        let storeys: Vec<&ProgramLevel> = bedrooms.iter().map(|r| &r.level).collect();
        assert_eq!(storeys, [&floor(2), &floor(2), &floor(1)]);
        assert!(bedrooms.iter().all(|r| r.area_m2.value.min.0 == 25.0));
        let baths = of(RoomKind::Bathroom);
        assert_eq!(baths.len(), 3);
        assert!(baths.iter().all(|r| r.area_m2.value.min.0 == 10.0));
        // Every bathroom belongs to a bedroom of its storey, one bedroom each.
        let mut owners: Vec<&str> = Vec::new();
        for b in &baths {
            let bed = room(&p, b.ensuite_of.as_ref().unwrap().as_str());
            assert_eq!(bed.level, b.level, "{}", b.id.as_str());
            owners.push(bed.id.as_str());
        }
        owners.sort_unstable();
        owners.dedup();
        assert_eq!(owners.len(), 3);
        // The bathroom downstairs: no windows, a door to the living room.
        let down: Vec<&&ProgramRoom> = baths.iter().filter(|r| r.level == floor(1)).collect();
        assert_eq!(down.len(), 1);
        assert!(!down[0].daylight.as_ref().unwrap().value);
        let living = of(RoomKind::Living)[0];
        assert!(living.double_height.as_ref().unwrap().value);
        assert_eq!(down[0].adjacent[0].to, living.id);
        // The kitchen keeps apart from the bedroom downstairs only.
        let kitchen = of(RoomKind::Kitchen)[0];
        let apart: Vec<&str> = kitchen.adjacent.iter().map(|a| a.to.as_str()).collect();
        assert_eq!(apart, [bedrooms[2].id.as_str()]);
        // Storeys holding more than the whole number: a conflict.
        let mut f = BriefFacts::default();
        f.rooms.push(group(RoomKind::Bedroom, 3, "three bedrooms"));
        for fl in [1, 2] {
            f.rooms.push(RoomSaid {
                floor: Some(fl),
                ..group(RoomKind::Bedroom, 2, "two")
            });
        }
        assert_eq!(apply(&mut p, &f, 2, Lang::En).unwrap_err().field, "rooms");
    }

    /// `of_them` speaks of so many of the rooms counted: one of three bedrooms is the
    /// nursery, one of the rooms upstairs and the other one are two rooms; a named group
    /// with a count adds its rooms; an ensuite bathroom goes to the master bedroom and its
    /// storey (PR 3.12).
    #[test]
    fn of_them_speaks_of_rooms_already_counted() {
        let mut p = project();
        let part = |n: u8, quote| RoomSaid {
            of_them: Some(n),
            ..about(RoomKind::Bedroom, quote)
        };
        let mut f = BriefFacts::default();
        f.rooms.push(group(RoomKind::Bedroom, 3, "three bedrooms"));
        f.rooms.push(RoomSaid {
            name: Some("Nursery".into()),
            ..part(1, "one of them a nursery")
        });
        f.rooms.push(RoomSaid {
            floor: Some(2),
            ..part(2, "two of them upstairs")
        });
        apply(&mut p, &f, 1, Lang::En).unwrap();
        let names: Vec<(&str, &ProgramLevel)> = p
            .brief
            .program
            .iter()
            .filter(|r| r.kind == RoomKind::Bedroom)
            .map(|r| (r.name.as_str(), &r.level))
            .collect();
        assert_eq!(names.len(), 3, "{names:?}");
        assert_eq!(names[0].0, "Nursery");
        // The two upstairs are not the nursery: rooms nothing marks go first.
        assert_eq!(*names[0].1, ProgramLevel::Any(AnyLevel::Any));
        assert_eq!((names[1].1, names[2].1), (&floor(2), &floor(2)));
        // One of the rooms upstairs has windows to the floor, the other one a view: two
        // rooms, not the same one twice.
        let mut f = BriefFacts::default();
        for (q, share) in [("one of the rooms upstairs", 0.5), ("the other one", 0.7)] {
            let mut g = RoomSaid {
                floor: Some(2),
                ..part(1, q)
            };
            g.glazing = Some(GlazingSaid {
                share: Some(share),
                to_floor: None,
                operation: None,
                side: None,
                sides: None,
                source: Quote::new(q),
            });
            f.rooms.push(g);
        }
        apply(&mut p, &f, 2, Lang::En).unwrap();
        let shares: Vec<Option<f64>> = p
            .brief
            .program
            .iter()
            .filter(|r| r.kind == RoomKind::Bedroom)
            .map(|r| r.glazing.as_ref().and_then(|g| g.value.share.map(|s| s.0)))
            .collect();
        assert_eq!(shares, [None, Some(0.5), Some(0.7)]);
        // Two bedrooms and a nursery, each with a count: three.
        let mut p = project();
        let mut f = BriefFacts::default();
        f.rooms.push(group(RoomKind::Bedroom, 2, "two bedrooms"));
        f.rooms.push(RoomSaid {
            name: Some("Nursery".into()),
            ..group(RoomKind::Bedroom, 1, "and a nursery")
        });
        apply(&mut p, &f, 1, Lang::En).unwrap();
        let beds = p
            .brief
            .program
            .iter()
            .filter(|r| r.kind == RoomKind::Bedroom);
        assert_eq!(beds.count(), 3);
        // The ensuite of a master bedroom.
        let mut p = project();
        let mut f = BriefFacts::default();
        f.rooms.push(RoomSaid {
            floor: Some(2),
            ..group(RoomKind::Bedroom, 2, "upstairs two bedrooms")
        });
        f.rooms.push(RoomSaid {
            floor: Some(2),
            name: Some("Master bedroom".into()),
            ..group(RoomKind::Bedroom, 1, "the master bedroom")
        });
        f.rooms.push(group(RoomKind::Bathroom, 2, "two bathrooms"));
        f.rooms.push(RoomSaid {
            of_them: Some(1),
            ensuite: Some(true),
            ..about(RoomKind::Bathroom, "one of them an ensuite")
        });
        apply(&mut p, &f, 1, Lang::En).unwrap();
        let baths: Vec<&ProgramRoom> = p
            .brief
            .program
            .iter()
            .filter(|r| r.kind == RoomKind::Bathroom)
            .collect();
        assert_eq!(baths.len(), 2);
        let ensuite: Vec<&&ProgramRoom> = baths.iter().filter(|r| r.ensuite_of.is_some()).collect();
        assert_eq!(ensuite.len(), 1);
        let master = room(&p, ensuite[0].ensuite_of.as_ref().unwrap().as_str());
        assert_eq!(master.name, "Master bedroom");
        assert_eq!(ensuite[0].level, floor(2));
    }

    /// The owner's house of 500 m2 as the model read it on 18 December, the bedrooms
    /// "each with its own bathroom": the living room is assumed before the links, so the
    /// door from the bathroom downstairs to the gallery finds it; a bedroom said to have
    /// its bathroom belongs to none; rooms usual for a large house are added while the
    /// largest areas fall short; what still falls short is asked (PR 3.12).
    #[test]
    fn an_architect_adds_what_a_house_of_its_size_holds() {
        use crate::program::{is_assumed_living, RULE_LIVING, RULE_ROOMS};
        let mut p = project();
        let mut f = BriefFacts::default();
        f.total_area_m2.push(Said::new(500.0, "about 500 m2"));
        f.rooms.push(RoomSaid {
            area_m2: Some(25.0),
            area_bound: Some(AreaBound::AtLeast),
            ensuite: Some(true),
            ..group(RoomKind::Bedroom, 3, "3 rooms, each with its bathroom")
        });
        f.rooms.push(RoomSaid {
            area_m2: Some(10.0),
            area_bound: Some(AreaBound::AtLeast),
            ensuite: Some(true),
            ..group(RoomKind::Bathroom, 3, "bathrooms of at least 10")
        });
        for (n, fl) in [(2, 2), (1, 1)] {
            f.rooms.push(RoomSaid {
                of_them: Some(n),
                floor: Some(fl),
                ..about(RoomKind::Bedroom, "of them")
            });
        }
        f.rooms.push(RoomSaid {
            of_them: Some(1),
            floor: Some(1),
            daylight: Some(false),
            ..about(
                RoomKind::Bathroom,
                "the bathroom downstairs without windows",
            )
        });
        f.rooms.push(RoomSaid {
            floor: Some(1),
            area_m2: Some(20.0),
            area_bound: Some(AreaBound::AtLeast),
            ..group(RoomKind::Kitchen, 1, "a kitchen downstairs")
        });
        f.links.push(LinkSaid {
            a_floor: Some(1),
            ..link(
                RoomKind::Bathroom,
                RoomKind::Living,
                AdjacencyRule::Must,
                None,
            )
        });
        let a = apply(&mut p, &f, 1, Lang::En).unwrap();
        assert!(a.not_placed.is_empty(), "{:?}", a.not_placed);
        let living = p
            .brief
            .program
            .iter()
            .find(|r| r.kind == RoomKind::Living)
            .unwrap();
        assert!(is_assumed_living(living));
        let l = &living.area_m2.value;
        assert_eq!((l.min.0, l.target.0, l.max.0), (24.0, 40.0, 90.0));
        let down = p
            .brief
            .program
            .iter()
            .find(|r| r.kind == RoomKind::Bathroom && r.level == floor(1))
            .unwrap();
        assert_eq!(down.adjacent[0].to, living.id);
        let id = living.id.clone();
        // Bedrooms belong to no bedroom; every bathroom to one of its storey.
        for r in &p.brief.program {
            match r.kind {
                RoomKind::Bedroom => assert!(r.ensuite_of.is_none()),
                RoomKind::Bathroom => {
                    let bed = room(&p, r.ensuite_of.as_ref().unwrap().as_str());
                    assert_eq!(bed.level, r.level);
                }
                _ => {}
            }
        }
        // The rooms of a large house, in order, all of them: still short. No guest
        // toilet: the bathroom downstairs opens to the living room.
        let added: Vec<&str> = p
            .brief
            .program
            .iter()
            .filter(|r| matches!(r.area_m2.source, Source::Assumption { .. }))
            .filter(|r| r.kind != RoomKind::Living)
            .map(|r| r.name.as_str())
            .collect();
        assert_eq!(
            added,
            ["Plant room", "Storage", "Study", "Laundry", "Wardrobe"]
        );
        let rules: Vec<String> = p
            .brief
            .assumptions
            .iter()
            .filter_map(|a| match &a.source {
                Source::Default { rule } => Some(rule.clone()),
                _ => None,
            })
            .collect();
        assert!(
            rules.contains(&RULE_LIVING.to_string()) && rules.contains(&RULE_ROOMS.to_string())
        );
        // Asked after the blocking fields (the plot, the entry), never blocking itself.
        let m = crate::summary::missing(&p);
        assert_eq!(m.other[0].field, crate::summary::AREA_FIELD);
        let (q, _, options) = crate::program::area_question(&p).unwrap();
        assert!(q.contains("500"), "{q}");
        assert_eq!(options.len(), 4);
        assert!(crate::summary::summary(&p).contains("500"));
        // No study: it goes and stays out.
        let mut f = BriefFacts::default();
        f.refused_rooms
            .push(Said::new(RoomKind::Office, "no study"));
        apply(&mut p, &f, 2, Lang::En).unwrap();
        assert!(p.brief.program.iter().all(|r| r.kind != RoomKind::Office));
        // A living room named by the user: the same room, the user's now, with the areas
        // of a large house.
        let mut f = BriefFacts::default();
        f.rooms.push(RoomSaid {
            double_height: Some(true),
            ..about(RoomKind::Living, "a second light")
        });
        apply(&mut p, &f, 3, Lang::En).unwrap();
        let living = room(&p, id.as_str());
        assert!(!is_assumed_living(living));
        assert!(living.double_height.is_some());
        assert_eq!(living.area_m2.value.target.0, 40.0);
        assert!(!p
            .brief
            .assumptions
            .iter()
            .any(|a| matches!(&a.source, Source::Default { rule } if rule == RULE_LIVING)));
        // The plant room named by the user: the user's now, with the areas the house
        // added it with, by the rule that added it, not those of any utility room
        // (PR 3.13).
        let mut f = BriefFacts::default();
        f.rooms.push(RoomSaid {
            name: Some("Plant room".into()),
            ..about(RoomKind::Utility, "the plant room")
        });
        apply(&mut p, &f, 4, Lang::En).unwrap();
        let plant = p
            .brief
            .program
            .iter()
            .find(|r| r.name == "Plant room")
            .unwrap();
        let a = &plant.area_m2.value;
        assert_eq!((a.min.0, a.target.0, a.max.0), (6.0, 8.0, 12.0));
        assert_eq!(
            plant.area_m2.source,
            Source::Default {
                rule: format!("{RULE_ROOMS}.technical")
            }
        );
    }

    /// A small house gets its living room and nothing more; a house too small for its
    /// rooms gets no living room and a question; a large house of ensuite bedrooms gets a
    /// guest toilet; a house of a sketch gets nothing (PR 3.12).
    #[test]
    fn the_size_of_the_house_decides() {
        let kinds =
            |p: &Project| -> Vec<RoomKind> { p.brief.program.iter().map(|r| r.kind).collect() };
        let house = |m2: f64, bedrooms: u8, ensuite: bool| {
            let mut p = project();
            let mut f = BriefFacts::default();
            f.total_area_m2.push(Said::new(m2, "the area"));
            f.rooms.push(group(RoomKind::Bedroom, bedrooms, "bedrooms"));
            f.rooms.push(RoomSaid {
                ensuite: Some(ensuite),
                ..group(
                    RoomKind::Bathroom,
                    if ensuite { bedrooms } else { 1 },
                    "bathrooms",
                )
            });
            f.rooms.push(group(RoomKind::Kitchen, 1, "a kitchen"));
            apply(&mut p, &f, 1, Lang::En).unwrap();
            p
        };
        let p = house(60.0, 2, false);
        assert!(kinds(&p).contains(&RoomKind::Living));
        assert_eq!(p.brief.program.len(), 5);
        assert!(crate::program::area_question(&p).is_none());
        // Four bedrooms in 40 m2.
        let p = house(40.0, 4, false);
        assert!(!kinds(&p).contains(&RoomKind::Living));
        let m = crate::summary::missing(&p);
        assert_eq!(m.other[0].field, crate::summary::AREA_FIELD);
        let (q, _, _) = crate::program::area_question(&p).unwrap();
        assert!(q.contains("40"), "{q}");
        // Four ensuite bedrooms in 450 m2: a guest toilet among the rooms added.
        let p = house(450.0, 4, true);
        let toilet = p.brief.program.iter().find(|r| r.kind == RoomKind::Toilet);
        assert_eq!(toilet.unwrap().name, "Guest toilet");
        // A sketch: the rooms of its contours only.
        let mut p = house(400.0, 4, true);
        p.brief.program[0].contour = Some("2A".into());
        defaults_of(&mut p);
        assert!(!kinds(&p).contains(&RoomKind::Living));
        assert!(!kinds(&p).contains(&RoomKind::Toilet));
        assert!(crate::program::balance(&p).is_none());
    }

    /// The owner's description as his model read it with the template of version 7: the
    /// bedrooms named by the owner's word for them, "each with its own bathroom", two of
    /// them upstairs, the other downstairs, and then "the other room upstairs" with its
    /// window. Three bedrooms numbered (the owner's word names the kind, so they keep its
    /// name), the window on one of those upstairs, no bedroom belonging to a bedroom
    /// (PR 3.12).
    #[test]
    fn the_owners_answer_of_template_7() {
        let mut p = project();
        let mut f = BriefFacts::default();
        f.rooms.push(RoomSaid {
            name: Some("Room".into()),
            ensuite: Some(true),
            ..group(RoomKind::Bedroom, 3, "3 rooms, each with its bathroom")
        });
        for (n, fl) in [(2, 2), (1, 1)] {
            f.rooms.push(RoomSaid {
                of_them: Some(n),
                floor: Some(fl),
                ..about(RoomKind::Bedroom, "of them")
            });
        }
        let mut g = RoomSaid {
            of_them: Some(1),
            floor: Some(2),
            ..about(RoomKind::Bedroom, "the other room upstairs")
        };
        g.glazing = Some(GlazingSaid {
            share: None,
            to_floor: Some(true),
            operation: None,
            side: Some(Facade::Front),
            sides: None,
            source: Quote::new("a window to the floor"),
        });
        f.rooms.push(g);
        f.rooms.push(RoomSaid {
            ensuite: Some(true),
            ..group(RoomKind::Bathroom, 3, "3 bathrooms")
        });
        let a = apply(&mut p, &f, 1, Lang::En).unwrap();
        assert!(a.not_placed.is_empty(), "{:?}", a.not_placed);
        let beds: Vec<&ProgramRoom> = p
            .brief
            .program
            .iter()
            .filter(|r| r.kind == RoomKind::Bedroom)
            .collect();
        let names: Vec<&str> = beds.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["Bedroom 1", "Bedroom 2", "Bedroom 3"]);
        let levels: Vec<&ProgramLevel> = beds.iter().map(|r| &r.level).collect();
        assert_eq!(levels, [&floor(2), &floor(2), &floor(1)]);
        let glass: Vec<bool> = beds.iter().map(|r| r.glazing.is_some()).collect();
        assert_eq!(glass, [true, false, false]);
        assert!(beds.iter().all(|r| r.ensuite_of.is_none()));
        let baths = p
            .brief
            .program
            .iter()
            .filter(|r| r.kind == RoomKind::Bathroom);
        assert!(baths.clone().count() == 3 && baths.clone().all(|r| r.ensuite_of.is_some()));
    }

    /// The owner's model read his description in the live dialogue that reached the
    /// variants (`tests/answers/b20-window-pairs.json`) without the part of "the plain
    /// bathroom": the bathroom with the window "of one of the rooms" upstairs and "the
    /// other room" upstairs with its window are set apart by their words, so the two
    /// windows go to different pairs of a bedroom and its bathroom (PR 3.12).
    #[test]
    fn the_other_room_is_not_the_pair_of_one_of_them() {
        let f: BriefFacts =
            serde_json::from_str(include_str!("../../tests/answers/b20-window-pairs.json"))
                .unwrap();
        let mut p = project();
        apply(&mut p, &f, 1, Lang::Ru).unwrap();
        let of = |k: RoomKind| -> Vec<&ProgramRoom> {
            p.brief.program.iter().filter(|r| r.kind == k).collect()
        };
        let lit_bed: Vec<&ProgramRoom> = of(RoomKind::Bedroom)
            .into_iter()
            .filter(|r| r.glazing.is_some())
            .collect();
        let lit_bath: Vec<&ProgramRoom> = of(RoomKind::Bathroom)
            .into_iter()
            .filter(|r| r.glazing.is_some())
            .collect();
        assert_eq!((lit_bed.len(), lit_bath.len()), (1, 1));
        assert_eq!(lit_bed[0].level, floor(2));
        assert_eq!(lit_bath[0].level, floor(2));
        let owner = lit_bath[0].ensuite_of.as_ref().unwrap();
        assert_ne!(owner, &lit_bed[0].id, "the windows are in different pairs");
        assert_eq!(room(&p, owner.as_str()).level, floor(2));
        let mut owners: Vec<&SpcId> = of(RoomKind::Bathroom)
            .into_iter()
            .filter_map(|b| b.ensuite_of.as_ref())
            .collect();
        owners.sort();
        owners.dedup();
        assert_eq!(owners.len(), 3, "every bedroom with its own bathroom");
    }

    /// The owner's model once read his "3 living rooms" (in Russian, rooms to sleep in)
    /// as living rooms (`tests/answers/b20-living-rooms.json`, the live dialogue of 19
    /// December): they are three bedrooms with a bathroom each, the window to the floor on
    /// one upstairs, and the second light stays the living room's (PR 3.12).
    #[test]
    fn bedrooms_taken_for_living_rooms_are_bedrooms() {
        let f: BriefFacts =
            serde_json::from_str(include_str!("../../tests/answers/b20-living-rooms.json"))
                .unwrap();
        let mut p = project();
        apply(&mut p, &f, 1, Lang::Ru).unwrap();
        let of = |k: RoomKind| -> Vec<&ProgramRoom> {
            p.brief.program.iter().filter(|r| r.kind == k).collect()
        };
        let beds = of(RoomKind::Bedroom);
        assert_eq!(beds.len(), 3);
        assert_eq!(beds.iter().filter(|r| r.level == floor(2)).count(), 2);
        assert_eq!(beds.iter().filter(|r| r.level == floor(1)).count(), 1);
        let lit: Vec<&&ProgramRoom> = beds.iter().filter(|r| r.glazing.is_some()).collect();
        assert_eq!(lit.len(), 1);
        assert_eq!(lit[0].level, floor(2));
        let living = of(RoomKind::Living);
        assert_eq!(living.len(), 1);
        assert!(living[0].double_height.as_ref().is_some_and(|d| d.value));
        let baths = of(RoomKind::Bathroom);
        assert_eq!(baths.len(), 3);
        let mut owners: Vec<&SpcId> = baths.iter().filter_map(|b| b.ensuite_of.as_ref()).collect();
        owners.sort();
        owners.dedup();
        assert_eq!(owners.len(), 3, "every bedroom with its own bathroom");
    }

    /// A link names its rooms: "the kitchen next to the living room" with no kitchen in
    /// the rooms of the reading (as the owner's model once read b10) adds the kitchen and
    /// places the link; a refused room or a corridor is not added (PR 3.12).
    #[test]
    fn a_link_names_its_rooms() {
        let mut p = project();
        let mut f = BriefFacts::default();
        f.rooms.push(RoomSaid {
            area_m2: Some(30.0),
            ..group(RoomKind::Living, 1, "a big living room of 30 metres")
        });
        f.links.push(LinkSaid {
            source: Quote::new("the kitchen next to the living room"),
            ..link(
                RoomKind::Kitchen,
                RoomKind::Living,
                AdjacencyRule::Prefer,
                None,
            )
        });
        f.links.push(LinkSaid {
            source: Quote::new("the bathroom off the corridor"),
            ..link(
                RoomKind::Bathroom,
                RoomKind::Corridor,
                AdjacencyRule::Must,
                None,
            )
        });
        f.refused_rooms
            .push(Said::new(RoomKind::Office, "no study"));
        f.links.push(LinkSaid {
            source: Quote::new("the study away from the kitchen"),
            ..link(
                RoomKind::Office,
                RoomKind::Kitchen,
                AdjacencyRule::Avoid,
                None,
            )
        });
        let a = apply(&mut p, &f, 1, Lang::En).unwrap();
        let kitchen: Vec<&ProgramRoom> = p
            .brief
            .program
            .iter()
            .filter(|r| r.kind == RoomKind::Kitchen)
            .collect();
        assert_eq!(kitchen.len(), 1);
        assert!(kitchen[0]
            .adjacent
            .iter()
            .any(|l| l.rel == AdjacencyRule::Prefer));
        assert!(!p
            .brief
            .program
            .iter()
            .any(|r| matches!(r.kind, RoomKind::Corridor | RoomKind::Office)));
        assert_eq!(a.not_placed.len(), 2, "{:?}", a.not_placed);
    }

    /// A name that names the whole kind is no name: "living rooms" said of bedrooms (in
    /// Russian, in the plural as the owner's model wrote it) leaves them Bedroom 1-3; a
    /// name of a room stays, in the language of the brief (PR 3.12).
    #[test]
    fn a_word_of_the_kind_is_no_name() {
        let mut p = project();
        let mut f = BriefFacts::default();
        let rooms = "\u{0416}\u{0438}\u{043b}\u{044b}\u{0435} \u{043a}\u{043e}\u{043c}\u{043d}\u{0430}\u{0442}\u{044b}";
        f.rooms.push(RoomSaid {
            name: Some(rooms.into()),
            ..group(RoomKind::Bedroom, 3, "3 living rooms")
        });
        f.rooms.push(RoomSaid {
            name: Some("Nursery".into()),
            ..group(RoomKind::Bedroom, 1, "and a nursery")
        });
        apply(&mut p, &f, 1, Lang::En).unwrap();
        let mut names: Vec<&str> = p
            .brief
            .program
            .iter()
            .filter(|r| r.kind == RoomKind::Bedroom)
            .map(|r| r.name.as_str())
            .collect();
        names.sort_unstable();
        assert_eq!(names, ["Bedroom 1", "Bedroom 2", "Bedroom 3", "Nursery"]);
        // In an English brief the Russian name of a master bedroom is the English one.
        let mut q = project();
        let mut g = BriefFacts::default();
        g.rooms.push(RoomSaid {
            name: Some(
                "\u{0425}\u{043e}\u{0437}\u{044f}\u{0439}\u{0441}\u{043a}\u{0430}\u{044f} \u{0441}\u{043f}\u{0430}\u{043b}\u{044c}\u{043d}\u{044f}"
                    .into(),
            ),
            ..group(RoomKind::Bedroom, 1, "a master bedroom")
        });
        apply(&mut q, &g, 1, Lang::En).unwrap();
        assert_eq!(q.brief.program[0].name, "Master bedroom");
    }

    /// The live dialogue of 19 December on the owner's description: the door from the
    /// bathroom downstairs to "the gallery downstairs" finds the living room, which has no
    /// storey yet, and puts it downstairs; the bathroom that opens to it serves guests, so
    /// no guest toilet is added; and a reading that says nothing ("yes, all right")
    /// leaves the brief as it is, every time: the guest toilet the architect added no
    /// longer took itself away at one reading and came back at the next (PR 3.12).
    #[test]
    fn the_brief_stays_as_it_is_when_nothing_is_said() {
        let mut p = project();
        let mut f = BriefFacts::default();
        f.total_area_m2
            .push(Said::new(500.0, "a house of about 500 square metres"));
        f.rooms.push(RoomSaid {
            floor: Some(1),
            ..group(RoomKind::Bedroom, 1, "the room downstairs")
        });
        f.rooms.push(RoomSaid {
            floor: Some(2),
            ..group(RoomKind::Bedroom, 2, "two rooms upstairs")
        });
        f.rooms.push(RoomSaid {
            ensuite: Some(true),
            ..group(RoomKind::Bathroom, 3, "3 bathrooms, each room with its own")
        });
        f.rooms.push(RoomSaid {
            double_height: Some(true),
            ..about(RoomKind::Living, "a so-called second light")
        });
        let door = "its bathroom has two doors, from the room and from the gallery";
        f.links.push(LinkSaid {
            a_floor: Some(1),
            source: Quote::new(door),
            ..link(
                RoomKind::Bathroom,
                RoomKind::Living,
                AdjacencyRule::Must,
                Some(1),
            )
        });
        let a = apply(&mut p, &f, 1, Lang::En).unwrap();
        assert!(a.not_placed.is_empty(), "{:?}", a.not_placed);
        let living = p
            .brief
            .program
            .iter()
            .find(|r| r.kind == RoomKind::Living)
            .unwrap();
        assert_eq!(living.level, floor(1));
        let living = living.id.clone();
        assert!(p
            .brief
            .program
            .iter()
            .any(|r| r.kind == RoomKind::Bathroom && r.adjacent.iter().any(|l| l.to == living)));
        assert!(!p.brief.program.iter().any(|r| r.kind == RoomKind::Toilet));
        // The study refused, a gym and a larger kitchen, then words of nothing.
        let mut g = BriefFacts::default();
        g.refused_rooms
            .push(Said::new(RoomKind::Office, "no study"));
        g.rooms.push(RoomSaid {
            name: Some("Gym".into()),
            ..group(RoomKind::Other, 1, "add a gym")
        });
        apply(&mut p, &g, 2, Lang::En).unwrap();
        let mut k = BriefFacts::default();
        k.rooms.push(RoomSaid {
            area_m2: Some(25.0),
            area_bound: Some(AreaBound::AtLeast),
            ..about(RoomKind::Kitchen, "a kitchen of at least 25 metres")
        });
        apply(&mut p, &k, 3, Lang::En).unwrap();
        let before = serde_json::to_value(&p.brief).unwrap();
        for op in 4..8 {
            apply(&mut p, &BriefFacts::default(), op, Lang::En).unwrap();
            assert_eq!(
                serde_json::to_value(&p.brief).unwrap(),
                before,
                "reading {op}"
            );
        }
        // Without the door to the gallery every bathroom belongs to a bedroom: the
        // architect adds a guest toilet, and it stays.
        let mut q = project();
        f.links.clear();
        apply(&mut q, &f, 1, Lang::En).unwrap();
        let toilets = |q: &Project| {
            q.brief
                .program
                .iter()
                .filter(|r| r.kind == RoomKind::Toilet)
                .count()
        };
        assert_eq!(toilets(&q), 1);
        let before = serde_json::to_value(&q.brief).unwrap();
        for op in 2..6 {
            apply(&mut q, &BriefFacts::default(), op, Lang::En).unwrap();
            assert_eq!(toilets(&q), 1, "reading {op}");
            assert_eq!(
                serde_json::to_value(&q.brief).unwrap(),
                before,
                "reading {op}"
            );
        }
    }

    /// A gym, a home cinema, a sauna the user names without an area take the usual areas
    /// of such a room, not the 6 m2 of a room of kind `other`; an area the user names wins,
    /// a name of no usual room keeps the areas of the kind; the options of the question on
    /// the rest of the area name the areas of their rooms (PR 3.15).
    #[test]
    fn a_gym_has_the_area_of_a_gym() {
        let mut p = project();
        let mut f = BriefFacts::default();
        for (name, quote) in [
            (
                "\u{0421}\u{043f}\u{043e}\u{0440}\u{0442}\u{0437}\u{0430}\u{043b}",
                "a gym",
            ),
            ("Home cinema", "a home cinema"),
            ("Sauna", "a sauna"),
            ("Den", "a den"),
        ] {
            f.rooms.push(RoomSaid {
                name: Some(name.into()),
                ..group(RoomKind::Other, 1, quote)
            });
        }
        f.rooms.push(RoomSaid {
            name: Some("Pool".into()),
            area_m2: Some(32.0),
            ..group(RoomKind::Other, 1, "a pool of 32 m2")
        });
        apply(&mut p, &f, 1, Lang::En).unwrap();
        let area = |p: &Project, name: &str| {
            let r = p.brief.program.iter().find(|r| r.name == name).unwrap();
            (r.area_m2.value.clone(), r.area_m2.source.clone())
        };
        let (gym, source) = area(
            &p,
            "\u{0421}\u{043f}\u{043e}\u{0440}\u{0442}\u{0437}\u{0430}\u{043b}",
        );
        assert_eq!((gym.min.0, gym.target.0, gym.max.0), (12.0, 25.0, 40.0));
        assert_eq!(
            source,
            Source::Default {
                rule: "house_program.named.gym".into()
            }
        );
        assert_eq!(area(&p, "Home cinema").0.target.0, 20.0);
        assert_eq!(area(&p, "Sauna").0.target.0, 8.0);
        assert_eq!(
            area(&p, "Den").0.target.0,
            kind(RoomKind::Other).area_m2.target
        );
        assert_eq!(area(&p, "Pool").0.target.0, 32.0);
        // A gym the brief knows by another name now: the areas of the kind again.
        let mut g = BriefFacts::default();
        g.rooms.push(RoomSaid {
            name: Some("Sauna".into()),
            ..about(RoomKind::Other, "the sauna")
        });
        apply(&mut p, &g, 2, Lang::En).unwrap();
        assert_eq!(area(&p, "Sauna").0.target.0, 8.0);
        // The options of the question: a guest bedroom of the areas of a bedroom, a gym
        // and a pool of their own, "larger rooms" without an area.
        let mut q = project();
        let mut h = BriefFacts::default();
        h.total_area_m2.push(Said::new(500.0, "500 m2"));
        h.rooms.push(group(RoomKind::Bedroom, 2, "two bedrooms"));
        apply(&mut q, &h, 1, Lang::En).unwrap();
        let (_, _, options) = crate::program::area_question(&q).unwrap();
        let areas: Vec<Option<f64>> = options
            .iter()
            .map(|o| o.value["area_m2"].as_f64())
            .collect();
        assert_eq!(
            areas,
            vec![
                Some(kind(RoomKind::Bedroom).area_m2.target),
                Some(25.0),
                Some(60.0),
                None
            ]
        );
        assert!(
            options[1].label.ends_with(" 25 \u{043c}\u{00b2}"),
            "{}",
            options[1].label
        );
        assert!(
            !options[3].label.contains("\u{043c}\u{00b2}"),
            "{}",
            options[3].label
        );
    }

    /// The question on the rest of the area of the house is asked once: after a reply that
    /// says something and leaves the rooms short, the rest is larger rooms, an assumption
    /// the summary names, and the question is not asked again; a plain reply changes
    /// nothing; rooms enough for the house take the assumption away (PR 3.15).
    #[test]
    fn the_rest_of_the_area_is_asked_once() {
        let asks = |p: &Project| {
            crate::summary::missing(p)
                .questions
                .iter()
                .any(|q| q.field == crate::summary::AREA_FIELD)
        };
        let mut p = project();
        let mut f = BriefFacts::default();
        f.total_area_m2.push(Said::new(500.0, "500 m2"));
        f.levels_count.push(Said::new(2, "two storeys"));
        f.rooms.push(group(RoomKind::Bedroom, 3, "three bedrooms"));
        apply(&mut p, &f, 1, Lang::En).unwrap();
        assert!(asks(&p));
        assert!(!crate::program::rest_assumed(&p));
        // Words of nothing: the brief as it was, the question still there.
        let before = serde_json::to_value(&p.brief).unwrap();
        apply(&mut p, &BriefFacts::default(), 2, Lang::En).unwrap();
        assert_eq!(serde_json::to_value(&p.brief).unwrap(), before);
        assert!(asks(&p));
        // A gym: still short, so the rest is larger rooms and the question is not asked.
        let mut g = BriefFacts::default();
        g.rooms.push(RoomSaid {
            name: Some("Gym".into()),
            ..group(RoomKind::Other, 1, "add a gym")
        });
        let a = apply(&mut p, &g, 3, Lang::En).unwrap();
        assert!(crate::program::rest_assumed(&p));
        assert!(!asks(&p));
        assert!(a
            .assumptions
            .iter()
            .any(|v| v["text"].as_str().is_some_and(|t| t.contains("500"))));
        let summary = crate::summary::summary(&p);
        let rest = &p
            .brief
            .assumptions
            .iter()
            .find(|a| matches!(&a.source, Source::Default { rule } if rule == crate::program::RULE_REST))
            .unwrap()
            .text;
        assert!(summary.contains(rest.as_str()), "{summary}");
        // A plot: the question stays away.
        let mut h = BriefFacts::default();
        h.plot.push(Said::new(
            Plot {
                width_m: 30.0,
                depth_m: 40.0,
            },
            "30 by 40",
        ));
        apply(&mut p, &h, 4, Lang::En).unwrap();
        assert!(!asks(&p));
        assert!(crate::program::rest_assumed(&p));
        // A pool large enough for the rest: the assumption goes.
        let mut k = BriefFacts::default();
        k.rooms.push(RoomSaid {
            name: Some("Pool".into()),
            area_m2: Some(250.0),
            area_bound: Some(AreaBound::AtLeast),
            ..group(RoomKind::Other, 1, "an indoor pool of at least 250 m2")
        });
        apply(&mut p, &k, 5, Lang::En).unwrap();
        assert!(!crate::program::rest_assumed(&p));
        assert!(!asks(&p));
        // "Larger rooms", the answer the question offers: the assumption, not a note.
        let mut q = project();
        apply(&mut q, &f, 1, Lang::En).unwrap();
        let mut l = BriefFacts::default();
        let label = crate::program::program_texts().short_options[3]
            .label
            .clone();
        l.notes.push(Said::new(label.clone(), &label));
        apply(&mut q, &l, 2, Lang::En).unwrap();
        assert!(q.brief.notes.is_empty());
        assert!(crate::program::rest_assumed(&q));
        assert!(!asks(&q));
    }

    /// The owner's model read his description with the template of version 8 (18
    /// December): the bathroom upstairs "of one of the rooms" has a window to the floor at
    /// the front, and "the other room upstairs, the one with the plain bathroom" has one
    /// too. Each part takes a bathroom no other part took, and the words that name the
    /// other room and its plain bathroom alone make them one pair: the two windows go to
    /// different pairs (PR 3.12).
    #[test]
    fn the_owners_answer_of_template_8() {
        let mut p = project();
        let mut f = BriefFacts::default();
        let window = |quote: &str| GlazingSaid {
            share: None,
            to_floor: Some(true),
            operation: None,
            side: Some(Facade::Front),
            sides: None,
            source: Quote::new(quote),
        };
        let other = "the other room upstairs, the one with the plain bathroom";
        f.rooms.push(RoomSaid {
            floor: Some(2),
            ..group(RoomKind::Bedroom, 2, "two rooms upstairs")
        });
        f.rooms.push(RoomSaid {
            floor: Some(1),
            ..group(RoomKind::Bedroom, 1, "the other room downstairs")
        });
        f.rooms.push(RoomSaid {
            area_m2: Some(25.0),
            area_bound: Some(AreaBound::AtLeast),
            ..about(RoomKind::Bedroom, "rooms at least 25 square metres")
        });
        f.rooms.push(RoomSaid {
            of_them: Some(1),
            floor: Some(2),
            glazing: Some(window("looks to the front through a window to the floor")),
            ..about(
                RoomKind::Bedroom,
                &format!("{other} looks to the front through a window to the floor"),
            )
        });
        f.rooms.push(RoomSaid {
            ensuite: Some(true),
            ..group(RoomKind::Bathroom, 3, "3 bathrooms, each room with its own")
        });
        f.rooms.push(RoomSaid {
            area_m2: Some(10.0),
            area_bound: Some(AreaBound::AtLeast),
            ..about(
                RoomKind::Bathroom,
                "bathrooms at least 10 square metres each",
            )
        });
        f.rooms.push(RoomSaid {
            of_them: Some(1),
            floor: Some(2),
            glazing: Some(window("a window to the floor at the front")),
            ..about(
                RoomKind::Bathroom,
                "the bathroom upstairs of one of the rooms has a window to the floor at the front",
            )
        });
        f.rooms.push(RoomSaid {
            of_them: Some(1),
            floor: Some(2),
            ..about(RoomKind::Bathroom, other)
        });
        f.rooms.push(RoomSaid {
            of_them: Some(1),
            floor: Some(1),
            daylight: Some(false),
            ..about(RoomKind::Bathroom, "the bathroom downstairs has no windows")
        });
        f.rooms.push(RoomSaid {
            double_height: Some(true),
            ..about(RoomKind::Living, "a so-called second light")
        });
        f.rooms.push(RoomSaid {
            floor: Some(1),
            area_m2: Some(20.0),
            area_bound: Some(AreaBound::AtLeast),
            ..group(RoomKind::Kitchen, 1, "the kitchen downstairs")
        });
        let door = "its bathroom has two doors, from the room and from the gallery";
        f.links.push(LinkSaid {
            a_floor: Some(1),
            source: Quote::new(door),
            ..link(
                RoomKind::Bathroom,
                RoomKind::Bedroom,
                AdjacencyRule::Must,
                Some(1),
            )
        });
        f.links.push(LinkSaid {
            a_floor: Some(1),
            source: Quote::new(door),
            ..link(
                RoomKind::Bathroom,
                RoomKind::Living,
                AdjacencyRule::Must,
                None,
            )
        });
        f.links.push(LinkSaid {
            a_floor: Some(1),
            ..link(
                RoomKind::Kitchen,
                RoomKind::Bedroom,
                AdjacencyRule::Avoid,
                Some(1),
            )
        });
        let a = apply(&mut p, &f, 1, Lang::En).unwrap();
        assert!(a.not_placed.is_empty(), "{:?}", a.not_placed);
        let of = |k: RoomKind| -> Vec<&ProgramRoom> {
            p.brief.program.iter().filter(|r| r.kind == k).collect()
        };
        let (beds, baths) = (of(RoomKind::Bedroom), of(RoomKind::Bathroom));
        assert_eq!(beds.len(), 3);
        assert_eq!(baths.len(), 3);
        let bath_of = |bed: &ProgramRoom| -> &ProgramRoom {
            let found: Vec<&&ProgramRoom> = baths
                .iter()
                .filter(|b| b.ensuite_of.as_ref() == Some(&bed.id))
                .collect();
            assert_eq!(found.len(), 1, "{}", bed.name);
            found[0]
        };
        // The bedroom with the window upstairs has the plain bathroom.
        let lit: Vec<&&ProgramRoom> = beds.iter().filter(|r| r.glazing.is_some()).collect();
        assert_eq!(lit.len(), 1);
        assert_eq!(lit[0].level, floor(2));
        let plain = bath_of(lit[0]);
        assert!(plain.glazing.is_none(), "{}", plain.name);
        assert_eq!(plain.level, floor(2));
        // The bathroom with the window belongs to the other bedroom upstairs.
        let glazed: Vec<&&ProgramRoom> = baths.iter().filter(|r| r.glazing.is_some()).collect();
        assert_eq!(glazed.len(), 1);
        assert_eq!(glazed[0].level, floor(2));
        let owner = room(&p, glazed[0].ensuite_of.as_ref().unwrap().as_str());
        assert_ne!(owner.id, lit[0].id);
        assert_eq!(owner.level, floor(2));
        // Downstairs: the bathroom without windows of the bedroom there, with its two doors.
        let low = beds.iter().find(|r| r.level == floor(1)).unwrap();
        let dark = bath_of(low);
        assert_eq!(dark.daylight.as_ref().map(|d| d.value), Some(false));
        assert_eq!(dark.level, floor(1));
        let living = of(RoomKind::Living)[0];
        assert!(living.double_height.as_ref().is_some_and(|d| d.value));
        let doors: Vec<&SpcId> = dark.adjacent.iter().map(|l| &l.to).collect();
        assert!(
            doors.contains(&&low.id) && doors.contains(&&living.id),
            "{doors:?}"
        );
        // What the dialogue is told the owner did not say: the area of the living room
        // (a default of its kind), not his areas, windows or second light.
        let ns = crate::summary::not_said(&p);
        let field =
            |r: &ProgramRoom, f: &str| format!("brief.program[{} {}].{f}", r.id.as_str(), r.name);
        assert_eq!(ns.len(), 1, "{ns:?}");
        assert_eq!(ns[0]["field"], field(living, "area_m2").as_str());
        assert_eq!(ns[0]["source"], "default");
        assert_eq!(ns[0]["rule"], "room_kinds.living");
        for e in &ns {
            let f = e["field"].as_str().unwrap();
            assert!(
                !f.contains(".glazing")
                    && !f.contains(".double_height")
                    && !f.contains(".daylight"),
                "{f}"
            );
        }
        assert!(!ns
            .iter()
            .any(|e| e["field"] == field(lit[0], "area_m2").as_str()));
    }
}
