// SPDX-License-Identifier: AGPL-3.0-or-later
//! The check `plan`: the hard requirements of a plan that can be judged without
//! openings, stairs and roofs, and its two warnings.
//! The generator of plans (`sikkatu-plan`) keeps only variants this check passes, by
//! calling [`plan_issues`] on each.
//!
//! - Rooms: the rooms of a storey do not overlap (`plan-room-overlap`) and leave no hole
//!   and no separate piece (`plan-gap`).
//! - Setbacks: the rooms with the outer half of the outside walls lie inside the plot minus
//!   its setbacks, and the plot keeps the free share of land of `data/plan_rules.json`
//!   (Thai Ministerial Regulation 55, clause 33) (`plan-outside-buildable`).
//! - One outline: every storey has the outline of the lowest one (`plan-footprint-mismatch`).
//! - The grid: every wall lies on an axis of the grid within its extent (`wall-off-grid`).
//! - Spans: no span of the light frame is longer than the hard limit (`span-over-limit`);
//!   a column of the frame inside a room of the lowest storey is `column-in-room`.
//! - For a plan made from the brief (`arch.derived_from` is set): the net area of a
//!   room of the program within its `min…max` (`room-area-low`, `room-area-high`),
//!   its width by the inner faces (`room-width-low`), the rooms, their kinds,
//!   storeys and `must` neighbours as the program says (`program-mismatch`), and a room
//!   out of proportion with its fair share (`room-area-off-target`). A plan drawn by
//!   hand without a brief (`house-a`) has no program to hold against.
//!
//! The geometry is orthogonal, as the plans of v1 are: rooms are cut into the cells of a
//! [`Raster`] and every area is an exact sum. A contour with a slanted side is left to
//! the checks of the model.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use serde::Deserialize;
use serde_json::json;
use sikkatu_geom::ortho::{is_orthogonal, minus, or, Mask, Raster, Rect};
use sikkatu_geom::{difference, Poly};
use sikkatu_model::frame::{frame_rules, light_frame};
use sikkatu_model::input::num;
use sikkatu_model::program::{fair_targets, kind_data, plan_rules, room_min_width_mm};
use sikkatu_model::units::poly;
use sikkatu_model::{
    AdjacencyRule, Code, GridDir, Issue, Level, ProgramLevel, Project, Space, Wall,
};

use crate::check::{Check, CheckCtx, CheckReport, Scope};

/// The id of the check.
pub const PLAN: &str = "plan";

/// The texts of the details (`data/plan_texts_ru.json`).
#[derive(Deserialize)]
pub struct PlanTexts {
    pub overlap: String,
    pub gap_hole: String,
    pub gap_pieces: String,
    pub outside: String,
    pub open_space: String,
    pub area_low: String,
    pub area_high: String,
    pub width_low: String,
    pub off_grid: String,
    pub off_grid_slanted: String,
    pub mismatch_levels: String,
    pub missing_room: String,
    pub wrong_kind: String,
    pub extra_room: String,
    pub wrong_level: String,
    pub not_neighbours: String,
    pub span: String,
    pub off_target: String,
    pub column: String,
    pub hall_name: String,
    pub stair_name: String,
    pub level_name: String,
    pub wall_external: String,
    pub wall_internal: String,
    pub masonry: String,
    pub axis_letters: Vec<String>,
    pub explain: String,
    pub criteria: BTreeMap<String, String>,
    pub no_candidate: String,
    pub no_footprint: String,
    pub no_layout: String,
    pub relax: BTreeMap<String, String>,
}

/// The texts, read once.
pub fn plan_texts() -> &'static PlanTexts {
    static T: OnceLock<PlanTexts> = OnceLock::new();
    T.get_or_init(|| {
        serde_json::from_str(include_str!("../../data/plan_texts_ru.json"))
            .expect("data/plan_texts_ru.json has the texts of the plan")
    })
}

