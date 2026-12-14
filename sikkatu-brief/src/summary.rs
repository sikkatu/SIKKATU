// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the brief lacks (`brief.missing`), whether its rooms fit (`brief-infeasible`) and
//! its summary for the user (`brief.summary`). The summary is built from the data of the
//! brief with the templates of `data/brief_summary_ru.json`, not written by a model: the
//! user confirms exactly what the planner gets. Its hash is the content hash of `site`
//! and `brief` without the confirmation, so any change of either makes a shown summary
//! stale (`summary-stale`).

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sikkatu_model::units::poly;
use sikkatu_model::{
    content_hash, AdjacencyRule, Code, Impact, Issue, ProgramLevel, Project, RoomKind, Sha256Hex,
};

use crate::data::{defaults, kind_key, OptionData};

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
    floor: String,
    near: String,
    apart: String,
    ensuite: String,
    glazing: String,
    glazing_share: String,
    glazing_floor: String,
    glazing_room: String,
    roof: String,
    roofs: BTreeMap<String, String>,
    features: String,
    feature_names: BTreeMap<String, String>,
    style: String,
    budget: String,
    missing: String,
    assumptions: String,
    assumption: String,
    more: String,
    kind_names: BTreeMap<String, String>,
    infeasible: String,
    limit_site: String,
    limit_footprint: String,
    limit_total: String,
}

fn t() -> &'static Templates {
    static T: OnceLock<Templates> = OnceLock::new();
    T.get_or_init(|| {
        serde_json::from_str(include_str!("../../data/brief_summary_ru.json"))
            .expect("data/brief_summary_ru.json fits its type")
    })
}

fn fill(template: &str, vars: &[(&str, String)]) -> String {
    let mut s = template.to_string();
    for (k, v) in vars {
        s = s.replace(&format!("{{{k}}}"), v);
    }
    s
}

