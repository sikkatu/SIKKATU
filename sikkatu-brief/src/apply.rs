// SPDX-License-Identifier: AGPL-3.0-or-later
//! The statements of one reply become facts of `brief` and `site`: the program
//! normalizer. Rust, not the model, decides here:
//!
//! * two different values of one field in one reply are `brief-conflict`: nothing is
//!   applied; a later reply replaces what an earlier one said (the user changed their
//!   mind), and a statement of the user always replaces a default or an assumption;
//! * a group of rooms becomes `count` rooms `spc-N` of the program. A reply that names a
//!   kind of room restates every room of that kind: the rooms of that kind keep their
//!   ids in order, extra ones go, missing ones are added. A room without a stated area
//!   takes the areas of its kind (`data/room_kinds.json`, source `default`); a stated
//!   area is the target and the band of `data/defaults/brief.json` gives min and max;
//! * bathrooms the user has not named are one per two bedrooms, at least one, each an
//!   assumption; the setbacks the user has not named are the default of the plot; both
//!   are listed in `brief.assumptions` with `impact: high` until the user names them;
//! * rooms the user did not name get the name of their kind, numbered when there are
//!   several (`Bedroom 1`, `Bedroom 2`), in the language of the text.

use std::collections::BTreeMap;
use std::num::NonZeroU64;

use serde::Serialize;
use serde_json::{json, Value};
use sikkatu_model::{
    Adjacency, AnyLevel, AreaRange, AsId, Assumption, Budget, Deg, Fact, Footprint, FootprintShape,
    Glazing, Impact, Mm, ProgramLevel, ProgramRoom, Project, Real, RoofWish, RoomKind, Source,
    SpcId, Xy,
};

