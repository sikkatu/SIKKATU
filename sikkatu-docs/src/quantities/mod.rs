// SPDX-License-Identifier: AGPL-3.0-or-later
//! What a house is made of and how much of it there is (PR 5.5): every quantity from the model and
//! the bars of its design, none from a mesh.
//!
//! [`Bill`] is all of it; [`Bill::table`] gives a schedule by its name ([`TABLES`]). The concrete
//! and the shuttering come from [`cast`], where every cubic millimetre is counted once; the bars
//! are those of `rebar.json` one by one; walls, openings, areas and roofs are measured as they are
//! built. What a schedule says of a part, the model of the building says of it too
//! ([`Bill::measures`]).

pub mod bvbs;
pub mod cast;
pub mod decks;
pub mod formula;
pub mod frame;
pub mod house;
pub mod more;
pub mod rules;
pub mod steel;
pub mod table;
pub mod words;
pub mod xlsx;

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};
use sikkatu_model::facade::skins;
use sikkatu_model::lang::{num, num2, unit};
use sikkatu_model::roof::{measure, slopes_of};
use sikkatu_model::walls::LayerOf;
use sikkatu_model::{Material, Project};

use cast::{Cast, Pour, Sort};
use frame::{kinds, stages, to_order, Kind, M2, M3};
use house::{covered_walls, openings_of, storeys};
use steel::Bars;
use table::{Cell, Table, Unit};

/// A length as people say it.
fn metres(mm: i64) -> String {
    let v = mm as f64 / 1000.0;
    let text = if mm % 100 == 0 { num(v) } else { num2(v) };
    format!("{text} {}", unit("m"))
}

/// The schedules by their names, in the order of the workbook: what to buy first.
pub const TABLES: [&str; 18] = [
    "buy",
    "pours",
    "concrete",
    "formwork",
    "order",
    "rebar",
    "rebar_pours",
    "rebar_steel",
    "rebar_shapes",
    "cutlist",
    "piles",
    "walls",
    "openings",
    "roof",
    "terraces",
    "areas",
    "rooms",
    "more",
];

/// Those that need the bars of a design.
pub const OF_BARS: [&str; 6] = [
    "order",
    "rebar",
    "rebar_pours",
    "rebar_steel",
    "rebar_shapes",
    "cutlist",
];

/// Those a builder orders the concrete and digs by: a release has them with the foundation in them
/// or not at all.
pub const OF_CONCRETE: [&str; 5] = ["buy", "pours", "concrete", "formwork", "more"];

/// What a house is made of.
pub struct Bill<'p> {
    pub project: &'p Project,
    pub bars: Option<Bars<'p>>,
    pub cast: Cast,
    kinds: Vec<Kind>,
    /// How thick the floor on the ground is.
    ground_mm: f64,
    /// What the owner has said of the rest ([`more`]).
    said: BTreeMap<String, more::Said>,
}

/// A quantity of an element by its name in IFC, in metres and their squares and cubes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Measure {
    pub name: &'static str,
    pub value: f64,
    pub unit: Unit,
}

