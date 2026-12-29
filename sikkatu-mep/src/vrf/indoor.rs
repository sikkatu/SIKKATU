// SPDX-License-Identifier: AGPL-3.0-or-later
//! Which indoor units are strong enough for a room (PR 8.5): by the tables of their makers at the
//! air of that room, for all its heat and for what of it warms the air, with a reserve. A unit
//! that is far too strong is taken only where no other is: it cools the air fast, stops, and
//! leaves it damp.

use sikkatu_model::mep::UnitForm;
use sikkatu_vendor::kinds::Kind;
use sikkatu_vendor::pack::Pack;
use sikkatu_vendor::take::Record;

use super::outdoor::{number, size_of};
use super::rules::{idu_rules, InRoom};
use super::tables::{Inside, Table};

/// A model of an indoor unit.
#[derive(Clone, Debug, PartialEq)]
pub struct Unit {
    pub pack: String,
    pub model: String,
    /// What the papers call it: `duct_medium`, `wall`.
    pub kind: String,
    pub form: UnitForm,
    /// Its index of capacity.
    pub index: f64,
    /// Its width, its depth and its height.
    pub size_mm: [i64; 3],
    /// The same of the panel of a cassette, which is seen in the ceiling.
    pub panel_mm: Option<[i64; 3]>,
    /// At the highest speed of its fan, m³/h.
    pub airflow_m3h: f64,
    /// At the lowest speed and at the highest, dB(A).
    pub sound_db: Option<[f64; 2]>,
    /// The pipe that brings the liquid to it, mm.
    pub liquid_mm: Option<f64>,
    table: Table,
}

/// What a unit works in: the air of its room, the air outside, and how much that air presses.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Airs {
    pub inside: Inside,
    pub out_c: f64,
    pub pressure_pa: f64,
}

/// Heat to be taken out of a room, W.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Need {
    pub total_w: i64,
    pub sensible_w: i64,
}

/// So many units of one model for a room.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Strong<'a> {
    pub unit: &'a Unit,
    pub n: u32,
    /// What one of them takes out there, and of it what cools the air, W.
    pub gives_w: i64,
    pub gives_sensible_w: i64,
}

/// The two kinds of a cassette that blows four ways, and the width that parts them, mm.
const LARGE: &str = "cassette4";
const SMALL: &str = "cassette4_compact";
const SMALL_MM: i64 = 700;

/// The ends of a list of numbers.
fn ends(r: &Record, field: &str) -> Option<[f64; 2]> {
    let v = &r.get(field)?.v;
    let one = v.as_f64().into_iter();
    let all = v
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| x.as_f64());
    let all: Vec<f64> = one.chain(all).collect();
    let least = all.iter().copied().min_by(f64::total_cmp)?;
    Some([least, all.iter().copied().max_by(f64::total_cmp)?])
}