/// `template` with `{key}` replaced by the values.
pub fn fill(template: &str, vars: &[(&str, String)]) -> String {
    let mut s = template.to_string();
    for (k, v) in vars {
        s = s.replace(&format!("{{{k}}}"), v);
    }
    s
}

fn m2(mm2: i128) -> String {
    num(mm2 as f64 / 1e6)
}

/// The storeys from the lowest up.
pub fn levels_in_order(p: &Project) -> Vec<&Level> {
    let mut v: Vec<&Level> = p.levels.iter().collect();
    v.sort_by(|a, b| {
        a.elevation_mm
            .cmp(&b.elevation_mm)
            .then_with(|| a.id.cmp(&b.id))
    });
    v
}

/// The thickness of a wall by its type; the internal default when the type is unknown.
pub fn wall_thickness(p: &Project, w: &Wall) -> i64 {
    p.lib
        .wall_types
        .iter()
        .find(|t| t.id == w.wall_type)
        .map_or(plan_rules().wall_internal_mm, |t| t.thickness_mm.0)
}

/// The width and the depth of a rectangular room by the inner faces: the axis sizes
/// less half the thickness of the thickest wall along each side (nothing where a side
/// has no wall, as the open side of a carport).
pub fn net_dims(p: &Project, s: &Space) -> Option<(i64, i64)> {
    let r = Rect::of_poly(&poly(&s.contour))?;
    let half = |along_x: bool, pos: i64, lo: i64, hi: i64| -> i64 {
        p.arch
            .walls
            .iter()
            .filter(|w| w.level == s.level)
            .filter(|w| {
                let (a, b) = (w.a, w.b);
                if along_x {
                    a.1 .0 == pos
                        && b.1 .0 == pos
                        && a.0 .0.min(b.0 .0) < hi
                        && lo < a.0 .0.max(b.0 .0)
                } else {
                    a.0 .0 == pos
                        && b.0 .0 == pos
                        && a.1 .0.min(b.1 .0) < hi
                        && lo < a.1 .0.max(b.1 .0)
                }
            })
            .map(|w| wall_thickness(p, w))
            .max()
            .unwrap_or(0)
            / 2
    };
    let w = r.width() - half(false, r.x0, r.y0, r.y1) - half(false, r.x1, r.y0, r.y1);
    let d = r.height() - half(true, r.y0, r.x0, r.x1) - half(true, r.y1, r.x0, r.x1);
    Some((w, d))
}

/// The length two orthogonal contours share along their sides.
pub fn shared_len(a: &[sikkatu_model::Xy], b: &[sikkatu_model::Xy]) -> i64 {
    let sides = |c: &[sikkatu_model::Xy]| -> Vec<(bool, i64, i64, i64)> {
        let n = c.len();
        (0..n)
            .filter_map(|i| {
                let (p, q) = (c[i], c[(i + 1) % n]);
                if p.1 == q.1 && p.0 != q.0 {
                    Some((true, p.1 .0, p.0 .0.min(q.0 .0), p.0 .0.max(q.0 .0)))
                } else if p.0 == q.0 && p.1 != q.1 {
                    Some((false, p.0 .0, p.1 .0.min(q.1 .0), p.1 .0.max(q.1 .0)))
                } else {
                    None
                }
            })
            .collect()
    };
    let (sa, sb) = (sides(a), sides(b));
    let mut total = 0;
    for &(xa, pa, la, ha) in &sa {
        for &(xb, pb, lb, hb) in &sb {
            if xa == xb && pa == pb {
                total += (ha.min(hb) - la.max(lb)).max(0);
            }
        }
    }
    total
}

/// The rooms of each storey as cells of one raster.
struct Cells {
    raster: Raster,
    /// Per storey (lowest first): its id and the cells of each orthogonal room.
    levels: Vec<(String, Vec<(String, Mask)>)>,
}

