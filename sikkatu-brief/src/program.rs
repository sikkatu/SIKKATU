// SPDX-License-Identifier: AGPL-3.0-or-later
//! The knowledge of an architect about what a house holds (PR 3.12), from
//! `data/house_program.json`: the rules work the same with any model and without one.
//!
//! * A house where the user named rooms has a living room until the user refuses it: so
//!   it is usually done (no norm asks it of a private house). The brief adds it as an
//!   assumption, unless the least areas with it do not fit the area of the house.
//! * A living room of a large house the user named without an area takes the areas of
//!   the house, not those of the kind.
//! * When the area of the house is named, the largest areas of the rooms with the share
//!   of the circulation must reach it: else rooms usual for a house of that size are
//!   added as assumptions, in order, until they do; when even they fall short, the user
//!   is asked what fills the rest. Least areas above the area of the house are a
//!   question too.
//!
//! What the user says wins: a room the brief added becomes the user's once they name its
//! kind, and a refused kind is never added. A project with a sketch is left alone: its
//! plan follows the contours.

use std::sync::OnceLock;

use serde::Deserialize;
use serde_json::Value;
use sikkatu_model::{
    AdjacencyRule, AnyLevel, AreaRange, Fact, ProgramLevel, ProgramRoom, Project, Real, RoomKind,
    Source, SpcId,
};

use crate::apply::{assume, next, Lang};
use crate::data::{fold, kind, Areas, OptionData};
use crate::summary::num;

/// One room usual for a house of a size.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TierRoom {
    pub key: String,
    pub kind: RoomKind,
    pub name_ru: String,
    pub name_en: String,
    #[serde(rename = "name_zh-CN")]
    pub name_zh_cn: String,
    pub name_th: String,
    #[serde(rename = "name_es-MX")]
    pub name_es_mx: String,
    pub area_m2: Areas,
    /// Not added when any room of its kind is there.
    pub any_of_kind: bool,
    /// A guest toilet: only when every bathroom belongs to a bedroom and none opens to the
    /// living room, the hall or a corridor.
    #[serde(default)]
    pub only_if_all_ensuite: bool,
}

impl TierRoom {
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

/// The rooms of a house up to a size.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tier {
    pub up_to_m2: Option<f64>,
    /// The areas of its living room, when they are not those of the kind.
    pub living: Option<Areas>,
    pub rooms: Vec<TierRoom>,
}

/// A room of kind `other` a house often has, with its usual areas: a gym, a pool, a
/// sauna (PR 3.15).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NamedRoom {
    pub key: String,
    /// The starts of the words of its names, folded ([`fold`]).
    pub stems: Vec<String>,
    pub area_m2: Areas,
}

/// The texts of the knowledge of an architect.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Texts {
    pub living_reason: String,
    pub living: String,
    pub rooms_reason: String,
    pub rooms: String,
    pub room: String,
    pub short: String,
    pub short_label: String,
    pub short_line: String,
    /// The assumption on the rest of the area once the question was asked (PR 3.15).
    pub rest: String,
    /// An option of the question with the area of its room.
    pub option_area: String,
    pub short_options: Vec<OptionData>,
    pub over: String,
    pub over_label: String,
    pub over_line: String,
    pub over_options: Vec<OptionData>,
}

/// `data/house_program.json`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HouseProgram {
    #[allow(dead_code)]
    note: String,
    pub circulation_share: f64,
    pub short_below: f64,
    pub over_above: f64,
    pub tiers: Vec<Tier>,
    pub named: Vec<NamedRoom>,
}

/// The texts of the knowledge of an architect (`data/texts_<lang>.json`, object
/// `house_program`) in the language of the call (PR 3.17).
pub fn program_texts() -> &'static Texts {
    static T: sikkatu_model::lang::ByLang<Texts> = sikkatu_model::lang::ByLang::new();
    sikkatu_model::lang::object(sikkatu_model::lang::TextFile::Texts, "house_program", &T)
}

/// Whether `stored` (a text written into the model in the language of its time) is the
/// text `text` gives in any language (PR 3.17): an assumption keeps its reason when the
/// language of the project changes.
pub(crate) fn said_in_any_lang(stored: &str, text: impl Fn() -> String) -> bool {
    Lang::ALL
        .into_iter()
        .any(|l| sikkatu_model::lang::with(l, &text) == stored)
}

/// `data/house_program.json`.
pub fn house_program() -> &'static HouseProgram {
    static H: OnceLock<HouseProgram> = OnceLock::new();
    H.get_or_init(|| {
        serde_json::from_str(include_str!("../../data/house_program.json"))
            .expect("data/house_program.json fits HouseProgram")
    })
}