impl Unit {
    /// The units of `pack` that are for a dwelling and whose numbers are all there; where there is
    /// none, what is missing.
    pub fn all_of(pack: &Pack) -> Result<Vec<Unit>, Vec<String>> {
        if pack.kind != Kind::VrfIndoor {
            return Err(vec![pack.kind.to_string()]);
        }
        let tables = pack.records("cooling");
        let mut missing = Vec::new();
        let mut out = Vec::new();
        for r in pack.records("items") {
            let text = |field: &str| r.get(field).and_then(|v| v.v.as_str());
            let Some(model) = text("model") else {
                continue;
            };
            let at = |field: &str| format!("items/{model}/{field}");
            let Some(kind) = text("type") else {
                missing.push(at("type"));
                continue;
            };
            let Some(form) = idu_rules().form_of(kind) else {
                continue;
            };
            let kw = number(r, "cooling_kw");
            // A table is of a model, of an index or of a size.
            let own = |t: &&Record| {
                let same = |field: &str, own: Option<f64>| {
                    let v = number(t, field);
                    v.is_some_and(|v| own.is_some_and(|o| (v - o).abs() < 1e-6))
                };
                let of_model = t.get("model").and_then(|v| v.v.as_str()) == Some(model);
                of_model || same("index", number(r, "index")) || same("size_kw", kw)
            };
            let table = tables.iter().find(own).and_then(Table::of);
            let mut need = |field: &str, there: bool| {
                if !there {
                    missing.push(at(field));
                }
            };
            let (size, air) = (size_of(r, "size_mm"), ends(r, "airflow_m3h"));
            need("size_mm", size.is_some());
            need("airflow_m3h", air.is_some());
            need("cooling_kw", kw.is_some());
            if table.as_ref().is_none_or(|t| !t.tells_sensible()) {
                missing.push(format!("cooling/{model}"));
            }
            if let (Some(size_mm), Some(air), Some(kw), Some(table)) = (size, air, kw, table) {
                // A small cassette fits a tile of 600 by 600, whether its papers say so or not.
                let small = kind == LARGE && size_mm[0] <= SMALL_MM;
                out.push(Unit {
                    pack: pack.pack.clone(),
                    model: model.to_string(),
                    kind: if small { SMALL } else { kind }.to_string(),
                    form,
                    // Where the papers name no index, it is the capacity in hundreds of watts.
                    index: number(r, "index").unwrap_or(kw * 10.0),
                    size_mm,
                    panel_mm: size_of(r, "panel_mm"),
                    airflow_m3h: air[1],
                    sound_db: ends(r, "sound_db"),
                    liquid_mm: number(r, "liquid_mm"),
                    table,
                });
            }
        }
        match out.is_empty() && !missing.is_empty() {
            true => Err(missing),
            false => Ok(out),
        }
    }

    /// What it takes out of a room of such an air, W: all of it, and what of it cools the air.
    pub fn gives_w(&self, airs: &Airs) -> Option<[i64; 2]> {
        let (t, a) = (&self.table, airs);
        let total = t.total_kw(a.out_c, a.inside)?;
        let own = t.sensible_kw(a.out_c, a.inside, self.airflow_m3h, a.pressure_pa)?;
        Some([total, own].map(|kw| libm::round(kw * 1000.0) as i64))
    }
}

/// The units that take out what a room needs, alone or several of a kind, in the order they are
/// tried in: few before many, small before large, the kinds better for the room before others,
/// quiet before loud. `forms`: what they may look like.
pub fn strong<'a>(
    units: &'a [Unit],
    of: &InRoom,
    forms: &[UnitForm],
    need: Need,
    airs: &Airs,
) -> Vec<Strong<'a>> {
    let r = idu_rules();
    let with = |w: i64, n: u32| w as f64 * (1.0 + r.reserve_pct.value / 100.0) / f64::from(n);
    let mut out: Vec<(usize, Strong)> = Vec::new();
    for unit in units.iter().filter(|u| forms.contains(&u.form)) {
        let Some(rank) = of.kinds.iter().position(|k| *k == unit.kind) else {
            continue;
        };
        let Some([total, sensible]) = unit.gives_w(airs) else {
            continue;
        };
        let enough = |n: &u32| {
            total as f64 >= with(need.total_w, *n) && sensible as f64 >= with(need.sensible_w, *n)
        };
        if let Some(n) = (1..=r.units_max).find(enough) {
            let one = Strong {
                unit,
                n,
                gives_w: total,
                gives_sensible_w: sensible,
            };
            out.push((rank, one));
        }
    }
    let loud = |u: &Unit| u.sound_db.map_or(f64::INFINITY, |s| s[0]);
    out.sort_by(|(ra, a), (rb, b)| {
        let index = |s: &Strong| f64::from(s.n) * s.unit.index;
        a.n.cmp(&b.n)
            .then(index(a).total_cmp(&index(b)))
            .then(ra.cmp(rb))
            .then(loud(a.unit).total_cmp(&loud(b.unit)))
            .then_with(|| a.unit.model.cmp(&b.unit.model))
            .then_with(|| a.unit.pack.cmp(&b.unit.pack))
    });
    out.into_iter().map(|(_, s)| s).collect()
}

#[cfg(test)]
mod tests {
    use super::super::tables::tests::pack;
    use super::*;
    use sikkatu_model::RoomKind;

    /// 25 degrees and 55 per cent, 35 degrees outside, by the sea.
    fn usual() -> Airs {
        with(Inside::of(25.0, 55.0, 101_325.0))
    }