fn cells(p: &Project) -> Cells {
    let order = levels_in_order(p);
    let polys: Vec<(String, String, Poly)> = p
        .arch
        .spaces
        .iter()
        .map(|s| (s.level.to_string(), s.id.to_string(), poly(&s.contour)))
        .filter(|(_, _, q)| is_orthogonal(q))
        .collect();
    let refs: Vec<&Poly> = polys.iter().map(|(_, _, q)| q).collect();
    let raster = Raster::new(&refs, &[]);
    let levels = order
        .iter()
        .map(|l| {
            let rooms = polys
                .iter()
                .filter(|(lv, _, _)| lv == l.id.as_str())
                .map(|(_, id, q)| (id.clone(), raster.mask(q)))
                .collect();
            (l.id.to_string(), rooms)
        })
        .collect();
    Cells { raster, levels }
}

/// Overlaps, gaps and one outline.
fn layout_issues(c: &Cells, out: &mut Vec<Issue>) {
    let t = plan_texts();
    let ras = &c.raster;
    let mut outlines: Vec<(&str, Mask)> = Vec::new();
    for (level, rooms) in &c.levels {
        if rooms.is_empty() {
            continue;
        }
        let mut pairs: BTreeMap<(usize, usize), i128> = BTreeMap::new();
        for i in 0..rooms.len() {
            for j in (i + 1)..rooms.len() {
                let both: Mask = rooms[i]
                    .1
                    .iter()
                    .zip(&rooms[j].1)
                    .map(|(&a, &b)| a && b)
                    .collect();
                let a = ras.area(&both);
                if a > 0 {
                    pairs.insert((i, j), a);
                }
            }
        }
        for ((i, j), a) in pairs {
            out.push(
                Issue::new(
                    Code::PlanRoomOverlap,
                    vec![rooms[i].0.clone(), rooms[j].0.clone()],
                    &[("detail", fill(&t.overlap, &[("area", m2(a))]))],
                )
                .with_data("area_mm2", json!(a as i64)),
            );
        }
        let mut all = ras.empty();
        for (_, m) in rooms {
            all = or(&all, m);
        }
        let holes = ras.area(&ras.holes(&all));
        if holes > 0 {
            out.push(
                Issue::new(
                    Code::PlanGap,
                    vec![level.clone()],
                    &[(
                        "detail",
                        fill(
                            &t.gap_hole,
                            &[("area", m2(holes)), ("level", level.clone())],
                        ),
                    )],
                )
                .with_data("area_mm2", json!(holes as i64)),
            );
        }
        let pieces = ras.pieces(&all);
        if pieces > 1 {
            out.push(
                Issue::new(
                    Code::PlanGap,
                    vec![level.clone()],
                    &[(
                        "detail",
                        fill(
                            &t.gap_pieces,
                            &[("level", level.clone()), ("n", pieces.to_string())],
                        ),
                    )],
                )
                .with_data("pieces", json!(pieces)),
            );
        }
        outlines.push((level.as_str(), ras.filled(&all)));
    }
    if let Some((first, base)) = outlines.first() {
        for (level, m) in &outlines[1..] {
            let diff = ras.area(&or(&minus(base, m), &minus(m, base)));
            if diff > 0 {
                out.push(
                    Issue::new(
                        Code::PlanFootprintMismatch,
                        vec![first.to_string(), level.to_string()],
                        &[(
                            "detail",
                            fill(
                                &t.mismatch_levels,
                                &[
                                    ("a", first.to_string()),
                                    ("b", level.to_string()),
                                    ("area", m2(diff)),
                                ],
                            ),
                        )],
                    )
                    .with_data("area_mm2", json!(diff as i64)),
                );
            }
        }
    }
}

/// The half thickness the outside walls stick out of the rooms.
fn outer_half(p: &Project) -> i64 {
    let used = p
        .arch
        .walls
        .iter()
        .filter(|w| w.external)
        .map(|w| wall_thickness(p, w))
        .max();
    used.unwrap_or(plan_rules().wall_external_mm) / 2
}

