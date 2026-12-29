// SPDX-License-Identifier: AGPL-3.0-or-later
//! The checks of the model group: is the file correct data. Schema and ranges, ids and
//! origins, references, finite numbers, positive sizes, storey bands, closed contours
//! without self-intersections, openings inside their walls, a closed ring of external
//! walls on every level. Whether architecture and frame agree (a wall on a support, a
//! column down to the foundation) is for the checks of `sikkatu-verify`.
//!
//! Ported from HarnessBIM `verify/proofs.py` 28-131: finite coordinates, positive
//! extents, storey bands, envelope closure (`_envelope_closure`) and space area.
//! Messages name places as `<id>.<field>` or as a JSON Pointer and state numbers in
//! millimetres with field names, so the Russian templates read the same everywhere.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use serde::Serialize;
use serde_json::Value;

use crate::canonical::from_json_str;
use crate::ids::split_id;
use crate::issue::{sort_issues, Code, Issue};
use crate::mep::{EquipmentKind, Hole, HostId, NetKind, Size};
use crate::model::*;
use crate::units::{poly, Deg, Mm, Xy, NOT_FINITE};
use crate::Fact;

/// The slab of a terrace on a roof lies less than so much lower than its floor (PR 5.7).
const LOWER_MM: i64 = 1000;

/// Tolerances of the checks themselves (`data/tolerances.json`): practice, not a norm.
#[derive(Clone, Copy, Debug, serde::Deserialize)]
pub struct Tolerances {
    pub overlap_mm: i64,
    pub closure_mm: i64,
}

/// The tolerances, read once.
pub fn tolerances() -> Tolerances {
    #[derive(serde::Deserialize)]
    struct File {
        #[allow(dead_code)]
        note: String,
        overlap_mm: i64,
        closure_mm: i64,
    }
    static T: OnceLock<Tolerances> = OnceLock::new();
    *T.get_or_init(|| {
        let f: File = serde_json::from_str(include_str!("../../data/tolerances.json"))
            .expect("data/tolerances.json has note, overlap_mm, closure_mm");
        Tolerances {
            overlap_mm: f.overlap_mm,
            closure_mm: f.closure_mm,
        }
    })
}

/// Reads and checks a `project.json` text.
pub fn validate_text(text: &str) -> Vec<Issue> {
    match from_json_str(text) {
        Ok(p) => validate(&p),
        Err(i) => vec![i],
    }
}

/// The findings of the model group, in report order.
pub fn validate(p: &Project) -> Vec<Issue> {
    let elems = elements(p);
    let mut out = Vec::new();
    check_finite(p, &elems, &mut out);
    check_ids(p, &elems, &mut out);
    check_refs(p, &elems, &mut out);
    check_ranges(p, &mut out);
    check_sizes(p, &mut out);
    check_levels(p, &mut out);
    check_contours(p, &mut out);
    check_openings(p, &mut out);
    check_envelope(p, &mut out);
    sort_issues(&mut out);
    out
}

// ------------------------------------------------------------------ elements

/// One element of the model as the checks see it.
struct Elem {
    id: String,
    pointer: String,
    has_origin: bool,
    not_finite: bool,
}

fn not_finite<T: Serialize>(v: &T) -> bool {
    matches!(serde_json::to_value(v), Err(e) if e.to_string().contains(NOT_FINITE))
}

fn push_all<T: Serialize>(
    out: &mut Vec<Elem>,
    coll: &str,
    items: &[T],
    id: impl Fn(&T) -> &str,
    origin: impl Fn(&T) -> bool,
) {
    for (i, it) in items.iter().enumerate() {
        out.push(Elem {
            id: id(it).to_string(),
            pointer: format!("{coll}/{i}"),
            has_origin: origin(it),
            not_finite: not_finite(it),
        });
    }
}

/// Every element in the order of the file.
fn elements(p: &Project) -> Vec<Elem> {
    let mut v = Vec::new();
    push_all(
        &mut v,
        "/geology/boreholes",
        &p.geology.boreholes,
        |e| e.id.as_str(),
        |e| e.origin.is_some(),
    );
    push_all(
        &mut v,
        "/levels",
        &p.levels,
        |e| e.id.as_str(),
        |e| e.origin.is_some(),
    );
    push_all(
        &mut v,
        "/grid",
        &p.grid,
        |e| e.id.as_str(),
        |e| e.origin.is_some(),
    );
    push_all(
        &mut v,
        "/lib/materials",
        &p.lib.materials,
        |e| e.id.as_str(),
        |e| e.origin.is_some(),
    );
    push_all(
        &mut v,
        "/lib/sections",
        &p.lib.sections,
        |e| e.id.as_str(),
        |e| e.origin.is_some(),
    );
    push_all(
        &mut v,
        "/lib/wall_types",
        &p.lib.wall_types,
        |e| e.id.as_str(),
        |e| e.origin.is_some(),
    );
    push_all(
        &mut v,
        "/lib/opening_types",
        &p.lib.opening_types,
        |e| e.id.as_str(),
        |e| e.origin.is_some(),
    );
    push_all(
        &mut v,
        "/arch/spaces",
        &p.arch.spaces,
        |e| e.id.as_str(),
        |e| e.origin.is_some(),
    );
    push_all(
        &mut v,
        "/arch/walls",
        &p.arch.walls,
        |e| e.id.as_str(),
        |e| e.origin.is_some(),
    );
    push_all(
        &mut v,
        "/arch/openings",
        &p.arch.openings,
        |e| e.id.as_str(),
        |e| e.origin.is_some(),
    );
    push_all(
        &mut v,
        "/arch/stairs",
        &p.arch.stairs,
        |e| e.id.as_str(),
        |e| e.origin.is_some(),
    );
    push_all(
        &mut v,
        "/arch/roofs",
        &p.arch.roofs,
        |e| e.id.as_str(),
        |e| e.origin.is_some(),
    );
    let s = &p.structure;
    push_all(
        &mut v,
        "/struct/columns",
        &s.columns,
        |e| e.id.as_str(),
        |e| e.origin.is_some(),
    );
    push_all(
        &mut v,
        "/struct/beams",
        &s.beams,
        |e| e.id.as_str(),
        |e| e.origin.is_some(),
    );
    push_all(
        &mut v,
        "/struct/slabs",
        &s.slabs,
        |e| e.id.as_str(),
        |e| e.origin.is_some(),
    );
    push_all(
        &mut v,
        "/struct/footings",
        &s.footings,
        |e| e.id.as_str(),
        |e| e.origin.is_some(),
    );
    push_all(
        &mut v,
        "/struct/piles",
        &s.piles,
        |e| e.id.as_str(),
        |e| e.origin.is_some(),
    );
    push_all(
        &mut v,
        "/loads/cases",
        &p.loads.cases,
        |e| e.id.as_str(),
        |e| e.origin.is_some(),
    );
    macro_rules! services {
        ($($field:ident),*) => {$(
            push_all(
                &mut v,
                concat!("/mep/", stringify!($field)),
                &p.mep.$field,
                |e| e.id.as_str(),
                |e| e.origin.is_some(),
            );
        )*};
    }
    services!(equipment, nets, segments, fittings, fixtures, openings);
    v
}

fn issue(code: Code, ids: &[&str], params: &[(&str, String)]) -> Issue {
    Issue::new(code, ids.iter().map(|s| s.to_string()).collect(), params)
}

// ------------------------------------------------------------------ finite numbers

fn check_finite(p: &Project, elems: &[Elem], out: &mut Vec<Issue>) {
    for e in elems.iter().filter(|e| e.not_finite) {
        out.push(
            issue(Code::CoordNotFinite, &[&e.id], &[("where", e.id.clone())])
                .with_data("path", Value::String(e.pointer.clone())),
        );
    }
    let blocks: [(&str, bool); 10] = [
        ("/site", not_finite(&p.site)),
        ("/brief", not_finite(&p.brief)),
        ("/geology/piles", not_finite(&p.geology.piles)),
        ("/geology/shallow", not_finite(&p.geology.shallow)),
        ("/geology/layers", not_finite(&p.geology.layers)),
        ("/geology/cpt", not_finite(&p.geology.cpt)),
        ("/geology/pile_params", not_finite(&p.geology.pile_params)),
        ("/hazards", not_finite(&p.hazards)),
        ("/design_settings", not_finite(&p.design_settings)),
        ("/mep/inputs", not_finite(&p.mep.inputs)),
    ];
    for (pointer, bad) in blocks {
        if bad {
            out.push(
                issue(Code::CoordNotFinite, &[], &[("where", pointer.to_string())])
                    .with_data("path", Value::String(pointer.to_string())),
            );
        }
    }
}

// ------------------------------------------------------------------ ids and origins