/// The rule of the living room the brief adds, as its assumption names it.
pub const RULE_LIVING: &str = "house_program.living";
/// The rule of the rooms of the size of the house.
pub const RULE_ROOMS: &str = "house_program.rooms";

/// The rule of the areas of a named room of kind `other`, before its key.
pub const RULE_NAMED: &str = "house_program.named";

/// The usual room a name names ("Home gym", a word of it starts with a stem of the room).
pub fn named_room(name: &str) -> Option<&'static NamedRoom> {
    let name = fold(name);
    let words: Vec<&str> = name
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    // A stem in Chinese or Thai may stand anywhere in its word (PR 3.17).
    house_program().named.iter().find(|n| {
        words.iter().any(|w| {
            n.stems.iter().any(|s| {
                if s.chars().any(crate::data::unspaced) {
                    w.contains(s.as_str())
                } else {
                    w.starts_with(s.as_str())
                }
            })
        })
    })
}

/// The areas of a room of kind `k` named `name` that no one gave numbers for, and where
/// they come from: the usual areas of a named room of kind `other` (a gym of 25 m², not
/// 6), else those of the kind.
pub fn usual_area(k: RoomKind, name: &str) -> (AreaRange, Source) {
    match named_room(name).filter(|_| k == RoomKind::Other) {
        Some(n) => (
            range(n.area_m2),
            Source::Default {
                rule: format!("{RULE_NAMED}.{}", n.key),
            },
        ),
        None => (
            range(kind(k).area_m2),
            Source::Default {
                rule: format!("room_kinds.{}", crate::data::kind_key(k)),
            },
        ),
    }
}

/// The tier of a house of `m2`.
fn tier(m2: f64) -> &'static Tier {
    let h = house_program();
    h.tiers
        .iter()
        .find(|t| t.up_to_m2.is_none_or(|u| m2 <= u))
        .unwrap_or_else(|| h.tiers.last().expect("tiers"))
}

fn range(a: Areas) -> AreaRange {
    AreaRange {
        min: Real(a.min),
        target: Real(a.target),
        max: Real(a.max),
    }
}

/// The areas of a living room nothing is said of, and where they come from.
pub(crate) fn living_area(p: &Project) -> (AreaRange, Source) {
    let large = p
        .brief
        .total_area_m2
        .as_ref()
        .and_then(|t| tier(t.value.0).living);
    match large {
        Some(a) => (
            range(a),
            Source::Default {
                rule: RULE_LIVING.to_string(),
            },
        ),
        None => (
            range(kind(RoomKind::Living).area_m2),
            Source::Default {
                rule: "room_kinds.living".to_string(),
            },
        ),
    }
}

/// The reason of a room the brief added for the size of the house.
fn room_reason(key: &str) -> String {
    format!("{} ({key})", program_texts().rooms_reason)
}

/// Whether the brief added `r` as the living room of a house.
pub(crate) fn is_assumed_living(r: &ProgramRoom) -> bool {
    matches!(&r.area_m2.source, Source::Assumption { reason }
        if said_in_any_lang(reason, || program_texts().living_reason.clone()))
}

/// The key of a room the brief added for the size of the house.
fn assumed_key(r: &ProgramRoom) -> Option<&'static str> {
    let Source::Assumption { reason } = &r.area_m2.source else {
        return None;
    };
    house_program()
        .tiers
        .iter()
        .flat_map(|t| &t.rooms)
        .find(|x| said_in_any_lang(reason, || room_reason(&x.key)))
        .map(|x| x.key.as_str())
}

/// Where the areas of a room the brief added for the house come from once the user
/// names the room (PR 3.13): the rule that added it, its areas kept (a plant room of a
/// house of 500 m² stays 8 m², not the 5 m² of any utility room). `None` for a room
/// whose areas are those of its kind.
pub(crate) fn adopted_source(r: &ProgramRoom) -> Option<Source> {
    let rule = if is_assumed_living(r) {
        (r.area_m2.value != range(kind(RoomKind::Living).area_m2)).then(|| RULE_LIVING.to_string())
    } else {
        assumed_key(r).map(|k| format!("{RULE_ROOMS}.{k}"))
    }?;
    Some(Source::Default { rule })
}

/// Whether the brief added `r` by the knowledge of an architect.
pub(crate) fn is_assumed(r: &ProgramRoom) -> bool {
    is_assumed_living(r) || assumed_key(r).is_some()
}

