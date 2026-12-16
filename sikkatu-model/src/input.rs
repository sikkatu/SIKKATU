// SPDX-License-Identifier: AGPL-3.0-or-later
//! The checks of the inputs: the plot has a boundary, the borehole logs are in order and
//! believable, the brief has its blocking fields and its rooms fit. Pure functions of
//! the model shared by `sikkatu-brief` (its operations answer with them) and
//! `sikkatu-verify` (the check `input` of `verify.all`), so both say the same words. The
//! words of the brief come from `data/defaults/brief.json` (the names of the fields) and
//! `data/brief_summary_ru.json` (the message of `brief-infeasible`).
//!
//! The sketch findings (`sketch-*`) are not here: they belong to the drawing, which the
//! model does not hold; `sketch.read` gives them and writes nothing while one of them
//! is an error.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use crate::issue::{Code, Issue};
use crate::model::{Brief, Geology, Project, RoomKind, Sample};
use crate::units::{poly, Mm};
use serde::Deserialize;
use serde_json::json;

/// `mm` in the texts of the findings.
const MM: &str = "\u{43c}\u{43c}";

/// A number as the Russian texts write it: tenths at most, a decimal comma.
pub fn num(x: f64) -> String {
    let r = (x * 10.0).round() / 10.0;
    if r.fract() == 0.0 {
        format!("{}", r as i64)
    } else {
        format!("{r:.1}").replace('.', ",")
    }
}

fn fill(template: &str, vars: &[(&str, String)]) -> String {
    let mut s = template.to_string();
    for (k, v) in vars {
        s = s.replace(&format!("{{{k}}}"), v);
    }
    s
}

// ---------------------------------------------------------------- site

/// `site-no-boundary`: the plot has no contour.
pub fn site_issues(p: &Project) -> Vec<Issue> {
    if p.site.boundary.is_some() {
        return Vec::new();
    }
    vec![Issue::new(Code::SiteNoBoundary, Vec::new(), &[])]
}

// ---------------------------------------------------------------- geology

/// The liquidity index of a sample, when it has its water content and both limits and
/// the limits differ.
pub fn liquidity_index(s: &Sample) -> Option<f64> {
    let (w, ll, pl) = (s.w_pct?.0, s.ll_pct?.0, s.pl_pct?.0);
    (ll > pl).then(|| (w - pl) / (ll - pl))
}

/// The findings of one borehole log: `geology-depth-order` (a sample starts above the
/// end of the one before it, or ends above its start), `geology-gwt-missing` (no water
/// level) and `geology-n-suspect` (`n` of 0 or above 100, or a sample the laboratory
/// calls soft, `IL` above 0.5, with more than 30 blows).
pub fn borehole_issues(id: &str, gwt_depth_mm: Option<Mm>, samples: &[Sample]) -> Vec<Issue> {
    let ids = || vec![id.to_string()];
    let mut out = Vec::new();
    let mut prev: Option<&Sample> = None;
    for s in samples {
        let bad_self = s.to_mm.0 <= s.from_mm.0;
        let bad_prev = prev.is_some_and(|q| s.from_mm.0 < q.to_mm.0);
        if bad_self || bad_prev {
            let detail = match prev {
                Some(q) if bad_prev => {
                    format!(
                        "{}\u{2013}{} {MM}, {}\u{2013}{} {MM}",
                        q.from_mm.0, q.to_mm.0, s.from_mm.0, s.to_mm.0
                    )
                }
                _ => format!("{}\u{2013}{} {MM}", s.from_mm.0, s.to_mm.0),
            };
            out.push(
                Issue::new(Code::GeologyDepthOrder, ids(), &[("detail", detail)])
                    .with_data("from_mm", json!(s.from_mm.0)),
            );
        }
        prev = Some(s);
    }
    if gwt_depth_mm.is_none() {
        out.push(Issue::new(Code::GeologyGwtMissing, ids(), &[]));
    }
    for s in samples {
        let il = liquidity_index(s);
        let Some(n) = s.n else { continue };
        let odd = n == 0 || n > 100;
        let soft = il.is_some_and(|x| x > 0.5) && n > 30;
        if !(odd || soft) {
            continue;
        }
        let mut detail = format!("{} {MM}: N {n}", s.from_mm.0);
        if let Some(x) = il.filter(|_| soft) {
            detail.push_str(&format!(", IL {}", num2(x)));
        }
        let mut issue = Issue::new(Code::GeologyNSuspect, ids(), &[("detail", detail)])
            .with_data("from_mm", json!(s.from_mm.0))
            .with_data("n", json!(n));
        if let Some(x) = il.filter(|_| soft) {
            issue = issue.with_data("il", json!((x * 100.0).round() / 100.0));
        }
        out.push(issue);
    }
    out
}

