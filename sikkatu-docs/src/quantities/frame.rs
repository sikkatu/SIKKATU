// SPDX-License-Identifier: AGPL-3.0-or-later
//! The concrete and the shuttering of a house by its marks and by what is poured in one go.

use std::collections::{BTreeMap, BTreeSet};

use sikkatu_model::design::Design;
use sikkatu_model::facade::type_of;
use sikkatu_model::units::poly;
use sikkatu_model::{cmp_ids, Material, Project, SecId};

use super::cast::{parapet_mm, Body, Cast, Lift, Pour, Sort};
use super::rules::rules;
use super::table::{Cell, Table, Unit};
use super::words::mark;

pub const M3: f64 = 1e9;
pub const M2: f64 = 1e6;

/// Parts of the frame that are built alike: columns, lines of beams, floors, caps.
#[derive(Clone, Debug)]
pub struct Kind {
    pub sort: Sort,
    /// The number of its mark in the design; none before there is one.
    pub mark: Option<u32>,
    /// The elements of each of them.
    pub all: Vec<Vec<String>>,
}

impl Kind {
    /// The mark as a drawing has it.
    pub fn name(&self) -> Cell {
        match self.mark {
            Some(n) => Cell::text(mark(self.sort.key(), n)),
            None => Cell::None,
        }
    }

    pub fn ids(&self) -> impl Iterator<Item = &str> {
        self.all.iter().flatten().map(String::as_str)
    }
}

impl Sort {
    /// Its key in the texts and in the files.
    pub fn key(self) -> &'static str {
        match self {
            Sort::Pile => "pile",
            Sort::Wall => "wall",
            Sort::Column => "column",
            Sort::Cap => "cap",
            Sort::Raft => "raft",
            Sort::GradeBeam => "grade_beam",
            Sort::Beam => "beam",
            Sort::Slab => "slab",
            Sort::Parapet => "parapet",
            Sort::Stair => "stair",
            Sort::Ground => "ground",
        }
    }
}

/// The sorts of parts in the order they are poured.
const SORTS: [Sort; 9] = [
    Sort::Cap,
    Sort::Raft,
    Sort::GradeBeam,
    Sort::Ground,
    Sort::Column,
    Sort::Beam,
    Sort::Slab,
    Sort::Parapet,
    Sort::Stair,
];

/// The parts of the frame by their marks: those of the design, and before there is one those of
/// one sort, section, concrete and volume together; the parapets of one section however long they
/// are.
pub fn kinds(p: &Project, cast: &Cast, design: Option<&Design>) -> Vec<Kind> {
    let mut out: Vec<Kind> = Vec::new();
    let mut put = |sort: Sort, mark: u32, ids: Vec<String>| {
        let same = |k: &&mut Kind| k.sort == sort && k.mark == Some(mark);
        match out.iter_mut().find(same) {
            Some(k) => k.all.push(ids),
            None => out.push(Kind {
                sort,
                mark: Some(mark),
                all: vec![ids],
            }),
        }
    };
    if let Some(d) = design {
        for c in &d.caps {
            put(Sort::Cap, c.mark, vec![c.id.to_string()]);
        }
        for l in &d.lines {
            let ids: Vec<String> = l.spans.iter().map(|s| s.id.clone()).collect();
            let grade = ids.iter().any(|id| id.starts_with("ftg"));
            let sort = if grade { Sort::GradeBeam } else { Sort::Beam };
            put(sort, l.mark, ids);
        }
        for c in &d.columns {
            put(Sort::Column, c.mark, vec![c.id.to_string()]);
        }
        for q in &d.plates {
            let sort = if q.raft { Sort::Raft } else { Sort::Slab };
            put(sort, q.mark, q.slabs.iter().map(|s| s.id.clone()).collect());
        }
        for f in &d.flights {
            put(Sort::Stair, f.mark, vec![f.id.to_string()]);
        }
        for w in &d.parapets {
            put(Sort::Parapet, w.mark, vec![w.id.to_string()]);
        }
        // There is one floor on the ground, and it has bars too.
        let ground = cast.bodies.iter().find(|b| b.sort == Sort::Ground);
        if let Some(b) = ground.filter(|_| d.ground.is_some()) {
            put(Sort::Ground, 1, vec![b.part.clone()]);
        }
    }
    // What the design does not speak of, and all of a house without one.
    let named: BTreeSet<String> = out.iter().flat_map(|k| k.ids().map(String::from)).collect();
    let mut alike: BTreeMap<(Sort, String, String, i64), Vec<Vec<String>>> = BTreeMap::new();
    let parts = cast.bodies.iter();
    let parts = parts.filter(|b| b.sort.poured() && !named.contains(&b.part));
    let mut parts: Vec<(Sort, &str)> = parts.map(|b| (b.sort, b.part.as_str())).collect();
    parts.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| cmp_ids(a.1, b.1)));
    parts.dedup();
    for (sort, part) in parts {
        let own = || cast.bodies.iter().filter(|b| b.part == part);
        let of = own().find_map(|b| b.material.as_ref());
        let of = of.map(ToString::to_string).unwrap_or_default();
        let litres = match sort {
            Sort::Parapet => 0,
            _ => (own().map(|b| b.mm3).sum::<f64>() / 1e6).round() as i64,
        };
        let key = (sort, section_of(p, sort, part), of, litres);
        alike.entry(key).or_default().push(vec![part.to_string()]);
    }
    out.extend(alike.into_iter().map(|((sort, ..), all)| Kind {
        sort,
        mark: None,
        all,
    }));
    let at = |s: Sort| SORTS.iter().position(|q| *q == s);
    out.sort_by_key(|k| (at(k.sort), k.mark.is_none(), k.mark));
    out
}