fn check_ids(p: &Project, elems: &[Elem], out: &mut Vec<Issue>) {
    let mut count: BTreeMap<&str, usize> = BTreeMap::new();
    for e in elems {
        *count.entry(e.id.as_str()).or_default() += 1;
    }
    for (id, n) in &count {
        if *n > 1 {
            out.push(issue(Code::IdDuplicate, &[id], &[("count", n.to_string())]));
        }
    }
    for e in elems.iter().filter(|e| !e.has_origin) {
        out.push(
            issue(Code::OriginMissing, &[&e.id], &[])
                .with_data("path", Value::String(format!("{}/origin", e.pointer))),
        );
    }
    // Counters: a known prefix (of an element, or of an assumption or open question of
    // the brief), above every number in use.
    for prefix in p.meta.next_id.keys() {
        let known = crate::ids::PREFIXES.contains(&prefix.as_str())
            || crate::ids::BRIEF_PREFIXES.contains(&prefix.as_str())
            || crate::ids::MARK_COUNTERS.contains(&prefix.as_str());
        if !known {
            let at = format!("/meta/next_id/{prefix}");
            out.push(schema(&[], &at, "unknown id prefix"));
        }
    }
    let mut reported = BTreeSet::new();
    for e in elems {
        if let Some((prefix, n)) = split_id(&e.id) {
            let next = p.meta.next_id.get(prefix).copied().unwrap_or(0);
            if next <= n && reported.insert(prefix.to_string()) {
                let at = format!("/meta/next_id/{prefix}");
                let why = format!("next_id {next} is not above {} in use", e.id);
                out.push(schema(&[&e.id], &at, &why));
            }
        }
    }
}

/// The numbers of the brief: one to three storeys, positive areas in order, a glazed
/// share between 0 and 1.
fn check_brief_ranges(b: &Brief, out: &mut Vec<Issue>) {
    if let Some(n) = &b.levels_count {
        if !(1..=3).contains(&n.value) {
            out.push(schema(
                &[],
                "/brief/levels_count/value",
                "one to three storeys",
            ));
        }
    }
    if let Some(a) = &b.total_area_m2 {
        if a.value.0 <= 0.0 {
            out.push(schema(
                &[],
                "/brief/total_area_m2/value",
                "the area is above zero",
            ));
        }
    }
    if b.occupants
        .as_ref()
        .is_some_and(|n| !(1..=20).contains(&n.value))
    {
        out.push(schema(
            &[],
            "/brief/occupants/value",
            "one to twenty people live in a house",
        ));
    }
    for (i, room) in b.program.iter().enumerate() {
        let r = &room.area_m2.value;
        if !(r.min.0 > 0.0 && r.min.0 <= r.target.0 && r.target.0 <= r.max.0) {
            let at = format!("/brief/program/{i}/area_m2/value");
            out.push(schema(&[room.id.as_str()], &at, "0 < min <= target <= max"));
        }
        let share = room.glazing.as_ref().and_then(|g| g.value.share);
        if share.is_some_and(|s| !(0.0..=1.0).contains(&s.0)) {
            let at = format!("/brief/program/{i}/glazing/value/share");
            out.push(schema(&[room.id.as_str()], &at, "a share is 0 to 1"));
        }
        let sides = room.glazing.as_ref().and_then(|g| g.value.sides);
        if sides.is_some_and(|n| !(1..=4).contains(&n)) {
            let at = format!("/brief/program/{i}/glazing/value/sides");
            out.push(schema(&[room.id.as_str()], &at, "a room has 1 to 4 sides"));
        }
    }
}

fn schema(ids: &[&str], pointer: &str, reason: &str) -> Issue {
    issue(
        Code::SchemaInvalid,
        ids,
        &[
            ("where", pointer.to_string()),
            ("reason", reason.to_string()),
        ],
    )
    .with_data("path", Value::String(pointer.to_string()))
}

// ------------------------------------------------------------------ references

struct Refs<'a> {
    ids: BTreeSet<&'a str>,
    out: &'a mut Vec<Issue>,
}

impl Refs<'_> {
    fn need(&mut self, owner: &str, field: &str, target: &str) {
        if !self.ids.contains(target) {
            self.out.push(issue(
                Code::RefMissing,
                &[owner],
                &[
                    ("where", format!("{owner}.{field}")),
                    ("ref", target.to_string()),
                ],
            ));
        }
    }

    fn node(&mut self, owner: &str, field: &str, n: &Node) {
        self.need(owner, &format!("{field}.x"), n.x.as_str());
        self.need(owner, &format!("{field}.y"), n.y.as_str());
    }
}

fn check_refs(p: &Project, elems: &[Elem], out: &mut Vec<Issue>) {
    let ids: BTreeSet<&str> = elems.iter().map(|e| e.id.as_str()).collect();
    let mut r = Refs { ids, out };
    for w in &p.lib.wall_types {
        r.need(w.id.as_str(), "material", w.material.as_str());
    }
    for s in &p.arch.spaces {
        r.need(s.id.as_str(), "level", s.level.as_str());
    }
    for w in &p.arch.walls {
        r.need(w.id.as_str(), "level", w.level.as_str());
        r.need(w.id.as_str(), "type", w.wall_type.as_str());
    }
    for o in &p.arch.openings {
        r.need(o.id.as_str(), "host", o.host.as_str());
        r.need(o.id.as_str(), "type", o.opening_type.as_str());
    }
    for s in &p.arch.stairs {
        r.need(s.id.as_str(), "from", s.from.as_str());
        r.need(s.id.as_str(), "to", s.to.as_str());
    }
    let st = &p.structure;
    for c in &st.columns {
        let id = c.id.as_str();
        r.node(id, "node", &c.node);
        r.need(id, "section", c.section.as_str());
        r.need(id, "material", c.material.as_str());
    }
    for b in &st.beams {
        let id = b.id.as_str();
        r.node(id, "a", &b.a);
        r.node(id, "b", &b.b);
        r.need(id, "level", b.level.as_str());
        r.need(id, "section", b.section.as_str());
        r.need(id, "material", b.material.as_str());
    }
    for s in &st.slabs {
        let id = s.id.as_str();
        r.need(id, "level", s.level.as_str());
        for h in &s.holes {
            r.need(id, "holes", h.as_str());
        }
        r.need(id, "material", s.material.as_str());
    }
    for f in &st.footings {
        let id = f.id.as_str();
        if let Some(a) = &f.a {
            r.node(id, "a", a);
        }
        if let Some(b) = &f.b {
            r.node(id, "b", b);
        }
        if let Some(s) = &f.section {
            r.need(id, "section", s.as_str());
        }
        for pl in &f.piles {
            r.need(id, "piles", pl.as_str());
        }
        r.need(id, "material", f.material.as_str());
    }
    for pl in &st.piles {
        let id = pl.id.as_str();
        r.need(id, "section", pl.section.as_str());
        r.need(id, "material", pl.material.as_str());
        r.need(id, "cap", pl.cap.as_str());
        if let Some(c) = &pl.column {
            r.need(id, "column", c.as_str());
        }
        r.need(id, "borehole", pl.borehole.as_str());
    }
    // The rooms of `mep.inputs` are not here: a room may leave the program after the user has
    // spoken of it, as with the room of a heavy thing.
    for e in &p.mep.equipment {
        let id = e.id.as_str();
        if let Some(room) = &e.room {
            r.need(id, "room", room.as_str());
        }
        if let Some(net) = &e.net {
            r.need(id, "net", net.as_str());
        }
        if let Some(port) = &e.port {
            r.need(id, "port", port.of.as_str());
        }
    }
    for s in &p.mep.segments {
        r.need(s.id.as_str(), "net", s.net.as_str());
    }
    for f in &p.mep.fittings {
        r.need(f.id.as_str(), "net", f.net.as_str());
    }
    for x in &p.mep.fixtures {
        if let Some(room) = &x.room {
            r.need(x.id.as_str(), "room", room.as_str());
        }
    }
    for o in &p.mep.openings {
        r.need(o.id.as_str(), "host", o.host.as_str());
        for x in &o.serves {
            r.need(o.id.as_str(), "for", x.as_str());
        }
    }
    // A load lies on an element of the frame. What it comes from may have gone since: the
    // loads are stale then, not broken.
    for c in &p.loads.cases {
        for (i, l) in c.loads.iter().enumerate() {
            r.need(c.id.as_str(), &format!("loads/{i}/on"), l.on());
        }
    }
    let mut named: Vec<(String, &str)> = Vec::new();
    if let Some(h) = &p.loads.heaviest {
        named.push(("heaviest/column".into(), h.column.as_str()));
        let pile = h.pile.as_ref();
        named.extend(pile.map(|q| ("heaviest/pile".into(), q.as_str())));
    }
    let feet = p.loads.at_foot.keys();
    named.extend(feet.map(|c| (format!("at_foot/{c}"), c.as_str())));
    for (field, id) in named {
        if !r.ids.contains(id) {
            let to = [
                ("where", format!("/loads/{field}")),
                ("ref", id.to_string()),
            ];
            r.out.push(issue(Code::RefMissing, &[], &to));
        }
    }
    for (i, t) in p.geology.piles.iter().enumerate() {
        if !r.ids.contains(t.borehole.as_str()) {
            let at = format!("/geology/piles/{i}/borehole");
            r.out.push(issue(
                Code::RefMissing,
                &[],
                &[("where", at), ("ref", t.borehole.to_string())],
            ));
        }
    }
    for (i, t) in p.geology.shallow.iter().enumerate() {
        if !r.ids.contains(t.borehole.as_str()) {
            let at = format!("/geology/shallow/{i}/borehole");
            r.out.push(issue(
                Code::RefMissing,
                &[],
                &[("where", at), ("ref", t.borehole.to_string())],
            ));
        }
    }
    // The layers of a borehole and the parameters of piles name layers of the report.
    let layers: BTreeSet<&str> = p.geology.layers.iter().map(|l| l.id.as_str()).collect();
    let mut layer_ref = |at: String, id: &str| {
        if !layers.contains(id) {
            r.out.push(issue(
                Code::RefMissing,
                &[],
                &[("where", at), ("ref", id.to_string())],
            ));
        }
    };
    for (i, b) in p.geology.boreholes.iter().enumerate() {
        for (j, l) in b.layers.iter().enumerate() {
            layer_ref(format!("/geology/boreholes/{i}/layers/{j}/layer"), &l.layer);
        }
    }
    for (i, x) in p.geology.pile_params.iter().enumerate() {
        layer_ref(format!("/geology/pile_params/{i}/layer"), &x.layer);
    }
    // Inside the brief: adjacency and ensuite point at rooms of the program.
    let program: BTreeSet<&str> = p.brief.program.iter().map(|x| x.id.as_str()).collect();
    for (i, room) in p.brief.program.iter().enumerate() {
        for (j, a) in room.adjacent.iter().enumerate() {
            if !program.contains(a.to.as_str()) {
                let at = format!("/brief/program/{i}/adjacent/{j}/to");
                r.out.push(issue(
                    Code::RefMissing,
                    &[],
                    &[("where", at), ("ref", a.to.to_string())],
                ));
            }
        }
        if let Some(e) = &room.ensuite_of {
            if !program.contains(e.as_str()) {
                let at = format!("/brief/program/{i}/ensuite_of");
                r.out.push(issue(
                    Code::RefMissing,
                    &[],
                    &[("where", at), ("ref", e.to_string())],
                ));
            }
        }
    }
    // A node pairs an x axis with a y axis.
    let dir: BTreeMap<&str, GridDir> = p.grid.iter().map(|g| (g.id.as_str(), g.dir)).collect();
    let mut nodes: Vec<(&str, &str, &Node)> = Vec::new();
    for c in &st.columns {
        nodes.push((c.id.as_str(), "node", &c.node));
    }
    for b in &st.beams {
        nodes.push((b.id.as_str(), "a", &b.a));
        nodes.push((b.id.as_str(), "b", &b.b));
    }
    for f in &st.footings {
        for (field, n) in [("a", &f.a), ("b", &f.b)] {
            if let Some(n) = n {
                nodes.push((f.id.as_str(), field, n));
            }
        }
    }
    for (owner, field, n) in nodes {
        let bad_x = dir.get(n.x.as_str()).is_some_and(|d| *d != GridDir::X);
        let bad_y = dir.get(n.y.as_str()).is_some_and(|d| *d != GridDir::Y);
        if bad_x || bad_y {
            let reason =
                format!("{owner}.{field}: x must be an axis with dir x, y an axis with dir y");
            r.out
                .push(schema(&[owner], &format!("{owner}.{field}"), &reason));
        }
    }
}