/// The limits a value of a sample of a report keeps (PR 3.9): water content 0 to
/// 150 %, unit weight 12 to 24 kN/m3, blows 0 to 100 (a refusal is a remark of its own),
/// liquidity index -1 to 2. A value outside is a mistake of the report or of its reading.
pub const SAMPLE_LIMITS: [(&str, f64, f64); 4] = [
    ("w_pct", 0.0, 150.0),
    ("gamma_kn_m3", 12.0, 24.0),
    ("n", 0.0, 100.0),
    ("il", -1.0, 2.0),
];

/// The values of a sample outside [`SAMPLE_LIMITS`]: the field, the value, its limits. The
/// blows of a refusal are not judged by the limits.
pub fn sample_out_of_limits(s: &Sample) -> Vec<(&'static str, f64, f64, f64)> {
    let refusal = s.refusal || s.pen_mm.is_some();
    let values = [
        ("w_pct", s.w_pct.map(|x| x.0)),
        ("gamma_kn_m3", s.gamma_kn_m3.map(|x| x.0)),
        ("n", s.n.filter(|_| !refusal).map(f64::from)),
        ("il", liquidity_index(s)),
    ];
    let mut out = Vec::new();
    for ((field, v), (_, lo, hi)) in values.into_iter().zip(SAMPLE_LIMITS) {
        if let Some(v) = v {
            if v < lo || v > hi {
                out.push((field, v, lo, hi));
            }
        }
    }
    out
}

/// Whether a sample starts inside its borehole: at or below the ground and not below
/// the depth of the borehole (the last SPT drive goes 450 mm under it).
pub fn sample_inside(s: &Sample, end_mm: Mm) -> bool {
    s.from_mm.0 >= 0 && s.from_mm.0 <= end_mm.0
}

/// Hundredths with a decimal comma.
fn num2(x: f64) -> String {
    format!("{:.2}", (x * 100.0).round() / 100.0).replace('.', ",")
}

/// The findings of every borehole of the block. A block without boreholes is not a
/// finding here: the architecture is planned without them, and the foundation says
/// `geology-missing` when it needs them.
pub fn geology_issues(g: &Geology) -> Vec<Issue> {
    g.boreholes
        .iter()
        .flat_map(|b| borehole_issues(b.id.as_str(), b.gwt_depth_mm, &b.samples))
        .collect()
}

// ---------------------------------------------------------------- brief

#[derive(Deserialize)]
struct Labels {
    labels: BTreeMap<String, String>,
}

#[derive(Deserialize)]
struct Infeasible {
    infeasible: String,
    limit_site: String,
    limit_footprint: String,
    limit_total: String,
}

fn labels() -> &'static BTreeMap<String, String> {
    static L: OnceLock<BTreeMap<String, String>> = OnceLock::new();
    L.get_or_init(|| {
        let f: Labels = serde_json::from_str(include_str!("../../data/defaults/brief.json"))
            .expect("data/defaults/brief.json has labels");
        f.labels
    })
}

