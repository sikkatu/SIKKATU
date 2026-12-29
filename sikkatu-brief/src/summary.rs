// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the brief lacks (`brief.missing`), whether its rooms fit (`brief-infeasible`) and
//! its summary for the user (`brief.summary`). The summary is built from the data of the
//! brief with the templates of `data/brief_summary_ru.json`, not written by a model: the
//! user confirms exactly what the planner gets. Its hash is the content hash of `site`
//! and `brief` without the confirmation, so any change of either makes a shown summary
//! stale (`summary-stale`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sikkatu_model::units::poly;
use sikkatu_model::{
    content_hash, AdjacencyRule, FootprintShape, Impact, Issue, ProgramLevel, Project, RoomKind,
    Sha256Hex, YardWish,
};

use sikkatu_model::input::is_empty_field;

use crate::data::{defaults, defaults_texts, kind_key, OptionData};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Templates {
    #[allow(dead_code)]
    note: String,
    max_lines: usize,
    title: String,
    levels: String,
    levels_none: String,
    total: String,
    footprint: String,
    /// The shape of the house, with the yard of an L, and what becomes of a large one-storey
    /// house whose shape nobody named (PR 5.7).
    shape_rect: String,
    shape_l: String,
    shape_u: String,
    shape_none: String,
    shape_none_two: String,
    yards: BTreeMap<String, String>,
    area_none: String,
    plot_rect: String,
    plot_contour: String,
    plot_none: String,
    entry: String,
    entry_none: String,
    sides: BTreeMap<String, String>,
    rooms: String,
    rooms_none: String,
    room: String,
    room_at_least: String,
    room_at_most: String,
    floor: String,
    door: String,
    near: String,
    apart: String,
    ensuite: String,
    glazing: String,
    glazing_share: String,
    glazing_share_sides: String,
    glazing_sides: String,
    sides_of: BTreeMap<String, String>,
    sides_to: BTreeMap<String, String>,
    glazing_floor: String,
    glazing_floor_also: String,
    glazing_room: String,
    glazing_side: String,
    facades: BTreeMap<String, String>,
    double_height: String,
    no_windows: String,
    storey_height: String,
    occupants: String,
    refused: String,
    notes: String,
    roof: String,
    roofs: BTreeMap<String, String>,
    /// The kind of roof with the slope the user names (PR 5.7), and after it the slope along
    /// its edges, how far its eaves go and how high it may be.
    roof_slope: String,
    roof_edge: String,
    roof_edge_gentle: String,
    roof_edge_width: String,
    roof_overhang: String,
    roof_eaves: BTreeMap<String, String>,
    roof_top: String,
    /// What the terraces on the wings of a U are paved with (PR 5.7).
    roof_paving: BTreeMap<String, String>,
    /// Nobody has named a roof: the one the program makes.
    roof_none: String,
    /// What the outside walls are made of, layer by layer, where the user has said it (PR 4.9).
    walls: String,
    wall_layer: String,
    features: String,
    feature_names: BTreeMap<String, String>,
    style: String,
    budget: String,
    missing: String,
    assumptions: String,
    assumption: String,
    more: String,
    kind_names: BTreeMap<String, String>,
    #[allow(dead_code)]
    infeasible: String,
    #[allow(dead_code)]
    limit_site: String,
    #[allow(dead_code)]
    limit_footprint: String,
    #[allow(dead_code)]
    limit_total: String,
}

/// The templates of the summary in the language of the call (`data/brief_summary_<lang>.json`,
/// PR 3.17).
fn t() -> &'static Templates {
    static T: sikkatu_model::lang::ByLang<Templates> = sikkatu_model::lang::ByLang::new();
    sikkatu_model::lang::object(sikkatu_model::lang::TextFile::Summary, "", &T)
}

fn fill(template: &str, vars: &[(&str, String)]) -> String {
    let mut s = template.to_string();
    for (k, v) in vars {
        s = s.replace(&format!("{{{k}}}"), v);
    }
    s
}

pub use sikkatu_model::input::num;