// ------------------------------------------------------------------ ranges

/// The loads: on parts of the frame alone, contours with an area, factors above zero.
fn check_loads(p: &Project, out: &mut Vec<Issue>) {
    if let Some(s) = &p.site.snow {
        if s.value.ground_kpa.0 < 0.0 {
            let at = "/site/snow/value/ground_kpa";
            out.push(schema(&[], at, "snow weighs nothing or more"));
        }
    }
    for (i, c) in p.loads.cases.iter().enumerate() {
        let id = [c.id.as_str()];
        if c.gamma_f.0 <= 0.0 || !(0.0..=1.0).contains(&c.long_share.0) {
            let at = format!("/loads/cases/{i}");
            out.push(schema(&id, &at, "gamma_f is above 0, long_share 0 to 1"));
        }
        // In place of a case that is there by itself, and of one that may be absent.
        let stands = |id: &crate::LcId| {
            let mut all = p.loads.cases.iter();
            let of = all.find(|o| &o.id == id);
            let short = |o: &crate::LoadCase| o.nature == crate::LoadNature::Short;
            of.is_some_and(|o| o.id != c.id && o.instead_of.is_none() && short(o) && short(c))
        };
        if c.instead_of.as_ref().is_some_and(|id| !stands(id)) {
            let at = format!("/loads/cases/{i}/instead_of");
            out.push(schema(
                &id,
                &at,
                "a case that stands by itself for a short time",
            ));
        }
        for (j, l) in c.loads.iter().enumerate() {
            let at = format!("/loads/cases/{i}/loads/{j}");
            let frame = ["slb", "bem", "col", "ftg"];
            if split_id(l.on()).is_some_and(|(prefix, _)| !frame.contains(&prefix)) {
                out.push(schema(&id, &at, "a load lies on a part of the frame"));
            }
            if let Load::Area { contour, holes, .. } = l {
                if std::iter::once(contour).chain(holes).any(|c| c.len() < 3) {
                    out.push(schema(&id, &at, "a contour has three points or more"));
                }
            }
        }
    }
}

/// The heavy things of the user: one that stands somewhere has its mass and its size, one
/// that lies over a whole roof has neither and no place.
fn check_things(p: &Project, out: &mut Vec<Issue>) {
    let mut had = BTreeSet::new();
    for (i, t) in p.design_settings.things().iter().enumerate() {
        let id = [t.id.as_str()];
        let at = format!("/design_settings/things/{i}");
        if !had.insert(t.id.as_str()) {
            out.push(schema(&id, &at, "two things have one id"));
        }
        if p.meta.next_id.get("thg").copied().unwrap_or(0) <= t.id.number() {
            let why = "next_id is not above the number of a thing";
            out.push(schema(&id, "/meta/next_id/thg", why));
        }
        let positive = |v: Option<crate::Real>| v.is_some_and(|v| v.0 > 0.0);
        let sized = t.size_mm.is_some_and(|s| s.iter().all(|v| v.0 > 0));
        let right = if t.kind.over_roof() {
            let alone = t.mass_kg.is_none() && t.size_mm.is_none() && t.at.is_none();
            let weighs = t.kg_m2.is_none() || positive(t.kg_m2);
            weighs && alone && t.on_roof && t.room.is_none()
        } else {
            positive(t.mass_kg) && t.kg_m2.is_none() && sized
        };
        if !right {
            let why = "a thing has mass_kg and size_mm, one over a whole roof neither";
            out.push(schema(&id, &at, why));
        }
    }
}

/// What the heat and the air go through: a wall and a window let some heat through, a share
/// of the sun is 0 to 1, and air passes under a door.
fn check_thermal(p: &Project, out: &mut Vec<Issue>) {
    for (i, w) in p.lib.wall_types.iter().enumerate() {
        if w.u_w_m2k.as_ref().is_some_and(|u| u.value.0 <= 0.0) {
            let at = format!("/lib/wall_types/{i}/u_w_m2k/value");
            out.push(schema(&[w.id.as_str()], &at, "u_w_m2k is above zero"));
        }
    }
    for (i, t) in p.lib.opening_types.iter().enumerate() {
        let id = [t.id.as_str()];
        let window = t.kind == OpeningKind::Window;
        let mut wrong = |field: &str, why: &str| {
            let at = format!("/lib/opening_types/{i}/{field}/value");
            out.push(schema(&id, &at, why));
        };
        if t.u_w_m2k.as_ref().is_some_and(|u| u.value.0 <= 0.0) {
            wrong("u_w_m2k", "u_w_m2k is above zero");
        }
        let shgc = t.shgc.as_ref().map(|s| s.value.0);
        if shgc.is_some_and(|s| !t.glazed() || !(0.0..=1.0).contains(&s)) {
            wrong("shgc", "of a window or a door of glass, a share 0 to 1");
        }
        if t.transfer_cm2
            .as_ref()
            .is_some_and(|a| window || a.value.0 < 0.0)
        {
            wrong("transfer_cm2", "of a door, an area of zero or more");
        }
    }
}