/// A number as the Russian texts write it: tenths at most, a decimal comma.
pub fn num(x: f64) -> String {
    let r = (x * 10.0).round() / 10.0;
    if r.fract() == 0.0 {
        format!("{}", r as i64)
    } else {
        format!("{r:.1}").replace('.', ",")
    }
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
        .join(", ")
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

/// The blocking fields, in the order they are asked about.
pub const BLOCKING: [&str; 5] = [
    "levels_count",
    "bedrooms",
    "total_area_m2",
    "site.boundary",
    "entry_side",
];

fn is_empty_field(p: &Project, field: &str) -> bool {
    let b = &p.brief;
    match field {
        "levels_count" => b.levels_count.is_none(),
        "bedrooms" => !b.program.iter().any(|r| r.kind == RoomKind::Bedroom),
        "total_area_m2" => {
            b.total_area_m2.is_none()
                && b.footprint
                    .as_ref()
                    .is_none_or(|f| f.value.max_area_m2.is_none())
        }
        "site.boundary" => p.site.boundary.is_none(),
        "entry_side" => b.entry_side.is_none() && p.site.road_edge.is_none(),
        "roof" => b.roof.is_none(),
        "budget" => b.budget.is_none(),
        _ => false,
    }
}

/// What the brief lacks, at most `questions_per_round` questions, and its findings.
pub fn missing(p: &Project) -> Missing {
    let d = defaults();
    let field = |f: &str, impact| Field {
        field: f.to_string(),
        label: d.label(f),
        impact,
    };
    let blocking: Vec<Field> = BLOCKING
        .iter()
        .filter(|f| is_empty_field(p, f))
        .map(|f| field(f, Impact::High))
        .collect();
    let other: Vec<Field> = ["roof", "budget"]
        .iter()
        .filter(|f| is_empty_field(p, f))
        .map(|f| field(f, Impact::Low))
        .collect();
    let questions = blocking
        .iter()
        .filter_map(|f| {
            d.questions.get(&f.field).map(|q| Question {
                field: f.field.clone(),
                text: q.text.clone(),
                options: q.options.clone(),
                default: q.default,
            })
        })
        .take(d.questions_per_round)
        .collect();
    let mut issues: Vec<Issue> = blocking
        .iter()
        .map(|f| {
            Issue::new(
                Code::BriefMissingBlocking,
                Vec::new(),
                &[("detail", f.label.clone())],
            )
            .with_data("field", json!(f.field))
        })
        .collect();
    issues.extend(infeasible(p));
    Missing {
        blocking,
        other,
        questions,
        issues,
    }
}

/// The area of the plot inside its setbacks, m², when both are known.
pub fn buildable_m2(p: &Project) -> Option<f64> {
    let b = p.site.boundary.as_ref()?;
    let s = p.site.setbacks.as_ref()?;
    let offs: Vec<i64> = s.value.iter().map(|m| m.0).collect();
    let region = poly(&b.value).buildable(&offs).ok()?;
    Some(region.area() as f64 / 1e6)
}

/// `brief-infeasible`: the smallest areas of the rooms add up to more than the house can
/// hold: the plot inside its setbacks or the footprint, times the storeys, or the area of
/// the house the user named. The message gives both numbers.
pub fn infeasible(p: &Project) -> Option<Issue> {
    let b = &p.brief;
    if b.program.is_empty() {
        return None;
    }
    let sum: f64 = b.program.iter().map(|r| r.area_m2.value.min.0).sum();
    let levels = b.levels_count.as_ref().map(|l| f64::from(l.value));
    let mut limits: Vec<(f64, String)> = Vec::new();
    if let (Some(area), Some(n)) = (buildable_m2(p), levels) {
        let cap = area * n;
        let vars = [("area", num(area)), ("levels", num(n)), ("cap", num(cap))];
        limits.push((cap, fill(&t().limit_site, &vars)));
    }
    let fp = b.footprint.as_ref().and_then(|f| f.value.max_area_m2);
    if let (Some(area), Some(n)) = (fp, levels) {
        let cap = area.0 * n;
        let vars = [("area", num(area.0)), ("levels", num(n)), ("cap", num(cap))];
        limits.push((cap, fill(&t().limit_footprint, &vars)));
    }
    if let Some(total) = &b.total_area_m2 {
        let cap = total.value.0;
        limits.push((cap, fill(&t().limit_total, &[("cap", num(cap))])));
    }
    let (cap, limit) = limits.into_iter().min_by(|a, b| a.0.total_cmp(&b.0))?;
    if sum <= cap {
        return None;
    }
    let detail = fill(&t().infeasible, &[("sum", num(sum)), ("limit", limit)]);
    Some(
        Issue::new(Code::BriefInfeasible, Vec::new(), &[("detail", detail)])
            .with_data("sum_min_m2", json!(sum))
            .with_data("capacity_m2", json!(cap)),
    )
}

/// The hash a summary is shown and confirmed with: `site` and `brief` without the
/// confirmation itself.
pub fn summary_hash(p: &Project) -> Sha256Hex {
    let mut brief = p.brief.clone();
    brief.confirmed = None;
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
                fill(
                    &tt.room,
                    &[
                        ("name", r.name.clone()),
                        ("area", num(r.area_m2.value.target.0)),
                    ],
                )
            })
            .collect();
        out.push(fill(
            &tt.rooms,
            &[
                ("n", b.program.len().to_string()),
                ("list", list.join(", ")),
            ],
        ));
        let mut floors: BTreeMap<u8, Vec<String>> = BTreeMap::new();
        for r in &b.program {
            if let Some(f) = floor_name(&r.level) {
                floors.entry(f).or_default().push(r.name.clone());
            }
        }
        for (f, names) in floors {
            out.push(fill(
                &tt.floor,
                &[("n", f.to_string()), ("names", names.join(", "))],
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
        let near = pairs(&|r| r != AdjacencyRule::Avoid);
        if !near.is_empty() {
            out.push(fill(&tt.near, &[("pairs", near.join(", "))]));
        }
        let apart = pairs(&|r| r == AdjacencyRule::Avoid);
        if !apart.is_empty() {
            out.push(fill(&tt.apart, &[("pairs", apart.join(", "))]));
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
            out.push(fill(&tt.ensuite, &[("pairs", ens.join(", "))]));
        }
        let glass: Vec<String> = b
            .program
            .iter()
            .filter_map(|r| {
                let g = &r.glazing.as_ref()?.value;
                let name = ("name", r.name.clone());
                Some(match (g.share, g.to_floor) {
                    (Some(s), _) => fill(&tt.glazing_share, &[name, ("pct", num(s.0 * 100.0))]),
                    (None, Some(true)) => fill(&tt.glazing_floor, &[name]),
                    _ => fill(&tt.glazing_room, &[name]),
                })
            })
            .collect();
        if !glass.is_empty() {
            out.push(fill(&tt.glazing, &[("list", glass.join(", "))]));
        }
    }
    if let Some(r) = &b.roof {
        let key = serde_json::to_value(r.value.kind).unwrap_or(Value::Null);
        let name = tt
            .roofs
            .get(key.as_str().unwrap_or(""))
            .cloned()
            .unwrap_or_default();
        out.push(fill(&tt.roof, &[("roof", name)]));
    }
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
        out.push(fill(&tt.features, &[("list", list.join(", "))]));
    }
    if let Some(s) = &b.style {
        out.push(fill(&tt.style, &[("text", s.value.clone())]));
    }
    if let Some(bu) = &b.budget {
        let total = bu.value.total.map(|x| num(x.0)).unwrap_or_default();
        out.push(fill(
            &tt.budget,
            &[("total", total), ("currency", bu.value.currency.clone())],
        ));
    }
    out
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
        lines.push(fill(&tt.missing, &[("list", list.join(", "))]));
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