/// Whether the plan of the project follows a sketch.
fn sketched(p: &Project) -> bool {
    p.meta.sketch.is_some()
        || p.brief
            .program
            .iter()
            .any(|r| r.contour.is_some() || matches!(r.area_m2.source, Source::Sketch { .. }))
}

/// Whether the brief refused rooms of kind `k`.
fn refused(p: &Project, k: RoomKind) -> bool {
    p.brief.refused_rooms.iter().any(|r| r.value == k)
}

/// The rooms that count in the area of the house: not a terrace nor a carport.
fn counts(r: &ProgramRoom) -> bool {
    !matches!(r.kind, RoomKind::Terrace | RoomKind::Carport)
}

/// The areas of the rooms of a house with the circulation, m².
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Balance {
    /// The area of the house the user named.
    pub total: f64,
    pub least: f64,
    pub about: f64,
    pub most: f64,
}

impl Balance {
    /// The largest areas do not reach the area of the house.
    pub fn short(&self) -> bool {
        self.most < house_program().short_below * self.total
    }

    /// The least areas are above the area of the house.
    pub fn over(&self) -> bool {
        self.least > house_program().over_above * self.total
    }
}

/// The areas of the rooms of `p` with the circulation, when the area of the house is
/// named and the brief has rooms; a project with a sketch has none.
pub fn balance(p: &Project) -> Option<Balance> {
    let total = p.brief.total_area_m2.as_ref()?.value.0;
    if p.brief.program.is_empty() || sketched(p) {
        return None;
    }
    let k = 1.0 + house_program().circulation_share;
    let sum = |f: &dyn Fn(&AreaRange) -> f64| -> f64 {
        p.brief
            .program
            .iter()
            .filter(|r| counts(r))
            .map(|r| f(&r.area_m2.value))
            .sum::<f64>()
            * k
    };
    Some(Balance {
        total,
        least: sum(&|a| a.min.0),
        about: sum(&|a| a.target.0),
        most: sum(&|a| a.max.0),
    })
}

/// Rounds an area to whole metres for the texts.
fn whole(x: f64) -> String {
    num(x.round())
}

/// What the user is asked about the area of the house, with its label: what fills the
/// rest, or what is smaller.
pub fn area_question(p: &Project) -> Option<(String, String, Vec<OptionData>)> {
    let b = balance(p)?;
    let t = program_texts();
    let fill = |s: &str| {
        s.replace("{have}", &whole(b.about))
            .replace("{total}", &whole(b.total))
            .replace("{gap}", &whole((b.total - b.about).max(0.0)))
            .replace("{least}", &whole(b.least))
    };
    if b.short() {
        if rest_assumed(p) {
            return None;
        }
        Some((
            fill(&t.short),
            fill(&t.short_label),
            t.short_options.iter().map(with_area).collect(),
        ))
    } else if b.over() {
        Some((fill(&t.over), fill(&t.over_label), t.over_options.clone()))
    } else {
        None
    }
}

/// An option of the question on the rest of the area with the usual area of its room
/// ("a gym, about 25 m2"), the area in its value too; an option of no room as it is.
fn with_area(o: &OptionData) -> OptionData {
    let kind = serde_json::from_value::<RoomKind>(o.value["kind"].clone()).ok();
    let name = o.value["name"].as_str().unwrap_or("");
    let Some(k) = kind else {
        return o.clone();
    };
    let (a, _) = usual_area(k, name);
    let mut value = o.value.clone();
    let t = a.target.0;
    value["area_m2"] = if t.fract() == 0.0 {
        Value::from(t as i64)
    } else {
        Value::from(t)
    };
    OptionData {
        label: program_texts()
            .option_area
            .replace("{label}", &o.label)
            .replace("{area}", &whole(a.target.0)),
        value,
    }
}

/// Whether a note is the answer "larger rooms" to the question on the rest of the area:
/// the label of an option of it whose value is `larger` (PR 3.15).
pub fn says_larger(note: &str) -> bool {
    let n = fold(note.trim());
    Lang::ALL.into_iter().any(|l| {
        sikkatu_model::lang::with(l, || {
            program_texts()
                .short_options
                .iter()
                .any(|o| o.value["larger"] == Value::Bool(true) && fold(&o.label) == n)
        })
    })
}

/// The rule of the assumption on the rest of the area of the house.
pub const RULE_REST: &str = "house_program.rest";

/// Whether the brief took the rest of the area as larger rooms: the question on it was
/// asked once and the rooms still fall short (PR 3.15).
pub fn rest_assumed(p: &Project) -> bool {
    p.brief
        .assumptions
        .iter()
        .any(|a| matches!(&a.source, Source::Default { rule } if rule == RULE_REST))
}