/// What was said about the building services: the numbers that no house has are refused
/// here, the unusual ones by the operation that writes them.
fn check_mep_inputs(p: &Project, out: &mut Vec<Issue>) {
    let i = &p.mep.inputs;
    let mut wrong = |field: String, why: &str| {
        out.push(schema(&[], &format!("/mep/inputs/{field}"), why));
    };
    let real = |f: &Option<Fact<crate::Real>>| f.as_ref().map(|f| f.value.0);
    let indoor = i.indoor.clone().unwrap_or_default();
    let dhw = i.dhw.clone().unwrap_or_default();
    let inlet = i.water_inlet.clone().unwrap_or_default();
    let mut degrees = vec![
        ("indoor/t_c".to_string(), real(&indoor.t_c)),
        ("dhw/t_tank_c".into(), real(&dhw.t_tank_c)),
        ("install_t_c".into(), real(&i.install_t_c)),
    ];
    for (n, c) in i.cool_rooms.iter().enumerate() {
        degrees.push((format!("cool_rooms/{n}/t_c"), real(&c.t_c)));
    }
    for (field, t) in degrees {
        if t.is_some_and(|t| !(-50.0..=100.0).contains(&t)) {
            wrong(format!("{field}/value"), "a temperature is -50 to 100 C");
        }
    }
    if real(&indoor.rh_pct).is_some_and(|h| !(0.0..=100.0).contains(&h)) {
        wrong(
            "indoor/rh_pct/value".into(),
            "humidity is 0 to 100 per cent",
        );
    }
    let above = [
        ("dhw/t_heat_h", real(&dhw.t_heat_h)),
        ("water_inlet/pressure_kpa", real(&inlet.pressure_kpa)),
        ("water_inlet/flow_l_s", real(&inlet.flow_l_s)),
    ];
    for (field, v) in above {
        if v.is_some_and(|v| v <= 0.0) {
            wrong(format!("{field}/value"), "the number is above zero");
        }
    }
    let pad = i.plant.as_ref().and_then(|x| x.pad.as_ref());
    if pad.is_some_and(|c| c.value.len() < 3) {
        wrong(
            "plant/pad/value".into(),
            "a contour has three points or more",
        );
    }
    let twice = |names: Vec<&str>| names.iter().collect::<BTreeSet<_>>().len() < names.len();
    let lists = [
        (
            "cool_rooms",
            i.cool_rooms.iter().map(|c| c.room.as_str()).collect(),
        ),
        (
            "fixtures",
            i.fixtures.iter().map(|f| f.room.as_str()).collect(),
        ),
        ("packs", i.packs.iter().map(|x| x.pack.as_str()).collect()),
    ];
    for (field, names) in lists {
        if twice(names) {
            wrong(field.into(), "one entry for each");
        }
    }
}

/// The building services (PR 8.2): what cannot be of any house, or is not said the way the
/// schema says it. What the rules of the nets ask is for the checks of the group `mep`.
fn check_mep(p: &Project, out: &mut Vec<Issue>) {
    check_mep_inputs(p, out);
    let mut wrong = |id: &str, at: String, why: &str| {
        out.push(schema(&[id], &format!("/mep/{at}"), why));
    };
    for (i, e) in p.mep.equipment.iter().enumerate() {
        let id = e.id.as_str();
        if e.valve.is_some() != (e.kind == EquipmentKind::Valve) {
            let at = format!("equipment/{i}/valve");
            wrong(id, at, "a valve says what it does, nothing else has it");
        }
        if e.port.is_some() && e.kind != EquipmentKind::Idu {
            let at = format!("equipment/{i}/port");
            wrong(
                id,
                at,
                "an indoor unit hangs on an outlet, nothing else does",
            );
        }
        if e.form.is_some() && e.kind != EquipmentKind::Idu {
            let at = format!("equipment/{i}/form");
            wrong(id, at, "an indoor unit has a look, nothing else does");
        }
        let by_load = matches!(e.kind, EquipmentKind::Odu | EquipmentKind::Idu);
        if e.chosen.is_some() && !by_load {
            let at = format!("equipment/{i}/chosen");
            wrong(
                id,
                at,
                "air conditioners are chosen by the heat they take out",
            );
        }
        let Some(c) = &e.chosen else { continue };
        if by_load && c.of_system.is_some() != (e.kind == EquipmentKind::Odu) {
            let at = format!("equipment/{i}/chosen/of_system");
            wrong(id, at, "an outdoor unit is chosen for all that hangs on it");
        }
        if c.index.0 <= 0.0 || c.gives_w <= 0 || c.need_w < 0 {
            let at = format!("equipment/{i}/chosen");
            wrong(id, at, "what is chosen has a size and takes out heat");
        }
    }
    for (i, n) in p.mep.nets.iter().enumerate() {
        if n.charge_kg
            .is_some_and(|c| [c.r1, c.r2, c.r3].iter().any(|r| r.0 < 0.0))
        {
            let at = format!("nets/{i}/charge_kg");
            wrong(n.id.as_str(), at, "refrigerant is added, not taken away");
        }
    }
    for (i, s) in p.mep.segments.iter().enumerate() {
        let id = s.id.as_str();
        let kind = p.mep.net(&s.net).map(|n| n.kind);
        let turns = s.path.windows(2).all(|w| w[0] != w[1]);
        if s.path.len() < 2 || !turns {
            let why = "a run has two points or more, no two alike in a row";
            wrong(id, format!("segments/{i}/path"), why);
        }
        if kind.is_some_and(|k| s.pipe.is_some() != (k == NetKind::Refrigerant)) {
            let why = "a run of a refrigerant net says its line, no other does";
            wrong(id, format!("segments/{i}/pipe"), why);
        }
        let bare = s.d_mm.is_none() && s.w_mm.is_none() && s.h_mm.is_none();
        let sized = match s.size() {
            Some(Size::Round(_)) => true,
            Some(Size::Rect(..)) => kind.is_none_or(|k| k == NetKind::ExhaustDuct),
            None => bare && kind.is_none_or(|k| k == NetKind::Control),
        };
        if !sized {
            let why =
                "a pipe has d_mm; a duct d_mm, or w_mm and h_mm; a control line may have none";
            wrong(id, format!("segments/{i}"), why);
        }
        let least = match s.size() {
            Some(Size::Round(d)) => d,
            Some(Size::Rect(w, h)) => w.min(h),
            None => f64::INFINITY,
        };
        if s.wall_mm.is_some_and(|w| 2.0 * w.0 >= least) {
            let why = "the walls of a pipe leave room for what flows in it";
            wrong(id, format!("segments/{i}/wall_mm"), why);
        }
    }
    for (i, o) in p.mep.openings.iter().enumerate() {
        let id = o.id.as_str();
        let along = match &o.host {
            HostId::Wall(_) => true,
            HostId::Slab(_) => false,
            HostId::Footing(f) => {
                let host = p.structure.footings.iter().find(|x| &x.id == f);
                match host {
                    Some(f) => f.kind == FootingKind::GradeBeam,
                    None => o.offset_mm.is_some(),
                }
            }
        };
        let (axis, plan) = ((o.offset_mm, o.axis_z_mm), (o.x_mm, o.y_mm));
        let placed = match along {
            true => matches!((axis, plan), ((Some(_), Some(_)), (None, None))),
            false => matches!((axis, plan), ((None, None), (Some(_), Some(_)))),
        };
        if !placed {
            let why = "in a wall or a grade beam offset_mm and axis_z_mm, else x_mm and y_mm";
            wrong(id, format!("openings/{i}"), why);
        }
        if let Some(s) = &o.sleeve {
            let fits = match o.shape {
                Hole::Round(h) => s.od_mm.0 <= h.d_mm.0 as f64,
                Hole::Rect(_) => false,
            };
            if !fits || 2.0 * s.wall_mm.0 >= s.od_mm.0 {
                let why = "a sleeve is a pipe in a round opening at least as wide";
                wrong(id, format!("openings/{i}/sleeve"), why);
            }
        }
    }
}

/// The sizes a person has fixed: each of a part there may be, once, and with the numbers such a
/// part has.
fn check_fixed(p: &Project, out: &mut Vec<Issue>) {
    use crate::model::{SizeOf, SizeWord};
    let mut had = BTreeSet::new();
    for (i, s) in p.design_settings.sizes.iter().enumerate() {
        let at = format!("/design_settings/sizes/{i}");
        if !had.insert(s.of.as_str()) {
            out.push(schema(&[], &at, "one part has two sizes"));
        }
        let sides = s.sides().is_some_and(|v| v.iter().all(|v| *v > 0));
        let thick = s.thickness_mm.is_some_and(|t| t.0 > 0);
        let alone = [s.thickness_mm, s.b_mm, s.h_mm].iter().flatten().count();
        let right = match SizeOf::parse(&s.of) {
            Some(SizeOf::Word(SizeWord::Columns | SizeWord::Beams | SizeWord::GradeBeams)) => {
                sides && alone == 2
            }
            Some(SizeOf::Part(_, "col" | "bem")) => sides && alone == 2,
            Some(SizeOf::Part(_, "ftg")) => (sides && alone == 2) || (thick && alone == 1),
            Some(_) => thick && alone == 1,
            None => false,
        };
        if !right {
            let why = "a fixed size has the number of a part or a word for all of a kind, and \
                       thickness_mm, or b_mm and h_mm";
            out.push(schema(&[], &at, why));
        }
    }
}