impl<'p> Bill<'p> {
    pub fn new(
        project: &'p Project,
        bars: Option<Bars<'p>>,
        said: BTreeMap<String, more::Said>,
    ) -> Bill<'p> {
        let design = bars.map(|b| b.design);
        let ground = design.and_then(|d| d.ground.as_ref());
        let ground = ground.map_or(rules::ground_mm(), |g| g.thickness_mm as f64);
        let cast = Cast::new(project, ground);
        let kinds = kinds(project, &cast, design);
        Bill {
            project,
            bars,
            cast,
            kinds,
            ground_mm: ground,
            said,
        }
    }

    /// The schedule `name`; none that needs bars before there are any, and none that is empty.
    pub fn table(&self, name: &str) -> Option<Table> {
        let (p, cast, kinds) = (self.project, &self.cast, &self.kinds[..]);
        let t = match name {
            "buy" => self.buy(),
            "pours" => frame::pours(p, cast, &self.steel_before()),
            "concrete" => frame::concrete(p, cast, kinds, self.ground_mm),
            "formwork" => frame::formwork(cast, kinds),
            "order" => self.bars?.order(p),
            "rebar" => self.bars?.by_marks(kinds),
            "rebar_pours" => self.bars?.by_pours(p, cast, kinds),
            "rebar_steel" => self.bars?.by_steel(cast, kinds),
            "rebar_shapes" => self.bars?.shapes(),
            "cutlist" => self.bars?.cutlist(),
            "piles" => house::piles(p, self.bars.map(|b| b.design)),
            "walls" => house::walls(p),
            "openings" => house::openings(p),
            "roof" => house::roof(p),
            "terraces" => decks::terraces(p),
            "areas" => house::areas(p),
            "rooms" => house::rooms(p),
            "more" => more::table(&self.derived()),
            _ => return None,
        };
        (!t.rows.is_empty()).then_some(t)
    }

    /// Whether there is a frame with nothing under it: before the ground is known it has no
    /// foundation, and what is counted is too little to order by.
    pub fn no_foundation(&self) -> bool {
        let poured = self.cast.bodies.iter().any(|b| b.sort.poured());
        poured && self.project.structure.footings.is_empty()
    }

    /// The mark of every element that has one, as the drawings and the schedules have it (PR 5.6):
    /// parts that are built alike have the same.
    pub fn marks(&self) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        for k in &self.kinds {
            let Some(n) = k.mark else {
                continue;
            };
            let name = words::mark(k.sort.key(), n);
            // The floor on the ground is a part of its storey.
            let of = |id: &str| match k.sort {
                Sort::Ground => format!("{id}/ground"),
                _ => id.to_string(),
            };
            out.extend(k.ids().map(|id| (of(id), name.clone())));
        }
        let piles = self.bars.iter().flat_map(|b| &b.design.piles);
        out.extend(piles.map(|q| (q.id.to_string(), words::mark("pile", q.mark))));
        out
    }

    /// How thick the floor on the ground is, mm.
    pub fn ground_mm(&self) -> i64 {
        self.ground_mm.round() as i64
    }

    /// The schedules of a release.
    pub fn tables(&self) -> Vec<Table> {
        let less = self.no_foundation();
        let own = TABLES.iter().filter(|t| !less || !OF_CONCRETE.contains(t));
        own.filter_map(|t| self.table(t)).collect()
    }

    /// What the steel weighs that is tied before each pour.
    fn steel_before(&self) -> BTreeMap<Pour, f64> {
        let Some(b) = self.bars else {
            return BTreeMap::new();
        };
        let of = b.before(&self.cast).into_iter();
        of.map(|(pour, bars)| (pour, b.weigh(&bars))).collect()
    }

    /// Of each concrete: what is poured, and what is ordered for all the pours together, m3.
    fn concretes(&self) -> Vec<(Option<&'p Material>, f64, f64)> {
        let mut out: Vec<(Option<&Material>, f64, f64)> = Vec::new();
        for s in stages(self.project, &self.cast) {
            for (of, m3) in s.concrete {
                let id = |m: Option<&Material>| m.map(|m| (m.norm_class.clone(), m.grade.clone()));
                match out.iter_mut().find(|c| id(c.0) == id(of)) {
                    Some(c) => {
                        c.1 += m3;
                        c.2 += to_order(m3);
                    }
                    None => out.push((of, m3, to_order(m3))),
                }
            }
        }
        out.sort_by(|a, b| b.1.total_cmp(&a.1));
        out
    }

    /// `buy`: what the house takes, sort by sort.
    fn buy(&self) -> Table {
        let p = self.project;
        let mut t = Table::new("buy", &["what", "size", "unit", "amount", "order"]);
        let mut put = |what: &str, size: String, unit: &str, net: Cell, order: Cell| {
            t.put(vec![
                Cell::word("buys", what),
                Cell::text(size),
                Cell::word("units", unit),
                net,
                order,
            ]);
        };
        for (of, m3, order) in self.concretes() {
            let of = of.map_or(String::new(), |m| match m.grade == m.norm_class {
                true => m.grade.clone(),
                false => format!("{} ({})", m.grade, m.norm_class),
            });
            let (net, order) = (Cell::Real(m3, Unit::M3), Cell::Real(order, Unit::OrderM3));
            put("concrete", of, "m3", net, order);
        }
        let mut piles: BTreeMap<(String, i64), i64> = BTreeMap::new();
        for q in &p.structure.piles {
            let section = frame::section_of(p, Sort::Pile, q.id.as_str());
            *piles.entry((section, q.length_mm.0)).or_default() += 1;
        }
        for ((section, long), n) in piles {
            let of = format!("{section}, {}", metres(long));
            put("pile", of, "pieces", Cell::Whole(n), Cell::Whole(n));
        }
        if let Some(b) = self.bars {
            for q in b.buys(p) {
                let of = format!(
                    "\u{2300}{} {}, {}",
                    q.d_mm,
                    b.grade(q.ties),
                    metres(q.stock_mm)
                );
                let what = if q.ties { "stirrup_bars" } else { "bars" };
                put(
                    what,
                    of,
                    "pieces",
                    Cell::whole(q.cut),
                    Cell::whole(q.order()),
                );
            }
        }
        for c in self.bars.map(|b| b.chairs(p)).unwrap_or_default() {
            let of = format!("{}, {}", c.sizes(), metres(c.length_mm));
            put("chairs", of, "pieces", Cell::whole(c.n), Cell::None);
        }
        // Walls that are of the same and as thick, whatever type they are of.
        let mut walls: Vec<(&str, String, i64, f64)> = Vec::new();
        for c in covered_walls(p) {
            let what = match c.of {
                None => "wall",
                Some(LayerOf::Insulation) => "insulation",
                _ => "facing",
            };
            let of = c
                .material
                .and_then(|id| p.lib.materials.iter().find(|m| &m.id == id));
            let of = of.map(|m| m.grade.clone()).unwrap_or_default();
            let net = c.gross_m2 - c.open_m2;
            match walls
                .iter_mut()
                .find(|w| w.0 == what && w.1 == of && w.2 == c.mm)
            {
                Some(w) => w.3 += net,
                None => walls.push((what, of, c.mm, net)),
            }
        }
        for (what, of, mm, m2) in walls {
            let size = format!("{of}, {mm} {}", unit("mm"));
            put(what, size, "m2", Cell::Real(m2, Unit::M2), Cell::None);
        }
        let mut openings: Vec<(&str, String, i64)> = Vec::new();
        for q in openings_of(p) {
            let what = house::opening_key(q.kind);
            let name = q.ty.map(|t| t.name.clone());
            let name = name.unwrap_or_else(|| format!("{}\u{d7}{}", q.mm[0], q.mm[1]));
            match openings.iter_mut().find(|o| o.0 == what && o.1 == name) {
                Some(o) => o.2 += q.n as i64,
                None => openings.push((what, name, q.n as i64)),
            }
        }
        openings.sort_by_key(|o| o.0 == "window");
        for (what, name, n) in openings {
            put(what, name, "pieces", Cell::Whole(n), Cell::Whole(n));
        }
        // What may lie on a roof depends on its slope; a flat one has none to speak of.
        let slopes: Vec<_> = p.arch.roofs.iter().flat_map(slopes_of).collect();
        let mut steep: Vec<String> = Vec::new();
        for s in slopes.iter().filter(|s| s.degrees() >= 0.5) {
            let of = num(s.degrees()) + "\u{b0}";
            if !steep.contains(&of) {
                steep.push(of);
            }
        }
        let roof: f64 = slopes.iter().map(|s| s.area_mm2()).sum();
        if roof > 0.0 {
            let m2 = Cell::Real(roof / M2, Unit::M2);
            put("roof", steep.join(", "), "m2", m2, Cell::None);
        }
        // What is alike on the terraces together, in the order it is laid.
        let mut decks: Vec<(String, &str, f64)> = Vec::new();
        for l in decks::laid(p) {
            let even = l.mm.filter(|[a, b]| a == b && l.m3.is_none_or(|_| l.sheet));
            let name = match even {
                // The insulation of a parapet says how thick it is by itself.
                Some([mm, _]) if !l.name.contains(&mm.to_string()) => {
                    format!("{}, {mm} {}", l.name, unit("mm"))
                }
                _ => l.name,
            };
            let of = [
                ("m3", l.m3.filter(|_| !l.sheet)),
                ("m2", l.m2),
                ("m", l.m),
                ("pieces", l.n.map(|n| n as f64)),
            ];
            let Some((unit, v)) = of.into_iter().find_map(|(u, v)| Some((u, v?))) else {
                continue;
            };
            match decks.iter_mut().find(|d| d.0 == name && d.1 == unit) {
                Some(d) => d.2 += v,
                None => decks.push((name, unit, v)),
            }
        }
        for (name, unit, v) in decks {
            let (net, order) = match unit {
                "m3" => (Cell::Real(v, Unit::M3), Cell::None),
                "m2" => (Cell::Real(v, Unit::M2), Cell::None),
                "m" => (Cell::Real(v, Unit::M), Cell::None),
                _ => (Cell::Whole(v as i64), Cell::Whole(v as i64)),
            };
            put("terrace", name, unit, net, order);
        }
        t
    }

    /// The numbers to say first, and those a release is checked by: of the concrete none before
    /// there is a foundation.
    pub fn summary(&self) -> Value {
        let real = |v: f64, u: Unit| Cell::Real(v, u).json();
        let concrete = self.concretes().into_iter().map(|(of, m3, order)| {
            json!({
                "class": of.map(|m| m.norm_class.as_str()),
                "grade": of.map(|m| m.grade.as_str()),
                "m3": real(m3, Unit::M3),
                "order_m3": real(order, Unit::OrderM3),
            })
        });
        let bodies = || self.cast.bodies.iter().filter(|b| b.sort.poured());
        let forms: f64 = bodies().map(|b| b.under_mm2 + b.beside_mm2).sum();
        let areas = storeys(self.project).into_iter().map(|s| {
            json!({
                "level": s.level.id,
                "gfa_m2": real(s.outside_m2, Unit::M2),
                "nufa_m2": real(s.rooms_m2(), Unit::M2),
            })
        });
        let mut out = json!({"areas": areas.collect::<Vec<_>>()});
        if !self.no_foundation() {
            out["concrete"] = concrete.collect();
            out["concrete_m3"] = real(self.cast.mm3() / M3, Unit::M3);
            out["formwork_m2"] = real(forms / M2, Unit::M2);
        }
        if let Some(b) = self.bars {
            let of = b.metres().into_iter().map(|((class, d), m)| {
                json!({
                    "class": class,
                    "d_mm": d,
                    "kg": real(m * steel::kg_m(d), Unit::Kg),
                })
            });
            out["steel"] = of.collect();
            out["steel_kg"] = real(b.kg(), Unit::Kg);
        }
        out
    }

    /// The bars to tie before each pour, by the numbers of [`frame::pours`]: position and how
    /// many.
    pub fn before(&self) -> Vec<Vec<[u32; 2]>> {
        let of = self.bars.map(|b| b.before(&self.cast)).unwrap_or_default();
        let all = stages(self.project, &self.cast).into_iter();
        all.map(|s| {
            let own = of.get(&s.pour).into_iter().flatten();
            own.map(|(pos, n)| [*pos, *n]).collect()
        })
        .collect()
    }

    /// What follows from the rest by the numbers of the owner.
    pub fn derived(&self) -> Vec<more::Derived> {
        more::derived(self, &self.said)
    }

    /// The quantities of every element of the model, by the names IFC has for them; those of a layer
    /// in front of a wall are under `wal-1/1`.
    pub fn measures(&self) -> BTreeMap<String, Vec<Measure>> {
        measures(self)
    }
}