fn infeasible_texts() -> &'static Infeasible {
    static T: OnceLock<Infeasible> = OnceLock::new();
    T.get_or_init(|| {
        serde_json::from_str(include_str!("../../data/brief_summary_ru.json"))
            .expect("data/brief_summary_ru.json has the texts of brief-infeasible")
    })
}

/// The name of a field of the brief in the texts.
pub fn label(field: &str) -> String {
    labels()
        .get(field)
        .cloned()
        .unwrap_or_else(|| field.to_string())
}

/// The blocking fields, in the order they are asked about.
pub const BLOCKING: [&str; 5] = [
    "levels_count",
    "bedrooms",
    "total_area_m2",
    "site.boundary",
    "entry_side",
];

/// Whether a field of the brief (`roof`, `budget` too) is empty.
pub fn is_empty_field(p: &Project, field: &str) -> bool {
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
    let t = infeasible_texts();
    let sum: f64 = b.program.iter().map(|r| r.area_m2.value.min.0).sum();
    let levels = b.levels_count.as_ref().map(|l| f64::from(l.value));
    let mut limits: Vec<(f64, String)> = Vec::new();
    if let (Some(area), Some(n)) = (buildable_m2(p), levels) {
        let cap = area * n;
        let vars = [("area", num(area)), ("levels", num(n)), ("cap", num(cap))];
        limits.push((cap, fill(&t.limit_site, &vars)));
    }
    let fp = b.footprint.as_ref().and_then(|f| f.value.max_area_m2);
    if let (Some(area), Some(n)) = (fp, levels) {
        let cap = area.0 * n;
        let vars = [("area", num(area.0)), ("levels", num(n)), ("cap", num(cap))];
        limits.push((cap, fill(&t.limit_footprint, &vars)));
    }
    if let Some(total) = &b.total_area_m2 {
        let cap = total.value.0;
        limits.push((cap, fill(&t.limit_total, &[("cap", num(cap))])));
    }
    let (cap, limit) = limits.into_iter().min_by(|a, b| a.0.total_cmp(&b.0))?;
    if sum <= cap {
        return None;
    }
    let detail = fill(&t.infeasible, &[("sum", num(sum)), ("limit", limit)]);
    Some(
        Issue::new(Code::BriefInfeasible, Vec::new(), &[("detail", detail)])
            .with_data("sum_min_m2", json!(sum))
            .with_data("capacity_m2", json!(cap)),
    )
}

/// `brief-missing-blocking` for each empty blocking field, then `brief-infeasible`.
pub fn brief_issues(p: &Project) -> Vec<Issue> {
    let mut out: Vec<Issue> = BLOCKING
        .iter()
        .filter(|f| is_empty_field(p, f))
        .map(|f| {
            Issue::new(
                Code::BriefMissingBlocking,
                Vec::new(),
                &[("detail", label(f))],
            )
            .with_data("field", json!(f))
        })
        .collect();
    out.extend(infeasible(p));
    out
}

/// Whether the brief is checked: always, except in a project drawn by hand, which has
/// rooms in `arch` and no brief at all (the samples `house-a` and `house-b`).
pub fn brief_applies(p: &Project) -> bool {
    let drawn = !p.arch.spaces.is_empty() || !p.arch.walls.is_empty();
    !(drawn && p.brief == Brief::default())
}