fn check_ranges(p: &Project, out: &mut Vec<Issue>) {
    check_brief_ranges(&p.brief, out);
    check_loads(p, out);
    check_things(p, out);
    check_fixed(p, out);
    check_thermal(p, out);
    check_mep(p, out);
    for (i, t) in p.lib.opening_types.iter().enumerate() {
        if t.kind == crate::model::OpeningKind::Door
            && t.operation == Some(crate::model::Operation::Fixed)
        {
            let at = format!("/lib/opening_types/{i}/operation");
            out.push(schema(&[t.id.as_str()], &at, "a door is not fixed"));
        }
    }
    let site = &p.site;
    let sides = site.boundary.as_ref().map(|b| b.value.len());
    if let Some(u) = &site.utm_origin {
        let u = &u.value;
        if !(1..=60).contains(&u.zone) {
            out.push(schema(
                &[],
                "/site/utm_origin/value/zone",
                "UTM zone is 1 to 60",
            ));
        }
        let lim = 10_000_000_000i64;
        if !(0..=lim).contains(&u.east_mm) || !(0..=lim).contains(&u.north_mm) {
            out.push(schema(
                &[],
                "/site/utm_origin/value",
                "UTM easting and northing are 0 to 1e10 mm",
            ));
        }
        if !(-180.0..=180.0).contains(&u.grid_angle_deg.0) {
            out.push(schema(
                &[],
                "/site/utm_origin/value/grid_angle_deg",
                "the grid is turned by half a turn at most",
            ));
        }
    }
    if let Some(r) = &site.road_edge {
        if sides.is_none_or(|n| r.value as usize >= n) {
            out.push(schema(
                &[],
                "/site/road_edge/value",
                "road_edge is a side of the boundary",
            ));
        }
    }
    if let Some(s) = &site.setbacks {
        if sides != Some(s.value.len()) {
            out.push(schema(
                &[],
                "/site/setbacks/value",
                "one setback per side of the boundary",
            ));
        }
    }
    if let Some(a) = &site.north_angle_deg {
        if !(a.value.0 > -360.0 && a.value.0 < 360.0) {
            out.push(schema(
                &[],
                "/site/north_angle_deg/value",
                "north angle is within one turn",
            ));
        }
    }
    // Depths go down from the ground: a borehole has a bottom, the water is between the
    // ground and it, samples and layers are below the ground (PR 3.10; a sample below
    // the bottom is the warning `sample-outside`, samples out of order the finding
    // `geology-depth-order`, not errors of the model).
    for (i, b) in p.geology.boreholes.iter().enumerate() {
        let id = [b.id.as_str()];
        let at = |f: String| format!("/geology/boreholes/{i}{f}");
        if b.end_mm.0 <= 0 {
            out.push(schema(
                &id,
                &at("/end_mm".into()),
                "a borehole goes below the ground",
            ));
        }
        if b.gwt_depth_mm.is_some_and(|w| w.0 < 0 || w.0 > b.end_mm.0) {
            out.push(schema(
                &id,
                &at("/gwt_depth_mm".into()),
                "the water is found between the ground and the bottom of the borehole",
            ));
        }
        for (j, s) in b.samples.iter().enumerate() {
            // The order of the depths is the finding `geology-depth-order`.
            if s.from_mm.0 < 0 {
                out.push(schema(
                    &id,
                    &at(format!("/samples/{j}/from_mm")),
                    "a sample is taken below the ground",
                ));
            }
        }
        for (j, l) in b.layers.iter().enumerate() {
            if l.top_mm.0 < 0 || l.bottom_mm.0 <= l.top_mm.0 {
                out.push(schema(
                    &id,
                    &at(format!("/layers/{j}")),
                    "a layer lies below the ground, its top above its bottom",
                ));
            }
        }
    }
    // The brief within what a reply can state (PR 3.10; the words are held to the limits
    // of `data/brief_limits.json` when they are read; the storeys are checked above).
    if let Some(b) = &p.brief.budget {
        if b.value.total.is_some_and(|t| t.0.is_nan() || t.0 <= 0.0) {
            out.push(schema(
                &[],
                "/brief/budget/value/total",
                "a budget is above 0",
            ));
        }
    }
    if let Some(r) = &p.brief.roof {
        let r = &r.value;
        let mut wrong = |at: &str, what: &str| {
            out.push(schema(&[], &format!("/brief/roof/value/{at}"), what));
        };
        let steep = |s: Option<Deg>| s.is_some_and(|s| !(0.0..90.0).contains(&s.0));
        if steep(r.slope_deg) {
            wrong("slope_deg", "slope is 0 to below 90 degrees");
        }
        if let Some(e) = &r.edge {
            if steep(e.slope_deg) {
                wrong("edge/slope_deg", "slope is 0 to below 90 degrees");
            }
            if e.width_mm.is_some_and(|w| w.0 <= 0) {
                wrong("edge/width_mm", "a band along the edges is wider than 0");
            }
        }
        if r.overhang_mm.is_some_and(|o| o.0 < 0) {
            wrong("overhang_mm", "an overhang is 0 or more");
        }
        if r.top_mm.is_some_and(|t| t.0 <= 0) {
            wrong("top_mm", "the top of a roof is above the floor");
        }
    }
    for (i, r) in p.brief.program.iter().enumerate() {
        let a = &r.area_m2.value;
        if [a.min.0, a.target.0, a.max.0]
            .iter()
            .any(|v| !(*v > 0.0 && *v <= 2000.0))
        {
            let at = format!("/brief/program/{i}/area_m2/value");
            out.push(schema(
                &[r.id.as_str()],
                &at,
                "a room is above 0 and at most 2000 m2",
            ));
        }
    }
    for (i, b) in p.geology.boreholes.iter().enumerate() {
        let lat_bad = b.lat.is_some_and(|v| !(-90.0..=90.0).contains(&v.0));
        let lon_bad = b.lon.is_some_and(|v| !(-180.0..=180.0).contains(&v.0));
        if lat_bad || lon_bad {
            let at = format!("/geology/boreholes/{i}");
            out.push(schema(
                &[b.id.as_str()],
                &at,
                "latitude is -90 to 90, longitude -180 to 180",
            ));
        }
    }
    for (i, w) in p.arch.walls.iter().enumerate() {
        // From one end to the other, each farther than the one before it.
        let mut before = 0i128;
        let inside = w.bends.iter().all(|q| {
            let at = i128::from(q.at_mm.0);
            let fine = at > before && at * at < len2(w.a, w.b);
            before = at;
            fine
        });
        if !inside {
            let at = format!("/arch/walls/{i}/bends");
            out.push(schema(
                &[w.id.as_str()],
                &at,
                "the bends of a wall lie between its ends, in order from a",
            ));
        }
    }
    for (i, r) in p.arch.roofs.iter().enumerate() {
        if !(r.slope_deg.0 >= 0.0 && r.slope_deg.0 < 90.0) {
            let at = format!("/arch/roofs/{i}/slope_deg");
            out.push(schema(
                &[r.id.as_str()],
                &at,
                "slope is 0 to below 90 degrees",
            ));
        }
        if let Some(e) = &r.edge {
            if !(e.slope_deg.0 >= 0.0 && e.slope_deg.0 < 90.0) || e.depth_mm.0 < 0 {
                let at = format!("/arch/roofs/{i}/edge");
                out.push(schema(
                    &[r.id.as_str()],
                    &at,
                    "the slope along the eaves is 0 to below 90 degrees, its line not outside the walls",
                ));
            }
        }
    }
    for (i, pl) in p.structure.piles.iter().enumerate() {
        if pl.install_design == crate::model::PileInstall::Bored {
            let at = format!("/struct/piles/{i}/install_design");
            out.push(schema(
                &[pl.id.as_str()],
                &at,
                "a pile of the design is driven, with or without pre-boring",
            ));
        }
    }
    for (i, c) in p.structure.columns.iter().enumerate() {
        if c.rotation_deg != 0 && c.rotation_deg != 90 {
            let at = format!("/struct/columns/{i}/rotation_deg");
            out.push(schema(
                &[c.id.as_str()],
                &at,
                "a column turns 0 or 90 degrees",
            ));
        }
    }
    for (i, b) in p.structure.beams.iter().enumerate() {
        let Some(top) = b.top_z_mm else { continue };
        let storey = p.levels.iter().find(|l| l.id == b.level);
        let above = storey.is_none_or(|l| top.0 > l.elevation_mm.0.saturating_add(l.height_mm.0));
        // Under the slab of a terrace on a roof, which lies lower than its floor (PR 5.7).
        let lower = storey.is_some_and(|l| {
            (l.elevation_mm.0.saturating_sub(LOWER_MM)..l.elevation_mm.0).contains(&top.0)
        });
        let right = match b.kind {
            BeamKind::Roof => above,
            BeamKind::Floor => lower,
            BeamKind::Lintel => false,
        };
        if !right {
            let at = format!("/struct/beams/{i}/top_z_mm");
            out.push(schema(
                &[b.id.as_str()],
                &at,
                "top_z_mm is for a roof beam above the top of its storey and for a floor beam under a terrace, less than 1 m lower than the floor",
            ));
        }
    }
    for (i, s) in p.structure.slabs.iter().enumerate() {
        let floor = s.kind == SlabKind::Floor;
        if s.drop_mm.0 != 0 && !(floor && (1..LOWER_MM).contains(&s.drop_mm.0)) {
            let at = format!("/struct/slabs/{i}/drop_mm");
            out.push(schema(
                &[s.id.as_str()],
                &at,
                "a slab lies lower than its floor, by less than 1 m",
            ));
        }
    }
    let lowest = p.levels.iter().map(|l| l.elevation_mm.0).min();
    for (i, s) in p.arch.spaces.iter().enumerate() {
        let Some(sky) = &s.open_sky else { continue };
        let own = p.levels.iter().find(|l| l.id == s.level);
        let up = own.is_some_and(|l| Some(l.elevation_mm.0) > lowest);
        let warm = (0..=500).contains(&sky.insulation_mm.0);
        if s.kind != RoomKind::Terrace || !up || !warm {
            let at = format!("/arch/spaces/{i}/open_sky");
            out.push(schema(
                &[s.id.as_str()],
                &at,
                "open_sky is for a terrace over another storey, with 0 to 500 mm of insulation",
            ));
        }
    }
    if let Some(c) = &p.design_settings.country {
        if c.len() != 2 || !c.bytes().all(|b| b.is_ascii_lowercase()) {
            out.push(schema(
                &[],
                "/design_settings/country",
                "a country is two lower case letters",
            ));
        }
    }
    if let Some(fc) = &p.structure.foundation_choice {
        if !(1..=5).contains(&fc.rule) {
            out.push(schema(
                &[],
                "/struct/foundation_choice/rule",
                "the choice rules are 1 to 5",
            ));
        }
    }
    for (i, f) in p.structure.footings.iter().enumerate() {
        let at = format!("/struct/footings/{i}");
        let id = f.id.as_str();
        let plate = f.contour.is_some() && f.thickness_mm.is_some();
        let beamish = f.a.is_some() || f.b.is_some() || f.section.is_some();
        match f.kind {
            FootingKind::Raft | FootingKind::PileCap => {
                if !plate || beamish {
                    out.push(schema(
                        &[id],
                        &at,
                        "a raft or pile cap has contour and thickness_mm, no a, b, section",
                    ));
                }
            }
            FootingKind::GradeBeam => {
                let held = |l: &crate::Flank| l.out_mm.0 > 0 && l.from_mm.0 < l.to_mm.0;
                if !f.flank.as_ref().is_none_or(held) {
                    let at = format!("{at}/flank");
                    out.push(schema(&[id], &at, "a flank has a length and a width"));
                }
                let ok = f.a.is_some() && f.b.is_some() && f.section.is_some();
                if !ok || f.contour.is_some() || f.thickness_mm.is_some() || !f.piles.is_empty() {
                    out.push(schema(
                        &[id],
                        &at,
                        "a grade beam has a, b and section, no contour, thickness_mm, piles",
                    ));
                }
            }
        }
    }
}