    fn with(inside: Inside) -> Airs {
        Airs {
            inside,
            out_c: 35.0,
            pressure_pa: 101_325.0,
        }
    }

    fn all() -> Vec<Unit> {
        ["t2", "g", "q4", "q4c"]
            .iter()
            .flat_map(|n| Unit::all_of(&pack(&format!("midea-mi2-{n}-vrf-indoor"))).unwrap())
            .collect()
    }

    fn first(kind: RoomKind, forms: &[UnitForm], total_w: i64, sensible_w: i64) -> (u32, String) {
        let units = all();
        let need = Need {
            total_w,
            sensible_w,
        };
        let s = strong(&units, idu_rules().room(kind), forms, need, &usual());
        (s[0].n, s[0].unit.model.clone())
    }

    /// Every unit of the four papers is read, with the numbers printed in them.
    #[test]
    fn the_papers_are_read() {
        let units = all();
        assert_eq!(units.len(), 32);
        let of = |m: &str| units.iter().find(|u| u.model == m).unwrap();
        let duct = of("MI2-28T2DHN1");
        assert_eq!((duct.form, duct.index), (UnitForm::Duct, 28.0));
        assert_eq!(duct.size_mm, [780, 500, 210]);
        assert_eq!(duct.sound_db, Some([23.0, 32.0]));
        // The example of the maker: 2.6 kW at 18 degrees by a wet bulb, of them 2.1 with 26 in
        // the room.
        let air = Inside { db: 26.0, wb: 18.0 };
        assert_eq!(duct.gives_w(&with(air)), Some([2600, 2100]));
        // In a cooler room it cools the air less.
        let cooler = Inside { db: 25.0, wb: 18.0 };
        let [total, sensible] = duct.gives_w(&with(cooler)).unwrap();
        assert_eq!(total, 2600);
        assert!((1800..2100).contains(&sensible), "{sensible}");
    }

    #[test]
    fn the_smallest_that_is_enough_for_both_is_taken() {
        use UnitForm::*;
        // The smallest gives 2.17 kW there and 1.31 of it cool the air: enough for a tenth over
        // the need.
        assert_eq!(first(RoomKind::Bedroom, &[Duct], 1800, 1150).0, 1);
        let small = first(RoomKind::Bedroom, &[Duct], 1800, 1150).1;
        assert_eq!(small, "MI2-22T2DHN1");
        // As much heat in all, but nearly all of it warms the air.
        let dry = first(RoomKind::Bedroom, &[Duct], 1800, 1700).1;
        assert_ne!(dry, small);
        // More than the largest gives: two of a kind.
        let (n, _) = first(RoomKind::Living, &[Duct], 19_000, 13_000);
        assert_eq!(n, 2);
        // A bedroom has no large cassette, and no unit looks like what nobody makes here.
        assert!(first(RoomKind::Bedroom, &[Cassette], 2000, 1500)
            .1
            .contains("Q4C"));
        let need = Need {
            total_w: 1000,
            sensible_w: 800,
        };
        let units = all();
        let room = idu_rules().room(RoomKind::Bedroom);
        assert!(strong(&units, room, &[Floor], need, &usual()).is_empty());
    }

    /// A unit of which a number or the table is missing is left out; where nothing is left of a
    /// pack, what is missing is named.
    #[test]
    fn what_nobody_has_told_of_a_unit_is_named() {
        let mut p = pack("midea-mi2-g-vrf-indoor");
        let whole = Unit::all_of(&p).unwrap();
        for (name, records) in &mut p.parts {
            match &name[..] {
                "items" => drop(records[0].remove("airflow_m3h")),
                _ => drop(records.pop()),
            }
        }
        let left = Unit::all_of(&p).unwrap();
        assert_eq!(left, whole[1..whole.len() - 1]);
        for (name, records) in &mut p.parts {
            if name == "items" {
                records.retain(|r| {
                    let model = r["model"].v.as_str().unwrap();
                    ["MI2-22GDN1", "MI2-90GDN1"].contains(&model)
                });
            }
        }
        let missing = Unit::all_of(&p).unwrap_err();
        assert_eq!(
            missing,
            ["items/MI2-22GDN1/airflow_m3h", "cooling/MI2-90GDN1"]
        );
    }
}