/// The statements of the plot and the brief the user did not make (PR 3.12): a default of
/// the program, an assumption of the architect, a value computed from others; each with
/// its field (a room by its id and name), the kind of its source and its rule or reason.
/// Everything else in them the user said: in words, by a sketch or by a file. The
/// dialogue sees these, so it never calls the user's words a default.
pub fn not_said(p: &Project) -> Vec<Value> {
    fn walk(v: &Value, path: &str, out: &mut Vec<Value>) {
        match v {
            Value::Object(o) => {
                if let Some(kind) = o.get("source").and_then(|s| s["kind"].as_str()) {
                    if !matches!(kind, "user" | "sketch" | "file") {
                        let mut e = json!({"field": path, "source": kind});
                        for k in ["rule", "reason", "from"] {
                            if let Some(x) = o["source"].get(k) {
                                e[k] = x.clone();
                            }
                        }
                        out.push(e);
                    }
                    return;
                }
                for (k, x) in o {
                    if !matches!(k.as_str(), "assumptions" | "open_questions" | "confirmed") {
                        walk(x, &format!("{path}.{k}"), out);
                    }
                }
            }
            Value::Array(a) => {
                for (i, x) in a.iter().enumerate() {
                    let id = x.get("id").and_then(Value::as_str);
                    let name = x
                        .get("name")
                        .and_then(Value::as_str)
                        .filter(|n| !n.is_empty());
                    let at = match (id, name) {
                        (Some(id), Some(n)) => format!("{path}[{id} {n}]"),
                        (Some(id), None) => format!("{path}[{id}]"),
                        _ => format!("{path}[{i}]"),
                    };
                    walk(x, &at, out);
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    for (block, v) in [
        ("site", serde_json::to_value(&p.site)),
        ("brief", serde_json::to_value(&p.brief)),
    ] {
        walk(&v.unwrap_or(Value::Null), block, &mut out);
    }
    out
}

/// The Russian name of a kind (of `data/brief_summary_ru.json`), for the prompt and the texts.
pub fn kind_name(k: RoomKind) -> String {
    t().kind_names
        .get(&kind_key(k))
        .cloned()
        .unwrap_or_default()
}

/// The wishes that are not rooms, as the prompt lists them.
pub fn feature_list() -> String {
    t().feature_names
        .iter()
        .map(|(k, v)| format!("{k} ({v})"))
        .collect::<Vec<_>>()
        .join(sikkatu_model::lang::list_sep())
}

/// A field the brief lacks.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Field {
    pub field: String,
    pub label: String,
    pub impact: Impact,
}

/// A question for the user about a blocking field: 2 to 4 choices and the default.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Question {
    pub field: String,
    pub text: String,
    pub options: Vec<OptionData>,
    pub default: usize,
}

impl PartialEq for OptionData {
    fn eq(&self, o: &Self) -> bool {
        self.label == o.label && self.value == o.value
    }
}

/// The answer of `brief.missing`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Missing {
    pub blocking: Vec<Field>,
    pub other: Vec<Field>,
    pub questions: Vec<Question>,
    /// `brief-missing-blocking` for each blocking field, `brief-infeasible` when the rooms
    /// do not fit.
    pub issues: Vec<Issue>,
}

/// The field of the question about the area of the house.
pub const AREA_FIELD: &str = "brief.program.area";

/// What the brief lacks, at most `questions_per_round` questions, and its findings.
pub fn missing(p: &Project) -> Missing {
    let d = defaults();
    let field = |f: &str, impact| Field {
        field: f.to_string(),
        label: defaults_texts().label(f),
        impact,
    };
    let blocking: Vec<Field> = BLOCKING
        .iter()
        .filter(|f| is_empty_field(p, f))
        .map(|f| field(f, Impact::High))
        .collect();
    let mut other: Vec<Field> = ["roof", "budget"]
        .iter()
        .filter(|f| is_empty_field(p, f))
        .map(|f| field(f, Impact::Low))
        .collect();
    let question_of = |f: &str| {
        defaults_texts().questions.get(f).map(|q| Question {
            field: f.to_string(),
            text: q.text.clone(),
            options: q.options.clone(),
            default: q.default,
        })
    };
    let mut questions: Vec<Question> = blocking
        .iter()
        .filter_map(|f| question_of(&f.field))
        .collect();
    // The area of the house the rooms fall short of or exceed (PR 3.12): asked after the
    // blocking fields, never blocking itself.
    if let Some((text, label, options)) = crate::program::area_question(p) {
        other.insert(
            0,
            Field {
                field: AREA_FIELD.to_string(),
                label,
                impact: Impact::High,
            },
        );
        questions.push(Question {
            field: AREA_FIELD.to_string(),
            text,
            options,
            default: 0,
        });
    }
    // The shape of the house is the user's to choose where one with a yard is worth its walls
    // (PR 5.7), and before the roof, which goes over it.
    let u = p.brief.footprint.as_ref();
    let u = u.is_some_and(|f| f.value.shape == FootprintShape::U);
    if let Some(of) = asks_shape(p) {
        other.insert(0, field("shape", Impact::Low));
        let q = question_of(of).map(|q| Question {
            field: "shape".to_string(),
            ..q
        });
        questions.extend(q);
    }
    // What people walk on over the wings of a U.
    let paved = p
        .brief
        .roof
        .as_ref()
        .is_some_and(|r| r.value.paving.is_some());
    if u && !paved {
        other.insert(0, field("paving", Impact::Low));
        questions.extend(question_of("paving"));
    }
    // The roof is seen from everywhere and nobody guesses it (PR 5.7): asked after what the
    // plan cannot do without.
    if other.iter().any(|f| f.field == "roof") {
        questions.extend(question_of("roof"));
    }
    questions.truncate(d.questions_per_round);
    let issues = sikkatu_model::input::brief_issues(p);
    Missing {
        blocking,
        other,
        questions,
        issues,
    }
}

/// The question on the shape of the house where another than a rectangle is worth its walls and the
/// user has said nothing of its outline (PR 5.7): one of one storey large enough for the two wings
/// of an L, one of two storeys large enough for the wings of a U, with no room two storeys high, for
/// which a U has no place.
fn asks_shape(p: &Project) -> Option<&'static str> {
    let b = &p.brief;
    let rules = sikkatu_model::program::plan_rules();
    let tall = |r: &sikkatu_model::ProgramRoom| r.double_height.as_ref().is_some_and(|d| d.value);
    let (from, question) = match b.levels_count.as_ref()?.value {
        1 => (rules.yard_from_m2, "shape"),
        2 if !b.program.iter().any(tall) => (rules.wings_from_m2, "shape_two"),
        _ => return None,
    };
    let area = b.total_area_m2.as_ref()?.value.0;
    (b.footprint.is_none() && area >= from).then_some(question)
}

