// SPDX-License-Identifier: AGPL-3.0-or-later
//! The terraces on the roof of the lower storey (PR 5.7), beside what every room is checked for: a
//! door from the house (`room-unreachable`), a parapet on each open side (`wall-missing`,
//! `wall-height-mismatch`). `terrace-unsound` says where
//!
//! - water has too few ways down: where there is insulation, a winter, that is gullies, two at the
//!   least; and none of them ends beside the terrace, in the middle of a parapet or so near to a
//!   wall that the waterproofing cannot be laid round it;
//! - no overflow goes through the parapet, or one or a spout does over a door or a window of the
//!   storey below;
//! - the room under the lower slab is lower than a room may be;
//! - the roof of the storey beside it hangs over the middle of it.
//!
//! The numbers are in `data/terrace.json`.

use serde_json::json;
use sikkatu_geom::{difference, Location, Poly, Pt};
use sikkatu_model::terrace::{self, terrace_rules};
use sikkatu_model::units::poly;
use sikkatu_model::{Code, DrainKind, Issue, Level, OpenSky, Project, Space, Wall};

use crate::layout::wall_line;
use crate::plan::{fill, levels_in_order, plan_texts};

/// Of a terrace under no roof the eaves may cover so much.
const COVERED: f64 = 1.0 / 3.0;
/// The slab of a terrace whose frame is not there yet, mm.
const SLAB_MM: i64 = 200;

pub(crate) fn terrace_issues(p: &Project, out: &mut Vec<Issue>) {
    let t = &plan_texts().wings.unsound;
    for (s, sky) in terrace::terraces(p) {
        let mut faults: Vec<(&str, String)> = Vec::new();
        faults.extend(water(p, s, sky));
        if let Some((have, least)) = low_room(p, s, sky) {
            let vars = [("have", have.to_string()), ("least", least.to_string())];
            faults.push(("low", fill(&t.low, &vars)));
        }
        if eaves_over(p, s) {
            faults.push(("eaves", t.eaves.clone()));
        }
        for (what, detail) in faults {
            let vars = [("id", s.id.to_string()), ("detail", detail)];
            let issue = Issue::new(Code::TerraceUnsound, vec![s.id.to_string()], &vars);
            out.push(issue.with_data("what", json!(what)));
        }
    }
}

/// The walls of the storey under that of `s`, with it.
fn below<'a>(p: &'a Project, s: &Space) -> Option<(&'a Level, Vec<&'a Wall>)> {
    let order = levels_in_order(p);
    let at = order.iter().position(|l| l.id == s.level)?;
    let l = *order.get(at.checked_sub(1)?)?;
    Some((l, p.arch.walls.iter().filter(|w| w.level == l.id).collect()))
}

/// What is wrong with the ways of the water.
fn water(p: &Project, s: &Space, sky: &OpenSky) -> Vec<(&'static str, String)> {
    let t = &plan_texts().wings.unsound;
    let r = terrace_rules();
    let contour = poly(&s.contour).to_ccw();
    let mut out = Vec::new();
    let of = |k: DrainKind| sky.drains.iter().filter(move |d| d.kind == k);
    let cold = sky.insulation_mm.0 > 0;
    let ways = match cold {
        true => of(DrainKind::Gully).count(),
        false => sky.drains.len() - of(DrainKind::Overflow).count(),
    };
    let area = contour.area() as f64 / 1e6;
    let least = if cold { r.drains.least } else { 1 };
    let least = ((area / r.drains.each_m2).ceil() as usize).max(least);
    if ways < least {
        let vars = [("have", ways.to_string()), ("least", least.to_string())];
        out.push(("drains", fill(&t.drains, &vars)));
    }
    if of(DrainKind::Overflow).next().is_none() {
        out.push(("overflow", t.overflow.clone()));
    }
    // Its parapets, each with its line.
    let own: Vec<_> = p
        .arch
        .walls
        .iter()
        .filter(|w| terrace::parapet_of(p, w).is_some_and(|o| o.id == s.id))
        .filter_map(wall_line)
        .collect();
    let under = below(p, s).map_or(Vec::new(), |b| b.1);
    let astray = sky.drains.iter().filter(|d| {
        let q = (d.at.0 .0, d.at.1 .0);
        let on = |l: &crate::layout::WallLine| {
            let (t, across) = if l.along_x { q } else { (q.1, q.0) };
            across == l.pos && l.lo <= t && t <= l.hi
        };
        match d.kind {
            DrainKind::Gully => {
                contour.locate(Pt::new(q.0, q.1)) != Location::Inside || at_a_wall(p, s, q)
            }
            DrainKind::Spout | DrainKind::Overflow => !own.iter().any(on),
        }
    });
    let n = astray.count();
    if n > 0 {
        let mm = r.drains.from_parapet_mm.to_string();
        out.push((
            "astray",
            fill(&t.astray, &[("n", n.to_string()), ("mm", mm)]),
        ));
    }
    // No water falls before a door or a window.
    let before = sky.drains.iter().filter(|d| d.kind != DrainKind::Gully);
    let before = before.filter(|d| {
        let q = (d.at.0 .0, d.at.1 .0);
        under.iter().any(|w| {
            let Some(l) = wall_line(w) else { return false };
            let (t, across) = if l.along_x { q } else { (q.1, q.0) };
            let holes = p.arch.openings.iter().filter(|o| o.host == w.id);
            let mut spans = holes.map(|o| l.span_of(o));
            across == l.pos && spans.any(|(a, b)| a < t && t < b)
        })
    });
    let n = before.count();
    if n > 0 {
        out.push(("before", fill(&t.before, &[("n", n.to_string())])));
    }
    out
}