fn measures(b: &Bill) -> BTreeMap<String, Vec<Measure>> {
    let p = b.project;
    let mut net: BTreeMap<&str, f64> = BTreeMap::new();
    for q in b.cast.bodies.iter().filter(|b| b.sort.poured()) {
        *net.entry(q.part.as_str()).or_default() += q.mm3 / M3;
    }
    let mut out: BTreeMap<String, Vec<Measure>> = BTreeMap::new();
    let mut put = |id: &str, all: &[(&'static str, f64, Unit)]| {
        let all = all.iter().map(|(name, value, unit)| Measure {
            name,
            value: *value,
            unit: *unit,
        });
        out.insert(id.to_string(), all.collect());
    };
    let m = |v: i64| v as f64 / 1000.0;
    let of = |id: &str| net.get(id).copied().unwrap_or(0.0);
    let section = |id: &sikkatu_model::SecId| {
        let s = p.lib.sections.iter().find(|s| &s.id == id);
        s.map_or([0.0; 2], |s| [m(s.b_mm.0), m(s.h_mm.0)])
    };
    let node = |n: &sikkatu_model::Node| {
        let at = |id| {
            p.grid
                .iter()
                .find(|g| &g.id == id)
                .map_or(0, |g| g.pos_mm.0)
        };
        [at(&n.x), at(&n.y)]
    };
    let long = |a: &sikkatu_model::Node, b: &sikkatu_model::Node| {
        let (a, b) = (node(a), node(b));
        m((a[0] - b[0]).abs() + (a[1] - b[1]).abs())
    };
    let st = &p.structure;
    for c in &st.columns {
        let ([w, h], l) = (section(&c.section), m(c.top_z_mm.0 - c.bottom_z_mm.0));
        let all = [
            ("Length", l, Unit::M),
            ("CrossSectionArea", w * h, Unit::M2),
            ("OuterSurfaceArea", 2.0 * (w + h) * l, Unit::M2),
            ("GrossVolume", w * h * l, Unit::M3),
            ("NetVolume", of(c.id.as_str()), Unit::M3),
        ];
        put(c.id.as_str(), &all);
    }
    for q in &st.beams {
        let ([w, h], l) = (section(&q.section), long(&q.a, &q.b));
        let all = [
            ("Length", l, Unit::M),
            ("CrossSectionArea", w * h, Unit::M2),
            ("OuterSurfaceArea", 2.0 * (w + h) * l, Unit::M2),
            ("GrossVolume", w * h * l, Unit::M3),
            ("NetVolume", of(q.id.as_str()), Unit::M3),
        ];
        put(q.id.as_str(), &all);
    }
    let slab = |area: f64, open: f64, t: f64, id: &str| {
        [
            ("Width", t, Unit::M),
            ("GrossArea", area, Unit::M2),
            ("NetArea", area - open, Unit::M2),
            ("GrossVolume", area * t, Unit::M3),
            ("NetVolume", of(id), Unit::M3),
        ]
    };
    for s in &st.slabs {
        let area = frame::area_m2(&s.contour);
        let wells = p.arch.stairs.iter().filter(|t| s.holes.contains(&t.id));
        let wells: Vec<_> = wells.map(|t| t.rect.clone()).collect();
        let rest = sikkatu_model::extent::slab_parts(&s.contour, &wells);
        let ring = |r: &[(i64, i64)]| {
            let points = r.iter().map(|(x, y)| sikkatu_geom::Pt::new(*x, *y));
            sikkatu_geom::Poly::new(points.collect()).area() as f64 / M2
        };
        let left: f64 = rest
            .iter()
            .map(|(o, h)| ring(o) - h.iter().map(|h| ring(h)).sum::<f64>())
            .sum();
        put(
            s.id.as_str(),
            &slab(area, area - left, m(s.thickness_mm.0), s.id.as_str()),
        );
    }
    // The floor on the ground is an element of the file, not of the model (PR 5.6).
    if let Some(f) = sikkatu_model::extent::ground_floor(p, b.ground_mm()) {
        let ring = |r: &[(i64, i64)]| {
            let points = r.iter().map(|(x, y)| sikkatu_geom::Pt::new(*x, *y));
            sikkatu_geom::Poly::new(points.collect()).area() as f64 / M2
        };
        let parts = f.parts.iter();
        let area: f64 = parts
            .map(|(o, h, _)| ring(o) - h.iter().map(|h| ring(h)).sum::<f64>())
            .sum();
        let id = f.level.as_str();
        put(
            &format!("{id}/ground"),
            &slab(area, 0.0, m(b.ground_mm()), id),
        );
    }
    for f in &st.footings {
        let id = f.id.as_str();
        if let (Some(a), Some(b), Some(s)) = (&f.a, &f.b, &f.section) {
            let ([w, h], l) = (section(s), long(a, b));
            let all = [
                ("Length", l, Unit::M),
                ("Width", w, Unit::M),
                ("Height", h, Unit::M),
                ("CrossSectionArea", w * h, Unit::M2),
                ("GrossVolume", w * h * l, Unit::M3),
                ("NetVolume", of(id), Unit::M3),
            ];
            put(id, &all);
        } else if let (Some(c), Some(t)) = (&f.contour, f.thickness_mm) {
            let (area, t) = (frame::area_m2(c), m(t.0));
            if f.kind == sikkatu_model::FootingKind::Raft {
                put(id, &slab(area, 0.0, t, id));
                continue;
            }
            let side = |k: usize| {
                let of = c.iter().map(|q| [q.0 .0, q.1 .0][k]);
                m(of.clone().max().unwrap_or(0) - of.min().unwrap_or(0))
            };
            let (a, b) = (side(0), side(1));
            let all = [
                ("Length", a.max(b), Unit::M),
                ("Width", a.min(b), Unit::M),
                ("Height", t, Unit::M),
                ("GrossVolume", area * t, Unit::M3),
                ("NetVolume", of(id), Unit::M3),
            ];
            put(id, &all);
        }
    }
    for q in &st.piles {
        let ([w, h], l) = (section(&q.section), m(q.length_mm.0));
        let all = [
            ("Length", l, Unit::M),
            ("CrossSectionArea", w * h, Unit::M2),
            ("OuterSurfaceArea", 2.0 * (w + h) * l, Unit::M2),
            ("GrossVolume", w * h * l, Unit::M3),
            ("NetVolume", w * h * l, Unit::M3),
        ];
        put(q.id.as_str(), &all);
    }
    for w in &p.arch.walls {
        let Some(ty) = sikkatu_model::facade::type_of(p, w) else {
            continue;
        };
        let [all, open] = house::side(p, w).map(|v| v / M2);
        let high = cast::parapet_mm(p, w).unwrap_or(w.most_height().0);
        let t = m(ty.thickness_mm.0);
        let all = [
            ("Length", w.length() / 1000.0, Unit::M),
            ("Width", t, Unit::M),
            ("Height", m(high), Unit::M),
            ("GrossSideArea", all, Unit::M2),
            ("NetSideArea", all - open, Unit::M2),
            ("GrossVolume", all * t, Unit::M3),
            ("NetVolume", (all - open) * t, Unit::M3),
        ];
        put(w.id.as_str(), &all);
    }
    for s in skins(p) {
        let holes = s.holes.iter().map(|h| (h[1] - h[0]) * (h[3] - h[2]));
        let (net, open) = (s.area() / M2, holes.sum::<f64>() / M2);
        let all = [
            ("Width", m(s.layer.thickness_mm.0), Unit::M),
            ("GrossArea", net + open, Unit::M2),
            ("NetArea", net, Unit::M2),
        ];
        put(&format!("{}/{}", s.wall.id, s.at + 1), &all);
    }
    for o in &p.arch.openings {
        let (w, h) = (m(o.width_mm.0), m(o.head_mm.0 - o.sill_mm.0));
        let all = [
            ("Width", w, Unit::M),
            ("Height", h, Unit::M),
            ("Perimeter", 2.0 * (w + h), Unit::M),
            ("Area", w * h, Unit::M2),
        ];
        put(o.id.as_str(), &all);
    }
    for r in &p.arch.roofs {
        let of = measure(&slopes_of(r));
        let all = [
            ("GrossArea", of.area_mm2 / M2, Unit::M2),
            ("NetArea", of.area_mm2 / M2, Unit::M2),
            ("ProjectedArea", of.plan_mm2 / M2, Unit::M2),
        ];
        put(r.id.as_str(), &all);
    }
    for s in &p.arch.stairs {
        put(s.id.as_str(), &[("NetVolume", of(s.id.as_str()), Unit::M3)]);
    }
    for s in storeys(p) {
        let all = [
            ("GrossHeight", m(s.level.height_mm.0), Unit::M),
            ("GrossFloorArea", s.outside_m2, Unit::M2),
            ("NetFloorArea", s.rooms_m2(), Unit::M2),
        ];
        put(s.level.id.as_str(), &all);
    }
    out
}

/// Every key a schedule may show as a word, by its kind: for the texts to have them all.
pub fn all_words(tables: &[Table]) -> BTreeSet<(&'static str, String)> {
    let rows = tables.iter().flat_map(|t| t.rows.iter().chain(&t.sums));
    let cells = rows.flatten().filter_map(|c| match c {
        Cell::Word(kind, key) => Some((*kind, key.clone())),
        _ => None,
    });
    cells.collect()
}