/// The line of the summary about the shape of the house (PR 5.7).
fn shape_line(p: &Project) -> Option<String> {
    let tt = t();
    let said = p.brief.footprint.as_ref().map(|f| &f.value);
    match said.map(|f| f.shape) {
        Some(FootprintShape::Rect) => Some(tt.shape_rect.clone()),
        Some(shape @ (FootprintShape::L | FootprintShape::U)) => {
            let yard = said.and_then(|f| f.yard);
            let key = yard.map_or("none", |y| match y {
                YardWish::Sun => "sun",
                YardWish::Shade => "shade",
                YardWish::Away => "away",
            });
            let yard = tt.yards.get(key).cloned().unwrap_or_default();
            let tpl = match shape {
                FootprintShape::U => &tt.shape_u,
                _ => &tt.shape_l,
            };
            Some(fill(tpl, &[("yard", yard)]))
        }
        Some(FootprintShape::Any) => None,
        None => asks_shape(p).map(|of| match of {
            "shape_two" => tt.shape_none_two.clone(),
            _ => tt.shape_none.clone(),
        }),
    }
}

pub use sikkatu_model::input::{buildable_m2, infeasible, BLOCKING};

/// The hash a summary is shown and confirmed with: `site` and `brief` without the
/// confirmation itself.
pub fn summary_hash(p: &Project) -> Sha256Hex {
    let mut brief = p.brief.clone();
    brief.confirmed = None;
    // The same brief in another language is the same brief (PR 3.17): a confirmation
    // holds when the user asks to speak another language.
    brief.lang = None;
    let v = json!({"site": p.site, "brief": brief});
    content_hash(&v).expect("the brief serialises")
}