/// Inside the setbacks, and the free share of the plot.
fn site_issues(p: &Project, out: &mut Vec<Issue>) {
    let Some(boundary) = p.site.boundary.as_ref() else {
        return;
    };
    let plot = poly(&boundary.value);
    let offs: Vec<i64> = match &p.site.setbacks {
        Some(s) => s.value.iter().map(|m| m.0).collect(),
        None => vec![0; plot.len()],
    };
    let Ok(region) = plot.buildable(&offs) else {
        return;
    };
    let t = plan_texts();
    let h = outer_half(p);
    let rects: Vec<(&Space, Rect)> = p
        .arch
        .spaces
        .iter()
        .filter_map(|s| {
            let q = poly(&s.contour);
            if !is_orthogonal(&q) {
                return None;
            }
            let xs = s.contour.iter().map(|v| v.0 .0);
            let ys = s.contour.iter().map(|v| v.1 .0);
            let r = Rect::new(xs.clone().min()?, ys.clone().min()?, xs.max()?, ys.max()?);
            Some((s, r.grow(h)))
        })
        .collect();
    let mut outside: Vec<(String, i128)> = Vec::new();
    for (s, r) in &rects {
        let rp = r.poly();
        let left = region
            .shapes
            .iter()
            .filter_map(|sh| difference(&rp, &sh.outer).ok().map(|d| d.area()))
            .min()
            .unwrap_or_else(|| r.area());
        if left > 0 {
            outside.push((s.id.to_string(), left));
        }
    }
    if !outside.is_empty() {
        let area: i128 = outside.iter().map(|o| o.1).max().unwrap_or(0);
        out.push(
            Issue::new(
                Code::PlanOutsideBuildable,
                outside.iter().map(|o| o.0.clone()).collect(),
                &[("detail", fill(&t.outside, &[("area", m2(area))]))],
            )
            .with_data("reason", json!("setback")),
        );
    }
    // The free share: the plot less what the house covers, against the largest storey.
    let grown: Vec<Poly> = rects.iter().map(|(_, r)| r.poly()).collect();
    if grown.is_empty() {
        return;
    }
    let refs: Vec<&Poly> = grown.iter().collect();
    let ras = Raster::new(&refs, &[]);
    let mut covered = ras.empty();
    let mut largest: i128 = 0;
    for l in levels_in_order(p) {
        let mut m = ras.empty();
        for ((s, _), q) in rects.iter().zip(&grown) {
            if s.level == l.id {
                m = or(&m, &ras.mask(q));
            }
        }
        largest = largest.max(ras.area(&m));
        covered = or(&covered, &m);
    }
    let free = plot.area() - ras.area(&covered);
    let share = plan_rules().open_space_share;
    let need = largest as f64 * share;
    if (free as f64) < need {
        out.push(
            Issue::new(
                Code::PlanOutsideBuildable,
                Vec::new(),
                &[(
                    "detail",
                    fill(
                        &t.open_space,
                        &[
                            ("free", m2(free)),
                            ("need", num(need / 1e6)),
                            ("share", num(share * 100.0)),
                            ("floor", m2(largest)),
                        ],
                    ),
                )],
            )
            .with_data("reason", json!("open_space")),
        );
    }
}