/// The point `q` of the terrace `s` is nearer to the face of its parapet, or of a wall of the house
/// beside it, than a gully may be.
fn at_a_wall(p: &Project, s: &Space, q: (i64, i64)) -> bool {
    let near = |w: &Wall| {
        let (l, t) = wall_line(w).zip(sikkatu_model::facade::type_of(p, w))?;
        let (u, across) = if l.along_x { q } else { (q.1, q.0) };
        let face = match terrace::parapet_of(p, w) {
            Some(_) => {
                let wool = s.open_sky.as_ref().map_or(0, terrace::on_parapet_mm);
                (t.thickness_mm.0 + wool) as f64 - t.faces()[1]
            }
            None => t.out_mm() as f64,
        };
        let far = (across - l.pos).abs() as f64 - face;
        Some(l.lo <= u && u <= l.hi && far < terrace_rules().drains.from_parapet_mm as f64)
    };
    let own = p.arch.walls.iter().filter(|w| w.level == s.level);
    own.filter_map(near).any(|near| near)
}

/// How high the rooms under the terrace are, mm, and how high they must be, where they are lower.
fn low_room(p: &Project, s: &Space, sky: &OpenSky) -> Option<(i64, i64)> {
    let (l, _) = below(p, s)?;
    let own = |x: &&sikkatu_model::Slab| {
        x.level == s.level && x.drop_mm.0 > 0 && over(&poly(&x.contour), &poly(&s.contour))
    };
    let slabs = p.structure.slabs.iter().filter(own);
    let thick = slabs.map(|x| x.thickness_mm.0).max().unwrap_or(SLAB_MM);
    let have = terrace::room_under(l, terrace::drop_mm(s, sky), thick, 0);
    let least = terrace_rules().room_mm.least;
    (have < least).then_some((have, least))
}

/// Two contours have floor in common.
fn over(a: &Poly, b: &Poly) -> bool {
    difference(a, b).is_ok_and(|r| r.area() < a.area())
}

/// Whether the eaves of a roof cover the middle of the terrace or too much of it.
fn eaves_over(p: &Project, s: &Space) -> bool {
    let contour = poly(&s.contour).to_ccw();
    let of = |r: &sikkatu_model::RoofPlane| {
        let q = r.points.iter().map(|q| sikkatu_model::Xy(q.0, q.1));
        poly(&q.collect::<Vec<_>>()).to_ccw()
    };
    let planes: Vec<Poly> = (p.arch.roofs.iter())
        .flat_map(|r| r.planes.iter().map(of))
        .collect();
    let free = sikkatu_geom::without(&contour, &planes);
    let free = free.map_or(contour.area(), |r| r.area());
    let v = contour.points();
    let mid = |f: fn(&Pt) -> i64| {
        let all = || v.iter().map(f);
        (all().min().unwrap_or(0) + all().max().unwrap_or(0)) / 2
    };
    let middle = Pt::new(mid(|q| q.x), mid(|q| q.y));
    let covered = 1.0 - free as f64 / contour.area().max(1) as f64;
    let over_middle = |q: &Poly| q.locate(middle) != Location::Outside;
    covered > COVERED || planes.iter().any(over_middle)
}
