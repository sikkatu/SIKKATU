// SPDX-License-Identifier: AGPL-3.0-or-later
//! What follows from the quantities of a house by numbers nobody but the owner knows: how far
//! round a pit is dug, how many blocks go into a square metre. The steps are formulas of
//! `data/quantity_rules.json`, each may take what the ones before it gave; the numbers are those
//! of the owner (`inputs/local/<country>-quantities.json`), with where each is from. A step whose
//! numbers are not all there is left out and named, so that an unfinished house has a bill too.
//! There are no numbers of our own.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use sikkatu_model::roof::{measure, slopes_of};
use sikkatu_model::{FootingKind, MaterialKind};

use super::cast::Sort;
use super::formula::{names, value, Wrong};
use super::frame::{M2, M3};
use super::house::{covered_walls, storeys};
use super::rules::{ground_z_mm, rules};
use super::table::{Cell, Table, Unit};
use super::Bill;

/// A number of the owner.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Said {
    pub v: f64,
    pub source: String,
}

/// The file of the owner.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Own {
    #[serde(default)]
    #[allow(dead_code)]
    note: String,
    pub values: BTreeMap<String, Said>,
}

/// A step that follows from others.
#[derive(Clone, Debug, PartialEq)]
pub struct Derived {
    pub name: String,
    pub unit: String,
    pub formula: String,
    /// Whose numbers it takes.
    pub sources: Vec<String>,
    /// What it comes to with what it was reckoned of, or the names of the numbers nobody has given:
    /// its own, and those of the steps it goes on from.
    pub value: Result<(f64, BTreeMap<String, f64>), BTreeSet<String>>,
}

/// What of a house the formulas may name.
fn known(b: &Bill) -> BTreeMap<String, f64> {
    let p = b.project;
    let ground = p
        .site
        .ground_z_mm
        .as_ref()
        .map_or(ground_z_mm(), |z| z.value.0) as f64;
    let mut out: BTreeMap<String, f64> = BTreeMap::new();
    let mut put = |name: &str, v: f64| {
        out.insert(name.to_string(), v);
    };
    let bodies = || b.cast.bodies.iter().filter(|b| b.sort.poured());
    let base = |s: Sort| matches!(s, Sort::Cap | Sort::Raft | Sort::GradeBeam);
    let on = |f: &dyn Fn(Sort) -> bool| -> f64 {
        let own = bodies().filter(|b| f(b.sort));
        own.map(|b| b.ground_mm2).sum::<f64>() / M2
    };
    put("foundation_ground_m2", on(&base));
    put("ground_m2", on(&|s| s == Sort::Ground));
    put("concrete_m3", b.cast.mm3() / M3);
    let forms: f64 = bodies().map(|b| b.under_mm2 + b.beside_mm2).sum();
    put("forms_m2", forms / M2);
    put("buried_m3", b.cast.mm3_under(ground, base) / M3);
    let st = &p.structure;
    let plates = st
        .footings
        .iter()
        .filter(|f| f.kind != FootingKind::GradeBeam);
    let (mut n, mut area, mut round, mut deep) = (0.0, 0.0, 0.0, 0.0f64);
    for f in plates {
        if let (Some(c), Some(h)) = (&f.contour, f.thickness_mm) {
            n += 1.0;
            area += super::frame::area_m2(c);
            round += sikkatu_model::units::poly(c)
                .sides()
                .map(|(a, b)| ((b.x - a.x).abs() + (b.y - a.y).abs()) as f64 / 1000.0)
                .sum::<f64>();
            deep = deep.max((ground - (f.top_z_mm.0 - h.0) as f64) / 1000.0);
        }
    }
    put("caps_n", n);
    put("caps_m2", area);
    put("caps_perimeter_m", round);
    put("caps_deep_m", deep);
    let (mut long, mut wide, mut low) = (0.0, 0.0f64, 0.0f64);
    for f in st
        .footings
        .iter()
        .filter(|f| f.kind == FootingKind::GradeBeam)
    {
        let s = f.section.as_ref();
        let s = s.and_then(|id| p.lib.sections.iter().find(|s| &s.id == id));
        if let Some(s) = s {
            let (w, h) = (s.b_mm.0 as f64 / 1000.0, s.h_mm.0 as f64 / 1000.0);
            let own = bodies().filter(|b| b.part == f.id.as_str());
            long += own.map(|b| b.mm3).sum::<f64>() / M3 / (w * h);
            wide = wide.max(w);
            low = low.max((ground - (f.top_z_mm.0 - s.h_mm.0) as f64) / 1000.0);
        }
    }
    put("grade_m", long);
    put("grade_wide_m", wide);
    put("grade_deep_m", low);
    let masonry = covered_walls(p).into_iter().filter(|c| {
        let of = c
            .material
            .and_then(|id| p.lib.materials.iter().find(|m| &m.id == id));
        c.of.is_none() && of.is_some_and(|m| m.kind == MaterialKind::Masonry)
    });
    put("masonry_m2", masonry.map(|c| c.gross_m2 - c.open_m2).sum());
    let roof: f64 = p
        .arch
        .roofs
        .iter()
        .map(|r| measure(&slopes_of(r)).area_mm2)
        .sum();
    put("roof_m2", roof / M2);
    let floors = storeys(p);
    put("gfa_m2", floors.iter().map(|s| s.outside_m2).sum());
    put("nufa_m2", floors.iter().map(|s| s.rooms_m2()).sum());
    if let Some(bars) = b.bars {
        put("steel_kg", bars.kg());
    }
    out
}