// ------------------------------------------------------------------ sizes

struct Sizes<'a> {
    out: &'a mut Vec<Issue>,
}

impl Sizes<'_> {
    /// `value` must be above zero.
    fn positive(&mut self, id: &str, field: &str, value: i128) {
        if value <= 0 {
            self.report(id, field, value.to_string());
        }
    }

    /// `value` must not be negative.
    fn not_negative(&mut self, id: &str, field: &str, value: i128) {
        if value < 0 {
            self.report(id, field, value.to_string());
        }
    }

    fn report(&mut self, id: &str, field: &str, value: String) {
        let ids: Vec<&str> = if id.contains('-') && split_id(id).is_some() {
            vec![id]
        } else {
            vec![]
        };
        self.out.push(issue(
            Code::SizeNotPositive,
            &ids,
            &[("where", format!("{id}.{field}")), ("value", value)],
        ));
    }
}

fn span(a: Mm, b: Mm) -> i128 {
    i128::from(b.0) - i128::from(a.0)
}

fn len2(a: Xy, b: Xy) -> i128 {
    let dx = i128::from(b.0 .0 - a.0 .0);
    let dy = i128::from(b.1 .0 - a.1 .0);
    dx * dx + dy * dy
}

fn check_sizes(p: &Project, out: &mut Vec<Issue>) {
    let mut s = Sizes { out };
    if let Some(sb) = &p.site.setbacks {
        for (i, d) in sb.value.iter().enumerate() {
            s.not_negative("site", &format!("setbacks[{i}]"), d.0.into());
        }
    }
    for b in &p.geology.boreholes {
        s.positive(b.id.as_str(), "end_mm", b.end_mm.0.into());
    }
    for l in &p.levels {
        s.positive(l.id.as_str(), "height_mm", l.height_mm.0.into());
    }
    for g in &p.grid {
        s.positive(g.id.as_str(), "to_mm - from_mm", span(g.from_mm, g.to_mm));
    }
    for m in &p.lib.materials {
        if m.density_kg_m3.0 <= 0.0 {
            s.report(
                m.id.as_str(),
                "density_kg_m3",
                crate::canonical::canonical_f64(m.density_kg_m3.0),
            );
        }
    }
    for x in &p.lib.sections {
        s.positive(x.id.as_str(), "b_mm", x.b_mm.0.into());
        s.positive(x.id.as_str(), "h_mm", x.h_mm.0.into());
    }
    for w in &p.lib.wall_types {
        s.positive(w.id.as_str(), "thickness_mm", w.thickness_mm.0.into());
    }
    for o in &p.lib.opening_types {
        s.positive(o.id.as_str(), "width_mm", o.width_mm.0.into());
        s.positive(o.id.as_str(), "height_mm", o.height_mm.0.into());
        s.not_negative(o.id.as_str(), "sill_mm", o.sill_mm.0.into());
        if let Some(d) = o.depth_mm {
            s.positive(o.id.as_str(), "depth_mm", d.0.into());
        }
    }
    for x in &p.arch.spaces {
        if x.net_area_m2.0 <= 0.0 {
            s.report(
                x.id.as_str(),
                "net_area_m2",
                crate::canonical::canonical_f64(x.net_area_m2.0),
            );
        }
    }
    for w in &p.arch.walls {
        s.positive(w.id.as_str(), "height_mm", w.height_mm.0.into());
        if let Some(h) = w.height_b_mm {
            s.positive(w.id.as_str(), "height_b_mm", h.0.into());
        }
        for q in &w.bends {
            s.positive(w.id.as_str(), "bends.height_mm", q.height_mm.0.into());
        }
        s.positive(w.id.as_str(), "length", len2(w.a, w.b));
    }
    for o in &p.arch.openings {
        s.positive(o.id.as_str(), "width_mm", o.width_mm.0.into());
        s.positive(
            o.id.as_str(),
            "head_mm - sill_mm",
            span(o.sill_mm, o.head_mm),
        );
    }
    for x in &p.arch.stairs {
        let id = x.id.as_str();
        s.positive(id, "risers", x.risers.into());
        s.positive(id, "tread_mm", x.tread_mm.0.into());
        s.positive(id, "width_mm", x.width_mm.0.into());
        s.positive(
            id,
            "rect.max.x - rect.min.x",
            span(x.rect.min.0, x.rect.max.0),
        );
        s.positive(
            id,
            "rect.max.y - rect.min.y",
            span(x.rect.min.1, x.rect.max.1),
        );
    }
    for r in &p.arch.roofs {
        s.not_negative(r.id.as_str(), "overhang_mm", r.overhang_mm.0.into());
        if let Some(t) = r.thickness_mm {
            s.positive(r.id.as_str(), "thickness_mm", t.0.into());
        }
    }
    let st = &p.structure;
    for c in &st.columns {
        s.positive(
            c.id.as_str(),
            "top_z_mm - bottom_z_mm",
            span(c.bottom_z_mm, c.top_z_mm),
        );
    }
    for b in &st.beams {
        if b.a == b.b {
            s.report(b.id.as_str(), "length", "0".into());
        }
    }
    for x in &st.slabs {
        s.positive(x.id.as_str(), "thickness_mm", x.thickness_mm.0.into());
    }
    for f in &st.footings {
        if let Some(t) = f.thickness_mm {
            s.positive(f.id.as_str(), "thickness_mm", t.0.into());
        }
        if let (Some(a), Some(b)) = (&f.a, &f.b) {
            if a == b {
                s.report(f.id.as_str(), "length", "0".into());
            }
        }
    }
    for x in &st.piles {
        let id = x.id.as_str();
        s.positive(id, "length_mm", x.length_mm.0.into());
        let known = [
            ("allow_kn", x.allow_kn),
            ("k_v_kn_per_mm", Some(x.k_v_kn_per_mm.value)),
            ("k_h_kn_per_mm", Some(x.k_h_kn_per_mm.value)),
        ];
        for (field, v) in known.into_iter().filter_map(|(f, v)| Some((f, v?))) {
            if v.0 <= 0.0 {
                s.report(id, field, crate::canonical::canonical_f64(v.0));
            }
        }
    }
    mep_sizes(p, &mut s);
}