/// Every finding of the inputs the model holds: the plot, the boreholes, the brief.
pub fn input_issues(p: &Project) -> Vec<Issue> {
    let mut out = site_issues(p);
    out.extend(geology_issues(&p.geology));
    if brief_applies(p) {
        out.extend(brief_issues(p));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Borehole, PageRef};
    use crate::units::Real;
    use crate::{BhId, Timestamp, Title, Uuid};

    fn sample(from: i64, n: u32, w: f64, ll: Option<f64>, pl: Option<f64>) -> Sample {
        Sample {
            from_mm: Mm(from),
            to_mm: Mm(from + 450),
            method: "ss".into(),
            uscs: Some("CL".into()),
            n: Some(n),
            pen_mm: None,
            refusal: false,
            w_pct: Some(Real(w)),
            ll_pct: ll.map(Real),
            pl_pct: pl.map(Real),
            gamma_kn_m3: None,
            uc_pocket_kpa: None,
            qu_kpa: None,
            src: PageRef {
                page: 1,
                quote: None,
            },
        }
    }

    #[test]
    fn a_soft_sample_with_many_blows_is_suspect() {
        // th-geo-01, BH-3 at 6.0 m: W 32.7, LL 40.1, PL 21.2, N 57 gives IL 0.61.
        let s = vec![
            sample(1000, 41, 24.5, Some(41.3), Some(20.0)),
            sample(6000, 57, 32.7, Some(40.1), Some(21.2)),
            sample(7500, 79, 31.4, None, None),
        ];
        let out = borehole_issues("bh-3", Some(Mm(1500)), &s);
        let codes: Vec<&str> = out.iter().map(|i| i.code.as_str()).collect();
        assert_eq!(codes, ["geology-n-suspect"]);
        assert_eq!(out[0].ids, ["bh-3"]);
        assert!(out[0].message.contains("IL 0,61"), "{}", out[0].message);
    }

    #[test]
    fn samples_keep_their_limits_and_their_borehole() {
        let mut s = sample(1000, 41, 24.5, Some(41.3), Some(20.0));
        assert!(sample_out_of_limits(&s).is_empty());
        s.w_pct = Some(Real(160.0));
        s.gamma_kn_m3 = Some(Real(28.7));
        s.n = Some(120);
        let found: Vec<&str> = sample_out_of_limits(&s).iter().map(|x| x.0).collect();
        // IL (160 - 20) / 21.3 is above 2 as well.
        assert_eq!(found, ["w_pct", "gamma_kn_m3", "n", "il"]);
        // The blows of a refusal are a remark of their own.
        s.refusal = true;
        assert!(!sample_out_of_limits(&s).iter().any(|x| x.0 == "n"));
        assert!(sample_inside(&s, Mm(1000)));
        assert!(!sample_inside(&s, Mm(900)));
    }

    #[test]
    fn depths_out_of_order_and_no_water() {
        let mut s = vec![
            sample(2500, 10, 20.0, None, None),
            sample(1000, 0, 20.0, None, None),
        ];
        let codes = |out: Vec<Issue>| {
            out.iter()
                .map(|i| i.code.as_str().to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            codes(borehole_issues("bh-1", None, &s)),
            [
                "geology-depth-order",
                "geology-gwt-missing",
                "geology-n-suspect"
            ]
        );
        s.reverse();
        s[0].n = Some(5);
        assert!(borehole_issues("bh-1", Some(Mm(900)), &s).is_empty());
    }

    #[test]
    fn a_hand_drawn_project_has_no_brief_to_check() {
        let mut p = Project::new(
            Uuid::parse("00000000-0000-4000-8000-000000000001").unwrap(),
            Title::parse("t").unwrap(),
            Timestamp::parse("2026-01-01T00:00:00Z").unwrap(),
        );
        let codes = |p: &Project| {
            input_issues(p)
                .iter()
                .map(|i| i.code.as_str())
                .collect::<Vec<_>>()
                .join(" ")
        };
        assert_eq!(
            codes(&p),
            "site-no-boundary brief-missing-blocking brief-missing-blocking \
             brief-missing-blocking brief-missing-blocking brief-missing-blocking"
        );
        p.geology.boreholes.push(Borehole {
            id: BhId::new(1),
            label: None,
            lat: None,
            lon: None,
            x_mm: Mm(0),
            y_mm: Mm(0),
            ground_z_mm: Mm(0),
            gwt_depth_mm: None,
            end_mm: Mm(6000),
            samples: Vec::new(),
            layers: Vec::new(),
            origin: None,
        });
        assert!(codes(&p).contains("geology-gwt-missing"));
        assert!(brief_applies(&p));
    }
}