/// Walls on the grid.
fn grid_issues(p: &Project, out: &mut Vec<Issue>) {
    let t = plan_texts();
    for w in &p.arch.walls {
        let (a, b) = (w.a, w.b);
        let detail = if a.1 == b.1 && a.0 != b.0 {
            let (lo, hi) = (a.0 .0.min(b.0 .0), a.0 .0.max(b.0 .0));
            let ok = p.grid.iter().any(|g| {
                g.dir == GridDir::Y && g.pos_mm == a.1 && g.from_mm.0 <= lo && hi <= g.to_mm.0
            });
            (!ok).then(|| {
                fill(
                    &t.off_grid,
                    &[("axis", "y".into()), ("pos", a.1 .0.to_string())],
                )
            })
        } else if a.0 == b.0 && a.1 != b.1 {
            let (lo, hi) = (a.1 .0.min(b.1 .0), a.1 .0.max(b.1 .0));
            let ok = p.grid.iter().any(|g| {
                g.dir == GridDir::X && g.pos_mm == a.0 && g.from_mm.0 <= lo && hi <= g.to_mm.0
            });
            (!ok).then(|| {
                fill(
                    &t.off_grid,
                    &[("axis", "x".into()), ("pos", a.0 .0.to_string())],
                )
            })
        } else {
            Some(t.off_grid_slanted.clone())
        };
        if let Some(d) = detail {
            out.push(Issue::new(
                Code::WallOffGrid,
                vec![w.id.to_string()],
                &[("detail", d)],
            ));
        }
    }
}

/// Spans and the columns inside rooms.
fn frame_issues(p: &Project, out: &mut Vec<Issue>, stats: &mut BTreeMap<String, f64>) {
    let t = plan_texts();
    let r = frame_rules();
    let f = light_frame(&p.levels, &p.grid, &p.arch, &r);
    for s in f.over_hard(&r) {
        out.push(
            Issue::new(
                Code::SpanOverLimit,
                s.walls.iter().map(|w| w.to_string()).collect(),
                &[(
                    "detail",
                    fill(
                        &t.span,
                        &[
                            ("len", s.len_mm.to_string()),
                            ("max", r.span_hard_mm.to_string()),
                            ("x0", s.a.0.to_string()),
                            ("y0", s.a.1.to_string()),
                            ("x1", s.b.0.to_string()),
                            ("y1", s.b.1.to_string()),
                        ],
                    ),
                )],
            )
            .with_data("span_mm", json!(s.len_mm)),
        );
    }
    for ((x, y), spc) in &f.in_room {
        out.push(
            Issue::new(
                Code::ColumnInRoom,
                vec![spc.to_string()],
                &[(
                    "detail",
                    fill(&t.column, &[("x", x.to_string()), ("y", y.to_string())]),
                )],
            )
            .with_data("node", json!([x, y])),
        );
    }
    stats.insert("columns".into(), f.columns.len() as f64);
    stats.insert("columns_in_rooms".into(), f.in_room.len() as f64);
    stats.insert("spans_over_soft".into(), f.over_soft(&r) as f64);
}