/// The assumption on the rest of the area after a reply (PR 3.15). The question on it is
/// asked once (`asked`: the program asked it before this reply): when the rooms still
/// fall short of the house, the rest goes to larger rooms, as the generator grows them,
/// and the question is not asked again; when they no longer do, the assumption goes.
/// Returns the assumption when it is new or changed.
pub(crate) fn settle_rest(p: &mut Project, asked: bool) -> Option<Value> {
    let short = balance(p).filter(|b| b.short());
    let text = short.filter(|_| asked || rest_assumed(p)).map(|b| {
        program_texts()
            .rest
            .replace("{gap}", &whole((b.total - b.about).max(0.0)))
            .replace("{total}", &whole(b.total))
    });
    assume(p, RULE_REST, text)
}

/// The line of the summary about the area of the house, when it is short or over.
pub fn area_line(p: &Project) -> Option<String> {
    let b = balance(p)?;
    let t = program_texts();
    let line = if b.short() {
        &t.short_line
    } else if b.over() {
        &t.over_line
    } else {
        return None;
    };
    Some(
        line.replace("{have}", &whole(b.about))
            .replace("{total}", &whole(b.total))
            .replace("{least}", &whole(b.least)),
    )
}

/// The living room of a house where the user named rooms and no living room, unless the
/// user refused it or its least area does not fit the house; a living room the brief
/// added goes when that no longer holds.
pub(crate) fn ensure_living(p: &mut Project) {
    let mine = |r: &ProgramRoom| !is_assumed(r) && !is_default_bathroom_like(r);
    let named = p.brief.program.iter().any(mine);
    let has_living = p
        .brief
        .program
        .iter()
        .any(|r| r.kind == RoomKind::Living && !is_assumed_living(r));
    let (area, _) = living_area(p);
    // The least areas with the living room, the one the brief added left out first.
    let fits = balance(p).is_none_or(|b| {
        let k = 1.0 + house_program().circulation_share;
        let added: f64 = p
            .brief
            .program
            .iter()
            .filter(|r| is_assumed_living(r))
            .map(|r| r.area_m2.value.min.0)
            .sum();
        let with = b.least + (area.min.0 - added) * k;
        with <= house_program().over_above * b.total
    });
    let want = named && !has_living && !refused(p, RoomKind::Living) && !sketched(p) && fits;
    let at = p.brief.program.iter().position(is_assumed_living);
    match (want, at) {
        (true, None) => {
            let id = SpcId::new(next(p, "spc"));
            p.brief.program.push(ProgramRoom {
                id,
                kind: RoomKind::Living,
                name: String::new(),
                level: ProgramLevel::Any(AnyLevel::Any),
                area_m2: Fact::new(
                    area,
                    Source::Assumption {
                        reason: program_texts().living_reason.clone(),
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
        (true, Some(i)) => p.brief.program[i].area_m2.value = area,
        (false, Some(i)) => {
            p.brief.program.remove(i);
        }
        (false, None) => {}
    }
}

/// A bathroom the brief assumes for bedrooms: no word of the user either.
fn is_default_bathroom_like(r: &ProgramRoom) -> bool {
    r.kind == RoomKind::Bathroom && matches!(r.area_m2.source, Source::Assumption { .. })
}

/// Whether a guest has a bathroom: one that belongs to no bedroom, or opens to the living
/// room, the hall or a corridor; or a toilet. Not one the architect added: the guest
/// toilet it adds would else take itself away at the next reading, and come back at the
/// one after (PR 3.12).
fn guests_have_one(p: &Project) -> bool {
    let common = |id: &SpcId| {
        p.brief.program.iter().any(|r| {
            r.id == *id
                && matches!(
                    r.kind,
                    RoomKind::Living | RoomKind::Hall | RoomKind::Corridor
                )
        })
    };
    p.brief.program.iter().filter(|r| !is_assumed(r)).any(|r| {
        r.kind == RoomKind::Toilet
            || (r.kind == RoomKind::Bathroom
                && (r.ensuite_of.is_none()
                    || r.adjacent
                        .iter()
                        .any(|a| a.rel == AdjacencyRule::Must && common(&a.to))))
    })
}

/// The knowledge of an architect laid on the brief: the areas of a living room nothing is
/// said of, the living room, the rooms of the size of the house. `lang` names the rooms
/// it adds. Returns the assumptions added or changed.
pub(crate) fn architect(p: &mut Project, lang: Lang) -> Vec<Value> {
    let mut out = Vec::new();
    if sketched(p) {
        p.brief.program.retain(|r| !is_assumed(r));
        out.extend(assume(p, RULE_LIVING, None));
        out.extend(assume(p, RULE_ROOMS, None));
        return out;
    }
    // A living room the user named without an area: the areas of the house.
    let (area, source) = living_area(p);
    for r in &mut p.brief.program {
        let by_default = matches!(&r.area_m2.source, Source::Default { rule }
            if rule == RULE_LIVING || rule == "room_kinds.living");
        if r.kind == RoomKind::Living && by_default {
            r.area_m2 = Fact::new(area.clone(), source.clone());
        }
    }
    ensure_living(p);
    // The rooms of the size of the house, while the largest areas fall short of it.
    let h = house_program();
    let mut wanted: Vec<&'static TierRoom> = Vec::new();
    if let Some(total) = p.brief.total_area_m2.as_ref().map(|t| t.value.0) {
        let k = 1.0 + h.circulation_share;
        let mut most: f64 = p
            .brief
            .program
            .iter()
            .filter(|r| counts(r) && assumed_key(r).is_none())
            .map(|r| r.area_m2.value.max.0)
            .sum();
        let has_rooms = p.brief.program.iter().any(|r| !is_assumed(r));
        for x in tier(total).rooms.iter().filter(|_| has_rooms) {
            if most * k >= h.short_below * total {
                break;
            }
            let there = p.brief.program.iter().any(|r| {
                assumed_key(r).is_none()
                    && r.kind == x.kind
                    && (x.any_of_kind
                        || Lang::ALL
                            .iter()
                            .any(|&l| fold(r.name.trim()) == fold(x.name(l))))
            });
            if there || refused(p, x.kind) || (x.only_if_all_ensuite && guests_have_one(p)) {
                continue;
            }
            wanted.push(x);
            most += x.area_m2.max;
        }
    }
    p.brief
        .program
        .retain(|r| assumed_key(r).is_none_or(|k| wanted.iter().any(|x| x.key == k)));
    for x in &wanted {
        if p.brief
            .program
            .iter()
            .any(|r| assumed_key(r) == Some(&x.key))
        {
            continue;
        }
        let id = SpcId::new(next(p, "spc"));
        p.brief.program.push(ProgramRoom {
            id,
            kind: x.kind,
            name: x.name(lang).to_string(),
            level: ProgramLevel::Any(AnyLevel::Any),
            area_m2: Fact::new(
                range(x.area_m2),
                Source::Assumption {
                    reason: room_reason(&x.key),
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
    let living = p
        .brief
        .program
        .iter()
        .any(is_assumed_living)
        .then(|| program_texts().living.clone());
    out.extend(assume(p, RULE_LIVING, living));
    let list: Vec<String> = p
        .brief
        .program
        .iter()
        .filter(|r| assumed_key(r).is_some())
        .map(|r| {
            program_texts()
                .room
                .replace("{name}", &r.name)
                .replace("{area}", &num(r.area_m2.value.target.0))
        })
        .collect();
    let rooms = (!list.is_empty()).then(|| {
        let total = p.brief.total_area_m2.as_ref().map_or(0.0, |t| t.value.0);
        program_texts()
            .rooms
            .replace("{total}", &whole(total))
            .replace("{list}", &list.join(sikkatu_model::lang::list_sep()))
    });
    out.extend(assume(p, RULE_ROOMS, rooms));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_data_holds_together() {
        let h = house_program();
        assert!(h.circulation_share > 0.0 && h.circulation_share < 0.5);
        assert!(h.short_below < 1.0 && h.over_above > 1.0);
        // Tiers grow and the last has no bound.
        let ups: Vec<Option<f64>> = h.tiers.iter().map(|t| t.up_to_m2).collect();
        assert!(ups.windows(2).all(|w| match w {
            [Some(a), Some(b)] => a < b,
            [Some(_), None] => true,
            _ => false,
        }));
        assert!(h.tiers.last().unwrap().up_to_m2.is_none());
        for t in &h.tiers {
            for r in &t.rooms {
                let a = r.area_m2;
                assert!(a.min <= a.target && a.target <= a.max, "{}", r.key);
                assert!(!r.name_ru.is_empty() && !r.name_en.is_empty());
            }
            if let Some(a) = t.living {
                assert!(a.min >= kind(RoomKind::Living).area_m2.min);
            }
        }
        for o in program_texts()
            .short_options
            .iter()
            .chain(&program_texts().over_options)
        {
            assert!(!o.label.is_empty());
        }
        assert!((2..=4).contains(&program_texts().short_options.len()));
        assert!((2..=4).contains(&program_texts().over_options.len()));
    }
}