fn floor_name(l: &ProgramLevel) -> Option<u8> {
    match l {
        ProgramLevel::Index(i) => Some(i + 1),
        ProgramLevel::Any(_) => None,
    }
}

/// The current brief in the words of the summary, without the title and the
/// assumptions: what the request to the model is told. The plot goes as its size, never
/// as coordinates.
pub fn state_lines(p: &Project) -> Vec<String> {
    let tt = t();
    let b = &p.brief;
    let mut out = Vec::new();
    out.push(match &b.levels_count {
        Some(l) => fill(&tt.levels, &[("n", l.value.to_string())]),
        None => tt.levels_none.clone(),
    });
    out.push(
        match (
            &b.total_area_m2,
            b.footprint.as_ref().and_then(|f| f.value.max_area_m2),
        ) {
            (Some(a), _) => fill(&tt.total, &[("area", num(a.value.0))]),
            (None, Some(f)) => fill(&tt.footprint, &[("area", num(f.0))]),
            (None, None) => tt.area_none.clone(),
        },
    );
    out.extend(shape_line(p));
    out.push(plot_line(p));
    out.push(match (&b.entry_side, &p.site.road_edge) {
        (Some(s), _) => {
            let key = serde_json::to_value(s.value).unwrap_or(Value::Null);
            let side = tt
                .sides
                .get(key.as_str().unwrap_or(""))
                .cloned()
                .unwrap_or_default();
            fill(&tt.entry, &[("side", side)])
        }
        _ => tt.entry_none.clone(),
    });
    if b.program.is_empty() {
        out.push(tt.rooms_none.clone());
    } else {
        let list: Vec<String> = b
            .program
            .iter()
            .map(|r| {
                // "Not less than" keeps the area named as the least, "not more than" as
                // the most (PR 3.12).
                let a = &r.area_m2.value;
                let (template, area) = if a.min == a.target && a.target.0 < a.max.0 {
                    (&tt.room_at_least, a.min.0)
                } else if a.max == a.target && a.min.0 < a.target.0 {
                    (&tt.room_at_most, a.max.0)
                } else {
                    (&tt.room, a.target.0)
                };
                fill(template, &[("name", r.name.clone()), ("area", num(area))])
            })
            .collect();
        out.push(fill(
            &tt.rooms,
            &[
                ("n", b.program.len().to_string()),
                ("list", list.join(sikkatu_model::lang::list_sep())),
            ],
        ));
        out.extend(crate::program::area_line(p));
        let mut floors: BTreeMap<u8, Vec<String>> = BTreeMap::new();
        for r in &b.program {
            if let Some(f) = floor_name(&r.level) {
                floors.entry(f).or_default().push(r.name.clone());
            }
        }
        for (f, names) in floors {
            out.push(fill(
                &tt.floor,
                &[
                    ("n", f.to_string()),
                    ("names", names.join(sikkatu_model::lang::list_sep())),
                ],
            ));
        }
        let name_of = |id: &str| {
            b.program
                .iter()
                .find(|r| r.id.as_str() == id)
                .map(|r| r.name.clone())
                .unwrap_or_default()
        };
        let pairs = |want: &dyn Fn(AdjacencyRule) -> bool| -> Vec<String> {
            b.program
                .iter()
                .flat_map(|r| {
                    r.adjacent
                        .iter()
                        .filter(|a| want(a.rel))
                        .map(|a| format!("{} \u{2014} {}", r.name, name_of(a.to.as_str())))
                })
                .collect()
        };
        // A link that must be is a door between the rooms (PR 3.12), not only nearness.
        let door = pairs(&|r| r == AdjacencyRule::Must);
        if !door.is_empty() {
            out.push(fill(
                &tt.door,
                &[("pairs", door.join(sikkatu_model::lang::list_sep()))],
            ));
        }
        let near = pairs(&|r| r == AdjacencyRule::Prefer);
        if !near.is_empty() {
            out.push(fill(
                &tt.near,
                &[("pairs", near.join(sikkatu_model::lang::list_sep()))],
            ));
        }
        let apart = pairs(&|r| r == AdjacencyRule::Avoid);
        if !apart.is_empty() {
            out.push(fill(
                &tt.apart,
                &[("pairs", apart.join(sikkatu_model::lang::list_sep()))],
            ));
        }
        let ens: Vec<String> = b
            .program
            .iter()
            .filter_map(|r| {
                r.ensuite_of
                    .as_ref()
                    .map(|e| format!("{} \u{2014} {}", r.name, name_of(e.as_str())))
            })
            .collect();
        if !ens.is_empty() {
            out.push(fill(
                &tt.ensuite,
                &[("pairs", ens.join(sikkatu_model::lang::list_sep()))],
            ));
        }
        let glass: Vec<String> = b
            .program
            .iter()
            .filter_map(|r| {
                let g = &r.glazing.as_ref()?.value;
                let name = ("name", r.name.clone());
                // The share along the sides the windows take, when the user named how
                // many (PR 3.15).
                let sides = |m: &BTreeMap<String, String>| {
                    g.sides
                        .and_then(|n| m.get(&n.to_string()).cloned())
                        .unwrap_or_default()
                };
                let floor = g.to_floor == Some(true);
                let mut text = match (g.share, g.sides) {
                    (Some(s), Some(_)) => fill(
                        &tt.glazing_share_sides,
                        &[
                            name,
                            ("pct", num(s.0 * 100.0)),
                            ("sides", sides(&tt.sides_of)),
                        ],
                    ),
                    (Some(s), None) => fill(&tt.glazing_share, &[name, ("pct", num(s.0 * 100.0))]),
                    (None, Some(_)) => {
                        fill(&tt.glazing_sides, &[name, ("sides", sides(&tt.sides_to))])
                    }
                    (None, None) if floor => fill(&tt.glazing_floor, &[name]),
                    (None, None) => fill(&tt.glazing_room, &[name]),
                };
                if floor && (g.share.is_some() || g.sides.is_some()) {
                    text = fill(&tt.glazing_floor_also, &[("text", text)]);
                }
                Some(match g.side.and_then(|s| key_of(&s)) {
                    Some(side) => {
                        let facade = tt.facades.get(&side).cloned().unwrap_or(side);
                        fill(&tt.glazing_side, &[("text", text), ("facade", facade)])
                    }
                    None => text,
                })
            })
            .collect();
        if !glass.is_empty() {
            out.push(fill(
                &tt.glazing,
                &[("list", glass.join(sikkatu_model::lang::list_sep()))],
            ));
        }
        let names_of = |want: &dyn Fn(&sikkatu_model::ProgramRoom) -> bool| -> Vec<String> {
            b.program
                .iter()
                .filter(|r| want(r))
                .map(|r| r.name.clone())
                .collect()
        };
        let high = names_of(&|r| r.double_height.as_ref().is_some_and(|h| h.value));
        if !high.is_empty() {
            out.push(fill(
                &tt.double_height,
                &[("names", high.join(sikkatu_model::lang::list_sep()))],
            ));
        }
        let dark = names_of(&|r| r.daylight.as_ref().is_some_and(|d| !d.value));
        if !dark.is_empty() {
            out.push(fill(
                &tt.no_windows,
                &[("names", dark.join(sikkatu_model::lang::list_sep()))],
            ));
        }
    }
    if let Some(h) = &b.storey_height_mm {
        out.push(fill(
            &tt.storey_height,
            &[("m", num(h.value.0 as f64 / 1000.0))],
        ));
    }
    if let Some(n) = &b.occupants {
        out.push(fill(&tt.occupants, &[("n", n.value.to_string())]));
    }
    out.push(match &b.roof {
        Some(r) => fill(&tt.roof, &[("roof", roof_words(&r.value))]),
        None => {
            // Over the middle part of a U a hip (PR 5.7).
            let rules = sikkatu_model::catalog::roof_rules();
            let u = b.footprint.as_ref();
            let u = u.is_some_and(|f| f.value.shape == FootprintShape::U);
            let own = key_of(&[rules.default_kind, rules.outline_kind][usize::from(u)]);
            let name = own.and_then(|k| tt.roofs.get(&k).cloned());
            fill(&tt.roof_none, &[("roof", name.unwrap_or_default())])
        }
    });
    out.extend(walls_line(p));
    if !b.features.is_empty() {
        let list: Vec<String> = b
            .features
            .iter()
            .map(|f| {
                tt.feature_names
                    .get(&f.value)
                    .cloned()
                    .unwrap_or_else(|| f.value.clone())
            })
            .collect();
        out.push(fill(
            &tt.features,
            &[("list", list.join(sikkatu_model::lang::list_sep()))],
        ));
    }
    if let Some(s) = &b.style {
        out.push(fill(&tt.style, &[("text", s.value.clone())]));
    }
    if let Some(bu) = &b.budget {
        let total = bu
            .value
            .total
            .map(|x| sikkatu_model::lang::money(x.0))
            .unwrap_or_default();
        out.push(fill(
            &tt.budget,
            &[("total", total), ("currency", bu.value.currency.clone())],
        ));
    }
    let refused: Vec<String> = b
        .refused_rooms
        .iter()
        .map(|r| kind_name(r.value))
        .chain(b.refused_features.iter().map(|f| {
            tt.feature_names
                .get(&f.value)
                .cloned()
                .unwrap_or_else(|| f.value.clone())
        }))
        .collect();
    if !refused.is_empty() {
        out.push(fill(
            &tt.refused,
            &[("list", refused.join(sikkatu_model::lang::list_sep()))],
        ));
    }
    if !b.notes.is_empty() {
        let list: Vec<String> = b.notes.iter().map(|n| n.value.clone()).collect();
        out.push(fill(&tt.notes, &[("list", list.join("; "))]));
    }
    out
}