/// The sizes of the building services: whole millimetres of what stands, tenths of a pipe.
fn mep_sizes(p: &Project, s: &mut Sizes) {
    let m = &p.mep;
    let boxes = m.equipment.iter().map(|e| (e.id.as_str(), e.size_mm));
    let boxes = boxes.chain(m.fixtures.iter().map(|x| (x.id.as_str(), x.size_mm)));
    for (id, size) in boxes {
        for (n, v) in size.into_iter().flatten().enumerate() {
            s.positive(id, &format!("size_mm[{n}]"), v.0.into());
        }
    }
    let mut above = |id: &str, field: &str, v: Option<f64>| {
        if let Some(v) = v.filter(|v| *v <= 0.0) {
            s.report(id, field, crate::canonical::canonical_f64(v));
        }
    };
    for x in &m.segments {
        let id = x.id.as_str();
        above(id, "d_mm", x.d_mm.map(|v| v.0));
        above(id, "w_mm", x.w_mm.map(|v| v.0 as f64));
        above(id, "h_mm", x.h_mm.map(|v| v.0 as f64));
        above(id, "wall_mm", x.wall_mm.map(|v| v.0));
        above(id, "insulation_mm", x.insulation_mm.map(|v| v.0));
    }
    for o in &m.openings {
        let id = o.id.as_str();
        match o.shape {
            Hole::Round(h) => above(id, "shape.d_mm", Some(h.d_mm.0 as f64)),
            Hole::Rect(h) => {
                above(id, "shape.w_mm", Some(h.w_mm.0 as f64));
                above(id, "shape.h_mm", Some(h.h_mm.0 as f64));
            }
        }
        if let Some(t) = &o.sleeve {
            above(id, "sleeve.od_mm", Some(t.od_mm.0));
            above(id, "sleeve.wall_mm", Some(t.wall_mm.0));
            above(id, "sleeve.length_mm", Some(t.length_mm.0 as f64));
        }
    }
}

// ------------------------------------------------------------------ storey bands

fn check_levels(p: &Project, out: &mut Vec<Issue>) {
    let mut lv: Vec<&Level> = p.levels.iter().collect();
    lv.sort_by(|a, b| a.elevation_mm.cmp(&b.elevation_mm).then(a.id.cmp(&b.id)));
    for w in lv.windows(2) {
        let (lo, hi) = (w[0], w[1]);
        let top = i128::from(lo.elevation_mm.0) + i128::from(lo.height_mm.0);
        if i128::from(hi.elevation_mm.0) != top {
            let detail = format!(
                "{}.elevation_mm = {} \u{2260} {}.elevation_mm + height_mm = {}",
                hi.id, hi.elevation_mm.0, lo.id, top
            );
            out.push(issue(
                Code::LevelOrder,
                &[hi.id.as_str(), lo.id.as_str()],
                &[("detail", detail)],
            ));
        }
    }
    let by_id: BTreeMap<&str, &Level> = p.levels.iter().map(|l| (l.id.as_str(), l)).collect();
    let tol = i128::from(tolerances().closure_mm);
    // A wall of the highest storey under a roof may rise above the storey to the
    // underside of a slope (a wall under the high edge of a shed roof).
    let under_roof =
        |w: &crate::Wall| !p.arch.roofs.is_empty() && lv.last().is_some_and(|l| l.id == w.level);
    for w in &p.arch.walls {
        if let Some(l) = by_id.get(w.level.as_str()) {
            let h = w.most_height().0;
            let field = if h == w.height_mm.0 {
                "height_mm"
            } else if h == w.height_b().0 {
                "height_b_mm"
            } else {
                "bends.height_mm"
            };
            if i128::from(h) > i128::from(l.height_mm.0) + tol && !under_roof(w) {
                let detail = format!(
                    "{}.{field} = {} > {}.height_mm = {}",
                    w.id, h, l.id, l.height_mm.0
                );
                out.push(issue(
                    Code::LevelOrder,
                    &[w.id.as_str()],
                    &[("detail", detail)],
                ));
            }
        }
    }
    for s in &p.arch.stairs {
        if let (Some(a), Some(b)) = (by_id.get(s.from.as_str()), by_id.get(s.to.as_str())) {
            if a.elevation_mm >= b.elevation_mm {
                let detail = format!(
                    "{}: from {} ({}) is not below to {} ({})",
                    s.id, a.id, a.elevation_mm.0, b.id, b.elevation_mm.0
                );
                out.push(issue(
                    Code::LevelOrder,
                    &[s.id.as_str()],
                    &[("detail", detail)],
                ));
            }
        }
    }
}

// ------------------------------------------------------------------ contours

fn check_contour(id: &str, place: &str, pts: &[Xy], out: &mut Vec<Issue>) {
    let ids: Vec<&str> = if split_id(id).is_some() {
        vec![id]
    } else {
        vec![]
    };
    let n = pts.len();
    let repeated = (0..n).any(|i| pts[i] == pts[(i + 1) % n]);
    if n < 3 || repeated {
        out.push(issue(
            Code::ContourOpen,
            &ids,
            &[("where", place.to_string())],
        ));
        return;
    }
    let pl = poly(pts);
    if pl.self_intersects() {
        out.push(issue(
            Code::ContourSelfIntersect,
            &ids,
            &[("where", place.to_string())],
        ));
    } else if pl.area() == 0 {
        out.push(issue(
            Code::SizeNotPositive,
            &ids,
            &[("where", place.to_string()), ("value", "0".into())],
        ));
    }
}

fn check_contours(p: &Project, out: &mut Vec<Issue>) {
    if let Some(b) = &p.site.boundary {
        check_contour("site", "site.boundary", &b.value, out);
    }
    for s in &p.arch.spaces {
        check_contour(s.id.as_str(), &format!("{}.contour", s.id), &s.contour, out);
        let sides = s.contour.len() as u32;
        if s.open_sides.iter().any(|&i| i >= sides) {
            let at = format!("{}.open_sides", s.id);
            out.push(schema(
                &[s.id.as_str()],
                &at,
                "open_sides are sides of the contour",
            ));
        }
    }
    for r in &p.arch.roofs {
        for (i, pl) in r.planes.iter().enumerate() {
            let n = pl.points.len();
            let repeated = (0..n).any(|k| pl.points[k] == pl.points[(k + 1) % n]);
            let place = format!("{}.planes[{i}]", r.id);
            if n < 3 || repeated {
                out.push(issue(
                    Code::ContourOpen,
                    &[r.id.as_str()],
                    &[("where", place)],
                ));
                continue;
            }
            // A point on the straight line between its neighbours: the release cannot
            // build the plane from such points (PR 3.14).
            let pts = &pl.points;
            let straight = (0..n).find(|&k| {
                let (a, b, c) = (pts[(k + n - 1) % n], pts[k], pts[(k + 1) % n]);
                let u = [
                    i128::from(b.0 .0 - a.0 .0),
                    i128::from(b.1 .0 - a.1 .0),
                    i128::from(b.2 .0 - a.2 .0),
                ];
                let v = [
                    i128::from(c.0 .0 - b.0 .0),
                    i128::from(c.1 .0 - b.1 .0),
                    i128::from(c.2 .0 - b.2 .0),
                ];
                u[1] * v[2] == u[2] * v[1]
                    && u[2] * v[0] == u[0] * v[2]
                    && u[0] * v[1] == u[1] * v[0]
            });
            if let Some(k) = straight {
                out.push(issue(
                    Code::RoofPlanePoint,
                    &[r.id.as_str()],
                    &[("where", format!("{place}.points[{k}]"))],
                ));
            }
        }
    }
    for s in &p.structure.slabs {
        check_contour(s.id.as_str(), &format!("{}.contour", s.id), &s.contour, out);
    }
    for f in &p.structure.footings {
        if let Some(c) = &f.contour {
            check_contour(f.id.as_str(), &format!("{}.contour", f.id), c, out);
        }
    }
}

// ------------------------------------------------------------------ openings

fn check_openings(p: &Project, out: &mut Vec<Issue>) {
    let walls: BTreeMap<&str, &Wall> = p.arch.walls.iter().map(|w| (w.id.as_str(), w)).collect();
    for o in &p.arch.openings {
        let Some(w) = walls.get(o.host.as_str()) else {
            continue;
        };
        let end = i128::from(o.offset_mm.0) + i128::from(o.width_mm.0);
        let mut problems = Vec::new();
        if o.offset_mm.0 < 0 {
            problems.push(format!("offset_mm = {} < 0", o.offset_mm.0));
        }
        if end > 0 && end * end > len2(w.a, w.b) {
            problems.push(format!("offset_mm + width_mm = {end} > {}.length", w.id));
        }
        if o.sill_mm.0 < 0 {
            problems.push(format!("sill_mm = {} < 0", o.sill_mm.0));
        }
        // The lowest point of the top of the wall over the opening.
        let lowest = w.lowest_over(o.offset_mm.0 as f64, end as f64);
        if o.head_mm.0 as f64 > lowest {
            problems.push(format!(
                "head_mm = {} > {}.height_mm = {}",
                o.head_mm.0, w.id, lowest as i64
            ));
        }
        if !problems.is_empty() {
            out.push(issue(
                Code::OpeningOutsideWall,
                &[o.id.as_str(), w.id.as_str()],
                &[("host", w.id.to_string()), ("detail", problems.join("; "))],
            ));
        }
    }
    check_opening_overlap(p, out);
    check_opening_types(p, out);
}