/// The names of the numbers only the owner can give, for a file of his to be told what it may say.
pub fn asked() -> BTreeSet<String> {
    let steps = &rules().steps;
    let own: BTreeSet<&str> = steps.iter().map(|s| s.name.as_str()).collect();
    let all = steps
        .iter()
        .flat_map(|s| names(&s.formula).unwrap_or_default());
    all.filter(|n| !own.contains(n.as_str()) && !KNOWN.contains(&n.as_str()))
        .collect()
}

/// The names of [`known`].
pub const KNOWN: [&str; 17] = [
    "buried_m3",
    "caps_deep_m",
    "caps_m2",
    "caps_n",
    "caps_perimeter_m",
    "concrete_m3",
    "forms_m2",
    "foundation_ground_m2",
    "gfa_m2",
    "grade_deep_m",
    "grade_m",
    "grade_wide_m",
    "ground_m2",
    "masonry_m2",
    "nufa_m2",
    "roof_m2",
    "steel_kg",
];

/// The steps one after another.
pub fn derived(b: &Bill, said: &BTreeMap<String, Said>) -> Vec<Derived> {
    let mut all = known(b);
    all.extend(said.iter().map(|(k, s)| (k.clone(), s.v)));
    let mut out = Vec::new();
    let mut missing: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    for s in &rules().steps {
        let found = match value(&s.formula, &all) {
            Ok(v) => {
                let names = names(&s.formula).unwrap_or_default().into_iter();
                let of = names.filter_map(|n| Some((n.clone(), *all.get(&n)?)));
                let of: BTreeMap<String, f64> = of.collect();
                all.insert(s.name.clone(), v);
                Ok((v, of))
            }
            Err(Wrong::Unknown(names)) => {
                let of = |n: String| missing.get(n.as_str()).cloned().unwrap_or([n].into());
                let of: BTreeSet<String> = names.into_iter().flat_map(of).collect();
                missing.insert(&s.name, of.clone());
                Err(of)
            }
            Err(_) => continue,
        };
        let own = names(&s.formula).unwrap_or_default().into_iter();
        let own = own.filter_map(|n| Some(format!("{n}: {}", said.get(&n)?.source)));
        out.push(Derived {
            name: s.name.clone(),
            unit: s.unit.clone(),
            formula: s.formula.clone(),
            sources: own.collect(),
            value: found,
        });
    }
    out
}

/// `more`: the steps that have a value, each with how it came about.
pub fn table(all: &[Derived]) -> Table {
    let mut t = Table::new(
        "more",
        &["step", "amount", "unit", "formula", "inputs", "source"],
    );
    for d in all {
        let Ok((v, of)) = &d.value else { continue };
        let of: Vec<String> = of
            .iter()
            .map(|(k, v)| format!("{k} = {}", Unit::M3.round(*v)))
            .collect();
        let unit = match d.unit.as_str() {
            "m2" => Unit::M2,
            "kg" => Unit::Kg,
            _ => Unit::M3,
        };
        let v = match d.unit.as_str() {
            "pieces" => Cell::whole(v.ceil() as i64),
            _ => Cell::Real(*v, unit),
        };
        t.put(vec![
            Cell::word("steps", &d.name),
            v,
            Cell::word("units", &d.unit),
            Cell::text(&d.formula),
            Cell::text(of.join("; ")),
            Cell::text(d.sources.join("; ")),
        ]);
    }
    t
}