/// The name a value serializes to (`front`, `N`).
fn key_of<T: Serialize>(v: &T) -> Option<String> {
    serde_json::to_value(v)
        .ok()
        .and_then(|x| x.as_str().map(str::to_string))
}

/// The roof the user wants, in the words of the summary: its kind and all he said of it.
fn roof_words(r: &sikkatu_model::RoofWish) -> String {
    let tt = t();
    let kind = key_of(&r.kind).and_then(|k| tt.roofs.get(&k).cloned());
    let mut out = kind.unwrap_or_default();
    if let Some(d) = r.slope_deg {
        out = fill(&tt.roof_slope, &[("roof", out), ("deg", num(d.0))]);
    }
    let metres = |mm: sikkatu_model::Mm| num(mm.0 as f64 / 1000.0);
    if let Some(e) = &r.edge {
        out.push_str(&match e.slope_deg {
            Some(d) => fill(&tt.roof_edge, &[("deg", num(d.0))]),
            None => tt.roof_edge_gentle.clone(),
        });
        if let Some(w) = e.width_mm {
            out.push_str(&fill(&tt.roof_edge_width, &[("m", metres(w))]));
        }
    }
    if let Some(o) = r.overhang_mm {
        out.push_str(&fill(&tt.roof_overhang, &[("m", metres(o))]));
    } else if let Some(k) = r.eaves.and_then(|e| key_of(&e)) {
        out.push_str(tt.roof_eaves.get(&k).map_or("", String::as_str));
    }
    if let Some(m) = r.top_mm {
        out.push_str(&fill(&tt.roof_top, &[("m", metres(m))]));
    }
    if let Some(p) = r.paving {
        out.push_str(tt.roof_paving.get(p.as_str()).map_or("", String::as_str));
    }
    out
}