fn section(p: &Project, id: &SecId) -> Option<[i64; 2]> {
    let s = p.lib.sections.iter().find(|s| &s.id == id)?;
    Some([s.b_mm.0, s.h_mm.0])
}

fn by(sizes: &[i64]) -> String {
    let all: Vec<String> = sizes.iter().map(i64::to_string).collect();
    all.join("\u{d7}")
}

/// The section of a part, mm: of a cap its sides and its height, of a slab how thick it is, of a
/// parapet how thick and how high.
pub fn section_of(p: &Project, sort: Sort, part: &str) -> String {
    let st = &p.structure;
    let of = |id: Option<&SecId>| id.and_then(|id| section(p, id)).map(|s| by(&s));
    let footing = || st.footings.iter().find(|f| f.id.as_str() == part);
    let text = match sort {
        Sort::Column => of(st
            .columns
            .iter()
            .find(|c| c.id.as_str() == part)
            .map(|c| &c.section)),
        Sort::Beam => of(st
            .beams
            .iter()
            .find(|b| b.id.as_str() == part)
            .map(|b| &b.section)),
        Sort::GradeBeam => of(footing().and_then(|f| f.section.as_ref())),
        Sort::Pile => of(st
            .piles
            .iter()
            .find(|q| q.id.as_str() == part)
            .map(|q| &q.section)),
        Sort::Slab => {
            let s = st.slabs.iter().find(|s| s.id.as_str() == part);
            s.map(|s| s.thickness_mm.0.to_string())
        }
        Sort::Raft => footing()
            .and_then(|f| f.thickness_mm)
            .map(|h| h.0.to_string()),
        Sort::Cap => footing().and_then(|f| {
            let (c, h) = (f.contour.as_ref()?, f.thickness_mm?);
            let long = |k: usize| {
                let of = c.iter().map(|q| [q.0 .0, q.1 .0][k]);
                Some(of.clone().max()? - of.min()?)
            };
            let (a, b) = (long(0)?, long(1)?);
            Some(by(&[a.max(b), a.min(b), h.0]))
        }),
        Sort::Parapet => p
            .arch
            .walls
            .iter()
            .find(|w| w.id.as_str() == part)
            .and_then(|w| Some(by(&[type_of(p, w)?.thickness_mm.0, parapet_mm(p, w)?]))),
        _ => None,
    };
    text.unwrap_or_default()
}

/// The grade of a concrete as the shops of the country know it, and its class.
pub fn grades(of: Option<&Material>) -> [Cell; 2] {
    of.map_or([Cell::None, Cell::None], |m| {
        [Cell::text(&m.grade), Cell::text(&m.norm_class)]
    })
}

pub fn material<'p>(p: &'p Project, b: &Body) -> Option<&'p Material> {
    let id = b.material.as_ref()?;
    p.lib.materials.iter().find(|m| &m.id == id)
}

/// The bodies of a kind of parts.
fn of<'c>(cast: &'c Cast, k: &'c Kind) -> impl Iterator<Item = &'c Body> {
    let ids: BTreeSet<&str> = k.ids().collect();
    cast.bodies
        .iter()
        .filter(move |b| b.sort == k.sort && ids.contains(b.part.as_str()))
}

/// How much concrete the parts of a kind take together, m3.
pub fn volume(cast: &Cast, k: &Kind) -> f64 {
    of(cast, k).map(|b| b.mm3).sum::<f64>() / M3
}