/// Two openings of one wall take the same stretch of it (PR 3.14).
fn check_opening_overlap(p: &Project, out: &mut Vec<Issue>) {
    let mut by_wall: BTreeMap<&str, Vec<&crate::model::Opening>> = BTreeMap::new();
    for o in &p.arch.openings {
        by_wall.entry(o.host.as_str()).or_default().push(o);
    }
    for (wall, list) in &by_wall {
        for (i, a) in list.iter().enumerate() {
            for b in &list[i + 1..] {
                let (a0, a1) = (a.offset_mm.0, a.offset_mm.0 + a.width_mm.0);
                let (b0, b1) = (b.offset_mm.0, b.offset_mm.0 + b.width_mm.0);
                let common = a1.min(b1) - a0.max(b0);
                if common > 0 {
                    let (x, y) = if a.id <= b.id { (a, b) } else { (b, a) };
                    out.push(
                        issue(
                            Code::OpeningOverlap,
                            &[x.id.as_str(), y.id.as_str()],
                            &[
                                ("a", x.id.to_string()),
                                ("b", y.id.to_string()),
                                ("host", wall.to_string()),
                                ("len", common.to_string()),
                            ],
                        )
                        .with_data("overlap_mm", serde_json::json!(common)),
                    );
                }
            }
        }
    }
}

/// An opening is its type: the same kind, width, height and sill (PR 3.14).
fn check_opening_types(p: &Project, out: &mut Vec<Issue>) {
    let types: BTreeMap<&str, &crate::model::OpeningType> = p
        .lib
        .opening_types
        .iter()
        .map(|t| (t.id.as_str(), t))
        .collect();
    for o in &p.arch.openings {
        let Some(t) = types.get(o.opening_type.as_str()) else {
            continue;
        };
        let mut problems = Vec::new();
        let ty = t.id.as_str();
        if o.kind != t.kind {
            problems
                .push(format!("kind = {:?} != {ty}.kind = {:?}", o.kind, t.kind).to_lowercase());
        }
        if o.width_mm != t.width_mm {
            problems.push(format!(
                "width_mm = {} != {ty}.width_mm = {}",
                o.width_mm.0, t.width_mm.0
            ));
        }
        if o.head_mm.0 - o.sill_mm.0 != t.height_mm.0 {
            problems.push(format!(
                "head_mm - sill_mm = {} != {ty}.height_mm = {}",
                o.head_mm.0 - o.sill_mm.0,
                t.height_mm.0
            ));
        }
        if o.sill_mm != t.sill_mm {
            problems.push(format!(
                "sill_mm = {} != {ty}.sill_mm = {}",
                o.sill_mm.0, t.sill_mm.0
            ));
        }
        if !problems.is_empty() {
            out.push(issue(
                Code::OpeningTypeMismatch,
                &[o.id.as_str()],
                &[
                    ("id", o.id.to_string()),
                    ("type", t.id.to_string()),
                    ("detail", problems.join("; ")),
                ],
            ));
        }
    }
}

// ------------------------------------------------------------------ envelope

/// Every end of an external wall meets the end of another external wall of its level
/// within the closure tolerance (`_envelope_closure`).
fn check_envelope(p: &Project, out: &mut Vec<Issue>) {
    let tol = i128::from(tolerances().closure_mm);
    let mut by_level: BTreeMap<&str, Vec<(&Wall, Xy)>> = BTreeMap::new();
    for w in p.arch.walls.iter().filter(|w| w.external) {
        let ends = by_level.entry(w.level.as_str()).or_default();
        ends.push((w, w.a));
        ends.push((w, w.b));
    }
    for (level, ends) in &by_level {
        if ends.len() < 2 {
            continue;
        }
        for (w, pt) in ends {
            let peers = ends
                .iter()
                .filter(|(_, q)| len2(*pt, *q) <= tol * tol)
                .count();
            if peers < 2 {
                out.push(issue(
                    Code::EnvelopeOpen,
                    &[w.id.as_str()],
                    &[
                        ("level", level.to_string()),
                        ("x", pt.0 .0.to_string()),
                        ("y", pt.1 .0.to_string()),
                        ("tol", tol.to_string()),
                    ],
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::{Timestamp, Title, Uuid};

    fn empty() -> Project {
        Project::new(
            Uuid::parse("00000000-0000-4000-8000-000000000001").unwrap(),
            Title::parse("t").unwrap(),
            Timestamp::parse("2026-01-01T00:00:00Z").unwrap(),
        )
    }

    #[test]
    fn an_empty_project_is_clean() {
        assert!(validate(&empty()).is_empty());
    }

    #[test]
    fn tolerances_load() {
        let t = tolerances();
        assert_eq!((t.overlap_mm, t.closure_mm), (1, 50));
    }

    /// The bends of the top of a wall (schema 1.11, PR 5.7) lie between its ends, one after
    /// another, and a window under the ridge may be higher than one at the end of a gable.
    #[test]
    fn a_wall_bends_between_its_ends() {
        let mut v = serde_json::to_value(empty()).unwrap();
        v["levels"] = serde_json::json!([{
            "id": "lvl-1", "name": "1", "elevation_mm": 0, "height_mm": 3000,
            "origin": {"op": 1, "rule": "user"}
        }]);
        v["meta"]["next_id"] = serde_json::json!({"lvl": 2, "wal": 2, "opn": 2});
        let wall = |bends: &[(i64, i64)]| {
            let bends: Vec<_> = bends
                .iter()
                .map(|(at, h)| serde_json::json!({"at_mm": at, "height_mm": h}))
                .collect();
            serde_json::json!([{
                "id": "wal-1", "level": "lvl-1", "a": [0, 0], "b": [0, 8000], "type": "wtp-1",
                "height_mm": 3000, "bends": bends, "external": true, "load_bearing": false,
                "origin": {"op": 1, "rule": "user"}
            }])
        };
        let found = |v: &serde_json::Value, code: Code| -> Vec<String> {
            let p: Project = crate::from_value(v).unwrap();
            let of = validate(&p).into_iter().filter(|i| i.code == code);
            of.map(|i| i.message).collect()
        };
        for (bends, wrong) in [
            (vec![(4000, 4500)], false),
            (vec![(2000, 4000), (6000, 4000)], false),
            (vec![(0, 4500)], true),
            (vec![(8000, 4500)], true),
            (vec![(5000, 4500), (4000, 4500)], true),
        ] {
            v["arch"]["walls"] = wall(&bends);
            let got = found(&v, Code::SchemaInvalid);
            assert_eq!(got.len(), usize::from(wrong), "{bends:?}: {got:?}");
        }
        v["arch"]["walls"] = wall(&[(4000, 0)]);
        assert_eq!(found(&v, Code::SizeNotPositive).len(), 1);
        // A window with its head at 3400: under the ridge, and at the end of the gable.
        v["arch"]["walls"] = wall(&[(4000, 4500)]);
        let window = |offset: i64| {
            serde_json::json!([{
                "id": "opn-1", "host": "wal-1", "kind": "window", "offset_mm": offset,
                "width_mm": 1000, "sill_mm": 2400, "head_mm": 3400, "type": "otp-1",
                "origin": {"op": 1, "rule": "user"}
            }])
        };
        v["arch"]["openings"] = window(3500);
        assert_eq!(found(&v, Code::OpeningOutsideWall), Vec::<String>::new());
        v["arch"]["openings"] = window(300);
        let got = found(&v, Code::OpeningOutsideWall);
        assert!(got.len() == 1 && got[0].contains("3112"), "{got:?}");
    }

    /// PR 3.10: depths go down from the ground, and the brief is within what a reply can
    /// state; what an outside file or agent put past that is an error of the model.
    #[test]
    fn depths_and_the_brief_are_where_they_can_be() {
        let mut v = serde_json::to_value(empty()).unwrap();
        let sample = |from: i64, to: i64| {
            serde_json::json!({"from_mm": from, "to_mm": to, "method": "ss", "uscs": "CL",
                               "n": 10, "src": {"page": 1}})
        };
        v["geology"]["boreholes"] = serde_json::json!([{
            "id": "bh-1", "x_mm": 0, "y_mm": 0, "ground_z_mm": 0, "end_mm": 6000,
            "gwt_depth_mm": 7000,
            "samples": [sample(-500, 0), sample(1000, 1450)],
            "origin": {"op": 1, "rule": "user"}
        }]);
        v["brief"]["levels_count"] =
            serde_json::json!({"value": 9, "source": {"kind": "default", "rule": "r"}});
        v["meta"]["next_id"] = serde_json::json!({"bh": 2});
        let p: Project = crate::from_value(&v).unwrap();
        let at: Vec<String> = validate(&p)
            .into_iter()
            .filter(|i| i.code == Code::SchemaInvalid)
            .map(|i| {
                i.data.as_ref().unwrap()["path"]
                    .as_str()
                    .unwrap_or("")
                    .to_string()
            })
            .collect();
        assert_eq!(
            at,
            [
                "/brief/levels_count/value",
                "/geology/boreholes/0/gwt_depth_mm",
                "/geology/boreholes/0/samples/0/from_mm",
            ]
        );
    }
}