/// The outside walls as the user has said them, each layer with its thickness; what they left
/// unsaid is there too, so that they see it before they agree.
fn walls_line(p: &Project) -> Option<String> {
    p.design_settings.wall_layers.as_ref()?;
    let tt = t();
    let m = sikkatu_model::walls::made(p);
    // The words of the program go on in a sentence; a name of a product stays as it is.
    let word = |l: &sikkatu_model::walls::Layer| {
        let mut c = l.name.chars();
        match (c.next(), c.clone().next()) {
            (Some(a), Some(b)) if a.is_uppercase() && b.is_lowercase() && !l.product => {
                a.to_lowercase().chain(c).collect()
            }
            _ => l.name.clone(),
        }
    };
    let one = |l: &sikkatu_model::walls::Layer| {
        fill(
            &tt.wall_layer,
            &[("name", word(l)), ("mm", l.mm.to_string())],
        )
    };
    let layers: Vec<String> = m.outer.iter().map(one).collect();
    let mm: i64 = m.outer.iter().map(|l| l.mm).sum();
    let sep = sikkatu_model::lang::list_sep();
    let vars = [("layers", layers.join(sep)), ("mm", mm.to_string())];
    Some(fill(&tt.walls, &vars))
}

fn plot_line(p: &Project) -> String {
    let tt = t();
    let Some(b) = &p.site.boundary else {
        return tt.plot_none.clone();
    };
    let setbacks = p.site.setbacks.as_ref().map_or_else(String::new, |s| {
        let mut v: Vec<String> = s.value.iter().map(|m| num(m.0 as f64 / 1000.0)).collect();
        v.dedup();
        v.join("/")
    });
    let pts = &b.value;
    let xs: Vec<i64> = pts.iter().map(|q| q.0 .0).collect();
    let ys: Vec<i64> = pts.iter().map(|q| q.1 .0).collect();
    let rect = pts.len() == 4
        && pts.iter().all(|q| {
            (q.0 .0 == *xs.iter().min().unwrap_or(&0) || q.0 .0 == *xs.iter().max().unwrap_or(&0))
                && (q.1 .0 == *ys.iter().min().unwrap_or(&0)
                    || q.1 .0 == *ys.iter().max().unwrap_or(&0))
        });
    if rect {
        let w = (xs.iter().max().unwrap_or(&0) - xs.iter().min().unwrap_or(&0)) as f64 / 1000.0;
        let d = (ys.iter().max().unwrap_or(&0) - ys.iter().min().unwrap_or(&0)) as f64 / 1000.0;
        fill(
            &tt.plot_rect,
            &[("w", num(w)), ("d", num(d)), ("setbacks", setbacks)],
        )
    } else {
        let area = poly(pts).area() as f64 / 1e6;
        fill(
            &tt.plot_contour,
            &[
                ("n", pts.len().to_string()),
                ("area", num(area)),
                ("setbacks", setbacks),
            ],
        )
    }
}

/// The summary: at most `max_lines` lines, the assumptions last.
pub fn summary(p: &Project) -> String {
    let tt = t();
    let mut lines = vec![tt.title.clone()];
    lines.extend(state_lines(p));
    let m = missing(p);
    if !m.blocking.is_empty() {
        let list: Vec<String> = m.blocking.iter().map(|f| f.label.clone()).collect();
        lines.push(fill(
            &tt.missing,
            &[("list", list.join(sikkatu_model::lang::list_sep()))],
        ));
    }
    let assumed: Vec<String> = p
        .brief
        .assumptions
        .iter()
        .map(|a| fill(&tt.assumption, &[("text", a.text.clone())]))
        .collect();
    if !assumed.is_empty() && lines.len() + 2 <= tt.max_lines {
        lines.push(tt.assumptions.clone());
        let room = tt.max_lines - lines.len();
        if assumed.len() <= room {
            lines.extend(assumed);
        } else {
            lines.extend(assumed[..room - 1].iter().cloned());
            let rest = assumed.len() - (room - 1);
            lines.push(fill(&tt.more, &[("n", rest.to_string())]));
        }
    }
    lines.truncate(tt.max_lines);
    lines.join("\n")
}