/// Areas, widths, the program and the fair shares, for a plan made from the brief.
fn program_issues(p: &Project, out: &mut Vec<Issue>) {
    let t = plan_texts();
    let rules = plan_rules();
    let order = levels_in_order(p);
    let level_no = |id: &str| order.iter().position(|l| l.id.as_str() == id);
    let spaces: BTreeMap<&str, &Space> = p.arch.spaces.iter().map(|s| (s.id.as_str(), s)).collect();
    let program: BTreeSet<&str> = p.brief.program.iter().map(|r| r.id.as_str()).collect();
    let kind = |k| kind_data(k).name_ru.clone();
    let mismatch = |ids: Vec<String>, detail: String| {
        Issue::new(Code::ProgramMismatch, ids, &[("detail", detail)])
    };
    for r in &p.brief.program {
        let id = r.id.to_string();
        let Some(s) = spaces.get(r.id.as_str()) else {
            out.push(mismatch(
                vec![id.clone()],
                fill(&t.missing_room, &[("id", id), ("kind", kind(r.kind))]),
            ));
            continue;
        };
        if s.kind != r.kind {
            out.push(mismatch(
                vec![id.clone()],
                fill(
                    &t.wrong_kind,
                    &[
                        ("id", id.clone()),
                        ("want", kind(r.kind)),
                        ("got", kind(s.kind)),
                    ],
                ),
            ));
        }
        if let ProgramLevel::Index(want) = r.level {
            let got = level_no(s.level.as_str());
            if got != Some(usize::from(want)) {
                out.push(mismatch(
                    vec![id.clone()],
                    fill(
                        &t.wrong_level,
                        &[
                            ("id", id.clone()),
                            ("want", (usize::from(want) + 1).to_string()),
                            ("got", got.map_or("?".into(), |g| (g + 1).to_string())),
                        ],
                    ),
                ));
            }
        }
        let a = r.area_m2.value.clone();
        let area = s.net_area_m2.0;
        if area < a.min.0 - 1e-9 {
            out.push(Issue::new(
                Code::RoomAreaLow,
                vec![id.clone()],
                &[(
                    "detail",
                    fill(&t.area_low, &[("area", num(area)), ("min", num(a.min.0))]),
                )],
            ));
        }
        if area > a.max.0 + 1e-9 {
            out.push(Issue::new(
                Code::RoomAreaHigh,
                vec![id.clone()],
                &[(
                    "detail",
                    fill(&t.area_high, &[("area", num(area)), ("max", num(a.max.0))]),
                )],
            ));
        }
        if let Some((w, d)) = net_dims(p, s) {
            let need = room_min_width_mm(r);
            let got = w.min(d);
            if got < need {
                out.push(Issue::new(
                    Code::RoomWidthLow,
                    vec![id.clone()],
                    &[(
                        "detail",
                        fill(
                            &t.width_low,
                            &[("width", got.to_string()), ("min", need.to_string())],
                        ),
                    )],
                ));
            }
        }
        // Neighbours the brief requires: `must` links and an ensuite with its bedroom.
        let mut musts: Vec<&sikkatu_model::SpcId> = r
            .adjacent
            .iter()
            .filter(|l| l.rel == AdjacencyRule::Must)
            .map(|l| &l.to)
            .collect();
        if let Some(e) = &r.ensuite_of {
            musts.push(e);
        }
        for other in musts {
            let Some(o) = spaces.get(other.as_str()) else {
                continue;
            };
            let len = if o.level == s.level {
                shared_len(&s.contour, &o.contour)
            } else {
                0
            };
            if len < rules.door_mm {
                let (x, y) = if id.as_str() < other.as_str() {
                    (id.clone(), other.to_string())
                } else {
                    (other.to_string(), id.clone())
                };
                let issue = mismatch(
                    vec![x.clone(), y.clone()],
                    fill(
                        &t.not_neighbours,
                        &[
                            ("a", x),
                            ("b", y),
                            ("len", len.to_string()),
                            ("need", rules.door_mm.to_string()),
                        ],
                    ),
                );
                if !out.contains(&issue) {
                    out.push(issue);
                }
            }
        }
    }
    for s in &p.arch.spaces {
        if !program.contains(s.id.as_str()) && !rules.is_circulation(s.kind) {
            out.push(mismatch(
                vec![s.id.to_string()],
                fill(
                    &t.extra_room,
                    &[("id", s.id.to_string()), ("kind", kind(s.kind))],
                ),
            ));
        }
    }
    // Fair shares, storey by storey, among the rooms of the program.
    for l in &order {
        let rooms: Vec<(&sikkatu_model::ProgramRoom, &Space)> = p
            .brief
            .program
            .iter()
            .filter_map(|r| spaces.get(r.id.as_str()).map(|s| (r, *s)))
            .filter(|(_, s)| s.level == l.id)
            .collect();
        if rooms.is_empty() {
            continue;
        }
        let bands: Vec<(f64, f64, f64)> = rooms
            .iter()
            .map(|(r, _)| {
                let a = &r.area_m2.value;
                (a.target.0, a.min.0, a.max.0)
            })
            .collect();
        let actual: f64 = rooms.iter().map(|(_, s)| s.net_area_m2.0).sum();
        let fair = fair_targets(&bands, actual);
        for ((r, s), f) in rooms.iter().zip(fair) {
            let dev = (s.net_area_m2.0 - f).abs() / f;
            if dev > rules.off_target_share {
                out.push(Issue::new(
                    Code::RoomAreaOffTarget,
                    vec![r.id.to_string()],
                    &[(
                        "detail",
                        fill(
                            &t.off_target,
                            &[
                                ("area", num(s.net_area_m2.0)),
                                ("fair", num(f)),
                                ("pct", num(dev * 100.0)),
                            ],
                        ),
                    )],
                ));
            }
        }
    }
}