use crate::data::{defaults, kind, kind_key};
use crate::facts::{BriefFacts, Said};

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
    for s in &f.features {
        let name = s.value.as_str();
        if !b.features.iter().any(|x| x.value == name) {
            b.features
                .push(Fact::new(name.to_string(), user(op, &s.source.quote)));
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

    program(p, f, op, lang, &mut out);

    out.assumptions.extend(defaults_of(p));
    let after = (to_value(&p.site), to_value(&p.brief));
    out.facts_added = changed(&before, &after);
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
    let want = if named || bedrooms == 0 {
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

/// The rooms of the reply: each kind it names is restated.
fn program(p: &mut Project, f: &BriefFacts, op: u64, lang: Lang, out: &mut Applied) {
    let band = defaults().area_band;
    let mut kinds: Vec<RoomKind> = Vec::new();
    for g in &f.rooms {
        if !kinds.contains(&g.kind) {
            kinds.push(g.kind);
        }
    }
    for k in kinds {
        let groups: Vec<_> = f.rooms.iter().filter(|g| g.kind == k).collect();
        let mut old: Vec<usize> = (0..p.brief.program.len())
            .filter(|&i| p.brief.program[i].kind == k)
            .collect();
        old.sort_by(|&a, &b| p.brief.program[a].id.cmp(&p.brief.program[b].id));
        let mut ids: Vec<SpcId> = old.iter().map(|&i| p.brief.program[i].id.clone()).collect();
        let keep: Vec<(SpcId, Vec<Adjacency>)> = old
            .iter()
            .map(|&i| {
                let r = &p.brief.program[i];
                (r.id.clone(), r.adjacent.clone())
            })
            .collect();
        p.brief.program.retain(|r| r.kind != k);
        let want: usize = groups.iter().map(|g| g.count as usize).sum();
        ids.truncate(want);
        while ids.len() < want {
            ids.push(SpcId::new(next(p, "spc")));
        }
        let mut it = ids.into_iter();
        for g in groups {
            for _ in 0..g.count {
                let id = it.next().expect("as many ids as rooms");
                let adjacent = keep
                    .iter()
                    .find(|(i, _)| *i == id)
                    .map(|(_, a)| a.clone())
                    .unwrap_or_default();
                let quote = &g.source.quote;
                let area_m2 = match g.area_m2 {
                    Some(a) => Fact::new(
                        AreaRange {
                            min: Real(tenth(a * band.min)),
                            target: Real(a),
                            max: Real(tenth(a * band.max)),
                        },
                        user(op, quote),
                    ),
                    None => Fact::new(area_default(k), rule_of(k)),
                };
                let glazing = g.glazing.as_ref().map(|gl| {
                    Fact::new(
                        Glazing {
                            share: gl.share.map(Real),
                            to_floor: gl.to_floor,
                            operation: gl.operation,
                        },
                        user(op, &gl.source.quote),
                    )
                });
                p.brief.program.push(ProgramRoom {
                    id,
                    kind: k,
                    name: g.name.clone().unwrap_or_default(),
                    level: match g.floor {
                        Some(n) => ProgramLevel::Index(n.saturating_sub(1)),
                        None => ProgramLevel::Any(AnyLevel::Any),
                    },
                    area_m2,
                    min_width_mm: None,
                    adjacent,
                    daylight: g.daylight.map(|d| Fact::new(d, user(op, quote))),
                    glazing,
                    ensuite_of: None,
                });
            }
        }
    }
    p.brief.program.sort_by(|a, b| a.id.cmp(&b.id));
    ensuites(p, f, out);
    links(p, f, op, out);
    name_rooms(p, Some(lang));
    drop_dangling(p);
}

/// Bathrooms of an ensuite group belong to the bedrooms in id order that have none yet.
fn ensuites(p: &mut Project, f: &BriefFacts, out: &mut Applied) {
    let wanted = f
        .rooms
        .iter()
        .filter(|g| g.kind == RoomKind::Bathroom && g.ensuite == Some(true))
        .map(|g| g.count as usize)
        .sum::<usize>();
    if wanted == 0 {
        return;
    }
    // The bathrooms of the ensuite groups are the first ones of their groups in order.
    let mut bath_ids: Vec<SpcId> = Vec::new();
    let baths: Vec<SpcId> = p
        .brief
        .program
        .iter()
        .filter(|r| r.kind == RoomKind::Bathroom)
        .map(|r| r.id.clone())
        .collect();
    let mut at = 0;
    for g in f.rooms.iter().filter(|g| g.kind == RoomKind::Bathroom) {
        for _ in 0..g.count {
            if g.ensuite == Some(true) {
                if let Some(id) = baths.get(at) {
                    bath_ids.push(id.clone());
                }
            }
            at += 1;
        }
    }
    let taken: Vec<SpcId> = p
        .brief
        .program
        .iter()
        .filter_map(|r| r.ensuite_of.clone())
        .collect();
    let mut free = p
        .brief
        .program
        .iter()
        .filter(|r| r.kind == RoomKind::Bedroom && !taken.contains(&r.id))
        .map(|r| r.id.clone())
        .collect::<Vec<_>>()
        .into_iter();
    for b in bath_ids {
        match free.next() {
            Some(bed) => {
                if let Some(r) = p.brief.program.iter_mut().find(|r| r.id == b) {
                    r.ensuite_of = Some(bed);
                }
            }
            None => out
                .not_placed
                .push(format!("ensuite {}: no bedroom without one", b.as_str())),
        }
    }
}

/// Each room of kind `a` gets its link to the first room of kind `b`.
fn links(p: &mut Project, f: &BriefFacts, op: u64, out: &mut Applied) {
    for l in &f.links {
        let to = p
            .brief
            .program
            .iter()
            .find(|r| r.kind == l.b)
            .map(|r| r.id.clone());
        let froms: Vec<usize> = (0..p.brief.program.len())
            .filter(|&i| p.brief.program[i].kind == l.a)
            .collect();
        let Some(to) = to.filter(|_| !froms.is_empty() && l.a != l.b) else {
            out.not_placed.push(format!(
                "link {}-{}: \u{00ab}{}\u{00bb}",
                kind_key(l.a),
                kind_key(l.b),
                l.source.quote
            ));
            continue;
        };
        for i in froms {
            let adj = &mut p.brief.program[i].adjacent;
            adj.retain(|a| a.to != to);
            adj.push(Adjacency {
                to: to.clone(),
                rel: l.rel,
                source: user(op, &l.source.quote),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::facts::{Plot, Quote, RoomSaid};
    use sikkatu_model::{Timestamp, Title, Uuid};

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
            count,
            name: None,
            floor: None,
            area_m2: None,
            ensuite: None,
            daylight: None,
            glazing: None,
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
}