/// `concrete`: every part by its mark, then what there is of each concrete and in each storey.
pub fn concrete(p: &Project, cast: &Cast, kinds: &[Kind], ground_mm: f64) -> Table {
    let mut t = Table::new(
        "concrete",
        &[
            "mark",
            "kind",
            "grade",
            "class",
            "section",
            "count",
            "volume_each_m3",
            "volume_m3",
            "ids",
        ],
    );
    for k in kinds {
        let m3 = volume(cast, k);
        let one = of(cast, k).find_map(|b| material(p, b));
        let [grade, class] = grades(one);
        let sections: BTreeSet<String> = k.ids().map(|id| section_of(p, k.sort, id)).collect();
        let mut sections: Vec<String> = sections.into_iter().filter(|s| !s.is_empty()).collect();
        if k.sort == Sort::Ground {
            sections.push(format!("{ground_mm}"));
        }
        let ids: Vec<&str> = k.ids().collect();
        t.put(vec![
            k.name(),
            Cell::word("sorts", k.sort.key()),
            grade,
            class,
            Cell::text(sections.join(", ")),
            Cell::whole(k.all.len()),
            match (k.sort, k.mark) {
                (Sort::Parapet, None) => Cell::None,
                _ => Cell::Real(m3 / k.all.len().max(1) as f64, Unit::M3),
            },
            Cell::Real(m3, Unit::M3),
            Cell::text(ids.join(" ")),
        ]);
    }
    let poured = || cast.bodies.iter().filter(|b| b.sort.poured());
    let mut by_grade: BTreeMap<(String, String), f64> = BTreeMap::new();
    for b in poured() {
        let of = material(p, b);
        let key = of.map(|m| (m.norm_class.clone(), m.grade.clone()));
        *by_grade.entry(key.unwrap_or_default()).or_default() += b.mm3 / M3;
    }
    for ((class, grade), m3) in &by_grade {
        let cells = [
            ("grade", Cell::text(grade)),
            ("class", Cell::text(class)),
            ("volume_m3", Cell::Real(*m3, Unit::M3)),
        ];
        t.sum(Cell::word("sums", "class"), &cells);
    }
    // By the storeys: what is poured to have the floor of the next one.
    let mut storeys: BTreeMap<usize, f64> = BTreeMap::new();
    let mut under = 0.0;
    for b in poured() {
        match b.pour {
            Pour::Storey(k, Lift::Columns) => *storeys.entry(k).or_default() += b.mm3 / M3,
            Pour::Storey(k, Lift::Deck) if k > 0 => {
                *storeys.entry(k - 1).or_default() += b.mm3 / M3;
            }
            _ => under += b.mm3 / M3,
        }
    }
    let cells = [("volume_m3", Cell::Real(under, Unit::M3))];
    t.sum(Cell::word("sums", "foundation"), &cells);
    for (k, m3) in &storeys {
        let cells = [
            ("kind", Cell::text(storey(p, *k))),
            ("volume_m3", Cell::Real(*m3, Unit::M3)),
        ];
        t.sum(Cell::word("sums", "storey"), &cells);
    }
    let all = Cell::Real(cast.mm3() / M3, Unit::M3);
    t.sum(Cell::word("sums", "all"), &[("volume_m3", all)]);
    t
}

/// The name of a storey by its number from the lowest, from none; over the last one there is no
/// other.
pub fn storey(p: &Project, k: usize) -> String {
    let mut all: Vec<_> = p.levels.iter().collect();
    all.sort_by_key(|l| l.elevation_mm.0);
    let of = all.get(k).or(all.last());
    of.map(|l| l.name.clone()).unwrap_or_default()
}

/// `formwork`: what has to be shuttered of every part.
pub fn formwork(cast: &Cast, kinds: &[Kind]) -> Table {
    let mut t = Table::new(
        "formwork",
        &[
            "mark",
            "kind",
            "count",
            "under_m2",
            "beside_m2",
            "area_m2",
            "rule",
        ],
    );
    for k in kinds {
        let sum = |f: &dyn Fn(&Body) -> f64| of(cast, k).map(f).sum::<f64>() / M2;
        let (under, beside) = (sum(&|b| b.under_mm2), sum(&|b| b.beside_mm2));
        t.put(vec![
            k.name(),
            Cell::word("sorts", k.sort.key()),
            Cell::whole(k.all.len()),
            Cell::Real(under, Unit::M2),
            Cell::Real(beside, Unit::M2),
            Cell::Real(under + beside, Unit::M2),
            Cell::word("rules", k.sort.key()),
        ]);
    }
    let total = |key: &str| Cell::Real(t.total(key), Unit::M2);
    let cells = ["under_m2", "beside_m2", "area_m2"].map(|k| (k, total(k)));
    t.sum(Cell::word("sums", "all"), &cells);
    t
}

/// What is poured in one go, by its number.
#[derive(Clone, Debug)]
pub struct Stage<'p> {
    pub pour: Pour,
    /// How much of each concrete, m3, the most first.
    pub concrete: Vec<(Option<&'p Material>, f64)>,
    pub forms_m2: f64,
    pub ground_m2: f64,
}