/// Whether the plan was made from the brief, so the program applies.
pub fn program_applies(p: &Project) -> bool {
    p.arch.derived_from.is_some() && !p.brief.program.is_empty()
}

/// Every finding of the check and its counts.
pub fn plan_issues(p: &Project) -> (Vec<Issue>, BTreeMap<String, f64>) {
    let mut out = Vec::new();
    let mut stats = BTreeMap::new();
    stats.insert("rooms".to_string(), p.arch.spaces.len() as f64);
    if p.arch.spaces.is_empty() && p.arch.walls.is_empty() {
        return (out, stats);
    }
    let c = cells(p);
    layout_issues(&c, &mut out);
    site_issues(p, &mut out);
    grid_issues(p, &mut out);
    frame_issues(p, &mut out, &mut stats);
    if program_applies(p) {
        program_issues(p, &mut out);
    }
    stats.insert(
        "program_checked".to_string(),
        if program_applies(p) { 1.0 } else { 0.0 },
    );
    sikkatu_model::sort_issues(&mut out);
    (out, stats)
}

/// The hard requirements of phase 3 and the warnings of a plan.
pub struct PlanCheck;

impl Check for PlanCheck {
    fn id(&self) -> &'static str {
        PLAN
    }

    fn scope(&self) -> Scope {
        Scope::Plan
    }

    fn codes(&self) -> Vec<Code> {
        vec![
            Code::PlanRoomOverlap,
            Code::PlanGap,
            Code::PlanOutsideBuildable,
            Code::RoomAreaLow,
            Code::RoomAreaHigh,
            Code::RoomWidthLow,
            Code::WallOffGrid,
            Code::PlanFootprintMismatch,
            Code::ProgramMismatch,
            Code::SpanOverLimit,
            Code::RoomAreaOffTarget,
            Code::ColumnInRoom,
        ]
    }

    fn run(&self, ctx: &CheckCtx) -> CheckReport {
        let p = ctx.model;
        let (issues, stats) = plan_issues(p);
        CheckReport {
            check: PLAN,
            scope: Scope::Plan,
            model_hash: p.model_hash().ok(),
            issues,
            stats,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sikkatu_model::from_json_str;

    fn house(name: &str) -> Project {
        let text = std::fs::read_to_string(format!(
            "{}/../tests/fixtures/{name}/project.json",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap();
        from_json_str(&text).unwrap()
    }

    #[test]
    fn the_houses_drawn_by_hand_pass() {
        for name in ["house-a", "house-b"] {
            let p = house(name);
            let (issues, stats) = plan_issues(&p);
            assert!(issues.is_empty(), "{name}: {issues:?}");
            assert_eq!(stats["program_checked"], 0.0);
            assert!(stats["columns"] >= 12.0, "{name}");
        }
    }

    #[test]
    fn net_sizes_and_shared_sides() {
        let p = house("house-a");
        let kitchen = p
            .arch
            .spaces
            .iter()
            .find(|s| s.id.as_str() == "spc-3")
            .unwrap();
        // 3000 x 3600 by axes; an internal wall of 100 on the west and the north, outside
        // walls of 200 on the east and the south.
        assert_eq!(net_dims(&p, kitchen), Some((2850, 3450)));
        let bath = p
            .arch
            .spaces
            .iter()
            .find(|s| s.id.as_str() == "spc-4")
            .unwrap();
        assert_eq!(shared_len(&kitchen.contour, &bath.contour), 3000);
    }
}