/// The pours of a house in their order.
pub fn stages<'p>(p: &'p Project, cast: &Cast) -> Vec<Stage<'p>> {
    let mut all: BTreeMap<Pour, Stage> = BTreeMap::new();
    for b in cast.bodies.iter().filter(|b| b.sort.poured()) {
        let s = all.entry(b.pour).or_insert_with(|| Stage {
            pour: b.pour,
            concrete: Vec::new(),
            forms_m2: 0.0,
            ground_m2: 0.0,
        });
        s.forms_m2 += (b.under_mm2 + b.beside_mm2) / M2;
        s.ground_m2 += b.ground_mm2 / M2;
        let of = material(p, b);
        let id = |m: Option<&Material>| m.map(|m| m.id.clone());
        match s.concrete.iter_mut().find(|c| id(c.0) == id(of)) {
            Some(c) => c.1 += b.mm3 / M3,
            None => s.concrete.push((of, b.mm3 / M3)),
        }
    }
    let mut all: Vec<Stage> = all.into_values().collect();
    for s in &mut all {
        s.concrete.sort_by(|a, b| b.1.total_cmp(&a.1));
    }
    all
}

/// How much to order for a pour: with what is lost, by the steps it is sold in, m3.
pub fn to_order(m3: f64) -> f64 {
    let r = &rules().concrete;
    ((m3 * (1.0 + r.loss_pct / 100.0) / r.step_m3) - 1e-9).ceil() * r.step_m3
}

/// What a pour is called, and the storey it is of.
pub fn pour_name(p: &Project, cast: &Cast, pour: Pour) -> [Cell; 2] {
    let last = p.levels.len();
    let raft = || cast.bodies.iter().any(|b| b.sort == Sort::Raft);
    let of = |b: &Body| b.sort == Sort::Parapet && b.pour == pour;
    let parapets = || cast.bodies.iter().any(of);
    let (key, level) = match pour {
        Pour::Before => ("piles", None),
        Pour::Foundation if raft() => ("raft", None),
        Pour::Foundation => ("caps", None),
        Pour::GradeBeams => ("grade_beams", None),
        Pour::Ground => ("ground", Some(0)),
        Pour::Storey(k, Lift::Deck) if k >= last => ("roof", None),
        Pour::Storey(k, Lift::Deck) if parapets() => ("floor_parapets", Some(k)),
        Pour::Storey(k, Lift::Deck) => ("floor", Some(k)),
        Pour::Storey(k, Lift::Columns) if k >= last => ("posts", None),
        Pour::Storey(k, Lift::Columns) => ("columns", Some(k)),
    };
    let level = level.map_or(Cell::None, |k| Cell::text(storey(p, k)));
    [Cell::word("pours", key), level]
}

/// `pours`: what is poured one after another, how much concrete to order for each, what has to be
/// shuttered, and how much steel must be tied before it.
pub fn pours(p: &Project, cast: &Cast, steel_kg: &BTreeMap<Pour, f64>) -> Table {
    let mut t = Table::new(
        "pours",
        &[
            "stage",
            "pour",
            "level",
            "grade",
            "class",
            "volume_m3",
            "order_m3",
            "forms_m2",
            "ground_m2",
            "steel_kg",
        ],
    );
    let mut order: f64 = 0.0;
    for (n, s) in stages(p, cast).iter().enumerate() {
        let [name, level] = pour_name(p, cast, s.pour);
        for (k, (of, m3)) in s.concrete.iter().enumerate() {
            let [grade, class] = grades(*of);
            let once = |v: f64, u: Unit| match k {
                0 if v > 0.0 => Cell::Real(v, u),
                _ => Cell::None,
            };
            order += to_order(*m3);
            let kg = steel_kg.get(&s.pour).copied().unwrap_or(0.0);
            t.put(vec![
                Cell::whole(n + 1),
                name.clone(),
                level.clone(),
                grade,
                class,
                Cell::Real(*m3, Unit::M3),
                Cell::Real(to_order(*m3), Unit::OrderM3),
                once(s.forms_m2, Unit::M2),
                once(s.ground_m2, Unit::M2),
                once(kg, Unit::Kg),
            ]);
        }
    }
    let mut cells = vec![
        ("volume_m3", Cell::Real(t.total("volume_m3"), Unit::M3)),
        ("order_m3", Cell::Real(order, Unit::OrderM3)),
        ("forms_m2", Cell::Real(t.total("forms_m2"), Unit::M2)),
        ("ground_m2", Cell::Real(t.total("ground_m2"), Unit::M2)),
    ];
    if !steel_kg.is_empty() {
        cells.push(("steel_kg", Cell::Real(t.total("steel_kg"), Unit::Kg)));
    }
    t.sum(Cell::word("sums", "all"), &cells);
    t
}

/// The area of a contour, m2.
pub fn area_m2(c: &[sikkatu_model::Xy]) -> f64 {
    poly(c).area() as f64 / M2
}
