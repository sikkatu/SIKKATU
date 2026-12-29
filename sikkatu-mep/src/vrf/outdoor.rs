// SPDX-License-Identifier: AGPL-3.0-or-later
//! The outdoor unit of a system (PR 8.5): one, or several joined, tried from the smallest on, as
//! the makers do it. One that is not for the system says why.

use std::collections::BTreeMap;

use serde_json::Value as Json;
use sikkatu_vendor::check::is_set;
use sikkatu_vendor::kinds::Kind;
use sikkatu_vendor::pack::Pack;
use sikkatu_vendor::take::Record;

use super::rules::odu_rules;
use super::tables::{among, mix, Inside, Lengths, Table};

/// One outdoor unit, or several joined into one.
#[derive(Clone, Debug, PartialEq)]
pub struct Set {
    pub model: String,
    pub hp: f64,
    pub index: f64,
    /// The sizes of its units, one or more.
    pub modules: Vec<f64>,
    /// The least and the most the indexes of its indoor units may come to.
    pub indoor: [f64; 2],
    /// So many of them at most.
    pub most: Option<u32>,
}

/// What a system asks of its outdoor unit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wanted {
    /// What the indexes of its indoor units come to, and how many they are.
    pub index: f64,
    pub units: u32,
    /// What its rooms need in the worst hour of them all together, kW.
    pub load_kw: f64,
    /// The air outside in that hour, °C, and the air of the rooms.
    pub out_c: f64,
    pub inside: Inside,
    /// Pipes to the farthest room, every bend and joint counted as so much pipe, m.
    pub equal_m: f64,
    /// How high the unit stands over the rooms, m; under them it is less than nothing.
    pub up_m: f64,
}

/// Why a set is not for a system.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Unfit {
    /// The indexes of the indoor units have to come to so much.
    Index([f64; 2]),
    /// It takes no more indoor units than these.
    Units(u32),
    /// Its tables end before such a heat, or before pipes so long.
    Beyond,
    /// It gives only so much there, kW.
    Weak(f64),
}

/// What a set gives to a system.
#[derive(Clone, Debug, PartialEq)]
pub struct Fits {
    pub set: Set,
    /// The indexes of the indoor units over its own, per cent.
    pub cr_pct: f64,
    /// By its tables, kW, and the part of it that comes through the pipes.
    pub table_kw: f64,
    pub keeps: f64,
}

impl Fits {
    pub fn gives_kw(&self) -> f64 {
        self.table_kw * self.keeps
    }
}

/// One unit of a set.
#[derive(Clone, Debug, PartialEq)]
pub struct Module {
    pub model: String,
    /// Its width, its depth and its height.
    pub size_mm: [i64; 3],
    /// What is in it when it comes, kg.
    pub charge_kg: f64,
    /// A metre away, dB(A).
    pub sound_db: Option<f64>,
    /// The least it takes out without stopping, kW.
    pub low: Lowest,
}

/// How weakly a unit can work: below that it stops and starts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lowest {
    pub kw: f64,
    /// Its own papers say so; else it is what others like it do.
    pub told: bool,
}

/// The outdoor units of a pack.
#[derive(Clone, Debug, PartialEq)]
pub struct Outdoor {
    /// By growing size.
    pub sets: Vec<Set>,
    /// The units they are of, by their size in thousandths of a horse power.
    modules: BTreeMap<i64, Module>,
    /// Three pipes go from them: some rooms may be heated while others are cooled, and every
    /// indoor unit hangs on a box that switches it.
    pub three_pipes: bool,
    /// The tables of each size, in thousandths of a horse power, by growing ratio.
    tables: BTreeMap<i64, Vec<(f64, Table)>>,
    lengths: Lengths,
}

pub(super) fn number(r: &Record, field: &str) -> Option<f64> {
    r.get(field)?.v.as_f64()
}

/// The width, the depth and the height of a machine.
pub(super) fn size_of(r: &Record, field: &str) -> Option<[i64; 3]> {
    let of = |side: &str| Some(libm::round(number(r, &format!("{field}.{side}"))?) as i64);
    Some([of("w")?, of("d")?, of("h")?])
}

fn size(hp: f64) -> i64 {
    libm::round(hp * 1000.0) as i64
}

impl Outdoor {
    /// The units of `pack` whose numbers are all there. A manual tells more of some sizes than of
    /// others, and one of which something is missing is left out; where none is left, what is
    /// missing: without that none can be chosen.
    pub fn of(pack: &Pack) -> Result<Outdoor, Vec<String>> {
        let mut missing: Vec<String> = Vec::new();
        if pack.kind != Kind::VrfOutdoor {
            return Err(vec![pack.kind.to_string()]);
        }
        let items = pack.records("items");
        let mut modules = BTreeMap::new();
        for r in items.iter().filter(|r| !is_set(pack, r)) {
            let model = r.get("model").and_then(|v| v.v.as_str());
            let (Some(model), Some(hp)) = (model, number(r, "hp")) else {
                continue;
            };
            let at = |field: &str| format!("items/{model}/{field}");
            let (size_mm, charge_kg) = (size_of(r, "size_mm"), number(r, "charge_kg"));
            if size_mm.is_none() {
                missing.push(at("size_mm"));
            }
            if charge_kg.is_none() {
                missing.push(at("charge_kg"));
            }
            let (Some(size_mm), Some(charge_kg)) = (size_mm, charge_kg) else {
                continue;
            };
            let module = Module {
                model: model.to_string(),
                size_mm,
                charge_kg,
                sound_db: number(r, "sound_db"),
                low: match (number(r, "low_kw"), number(r, "cooling_kw")) {
                    (Some(kw), _) => Lowest { kw, told: true },
                    (None, own) => Lowest {
                        kw: odu_rules().low_kw(own.unwrap_or(2.8 * hp)),
                        told: false,
                    },
                },
            };
            modules.entry(size(hp)).or_insert(module);
        }
        let three = |r: &Record| r.contains_key("gas_low_mm") && r.contains_key("gas_high_mm");
        let three_pipes = items.iter().any(three);
        // Those that are only used alone may be told of where the units themselves are.
        let sets_in = match pack.records("combinations") {
            [] => items,
            own => own,
        };
        let mut sets: Vec<Set> = Vec::new();
        for r in sets_in {
            let Some(hp) = number(r, "hp") else {
                continue;
            };
            let model = r.get("model").and_then(|v| v.v.as_str());
            let ends = [number(r, "indoor_index.min"), number(r, "indoor_index.max")];
            let modules: Vec<f64> = match r.get("modules").and_then(|v| v.v.as_array()) {
                Some(all) => all.iter().filter_map(Json::as_f64).collect(),
                None => vec![hp],
            };
            let ([Some(least), Some(most)], Some(index)) = (ends, number(r, "index")) else {
                missing.push(format!("combinations/{hp}/indoor_index"));
                continue;
            };
            sets.push(Set {
                model: model.map_or_else(|| format!("{hp} HP"), str::to_string),
                hp,
                index,
                modules,
                indoor: [least, most],
                most: number(r, "max_indoor").map(|n| n as u32),
            });
        }
        sets.sort_by(|a, b| {
            a.index
                .total_cmp(&b.index)
                .then(a.modules.len().cmp(&b.modules.len()))
        });
        let mut tables: BTreeMap<i64, Vec<(f64, Table)>> = BTreeMap::new();
        for r in pack.records("cooling") {
            // A table is of a size, or of a model that has one.
            let of_model = || {
                let model = &r.get("model")?.v;
                let mut items = pack.records("items").iter();
                number(
                    items.find(|i| i.get("model").is_some_and(|m| m.v == *model))?,
                    "hp",
                )
            };
            let hp = number(r, "hp").or_else(of_model);
            if let (Some(hp), Some(t)) = (hp, Table::of(r)) {
                let cr = number(r, "cr_pct").unwrap_or(100.0);
                tables.entry(size(hp)).or_default().push((cr, t));
            }
        }
        tables
            .values_mut()
            .for_each(|all| all.sort_by(|a, b| a.0.total_cmp(&b.0)));
        let lengths = Lengths::of(pack.records("length"), "cooling");
        if sets.is_empty() && missing.is_empty() {
            missing.push("combinations".to_string());
        }
        if tables.is_empty() {
            missing.push("cooling".to_string());
        }
        // A set is as whole as the units it is of.
        let whole = |hp: &f64| {
            let of = size(*hp);
            modules.contains_key(&of) && tables.contains_key(&of)
        };
        sets.retain(|s| s.modules.iter().all(whole));
        if lengths.is_empty() {
            missing.push("length".to_string());
        }
        if sets.is_empty() && missing.is_empty() {
            missing.push("cooling".to_string());
        }
        match sets.is_empty() || lengths.is_empty() {
            true => Err(missing),
            false => Ok(Outdoor {
                sets,
                modules,
                three_pipes,
                tables,
                lengths,
            }),
        }
    }

    /// The units of a set; none where the papers do not name one of them.
    pub fn modules(&self, set: &Set) -> Option<Vec<&Module>> {
        let of = |hp: &f64| self.modules.get(&size(*hp));
        set.modules.iter().map(of).collect()
    }

    /// The least the indexes of the indoor units of a system may come to.
    pub fn least_index(&self) -> f64 {
        let all = self.sets.iter().map(|s| s.indoor[0]);
        all.fold(f64::INFINITY, f64::min)
    }

    /// The least a set takes out without stopping: of several units the others rest then.
    pub fn lowest(&self, set: &Set) -> Option<Lowest> {
        let all = self.modules(set)?.into_iter().map(|m| m.low);
        all.min_by(|a, b| a.kw.total_cmp(&b.kw))
    }

    /// What a unit of `hp` gives with so much hung on it. With more than its tables go to it gives
    /// no less than they say there.
    fn unit_kw(&self, hp: f64, cr_pct: f64, out_c: f64, inside: Inside) -> Option<f64> {
        let all = self.tables.get(&size(hp))?;
        let ratios: Vec<f64> = all.iter().map(|(cr, _)| *cr).collect();
        let (a, b, part) = among(&ratios, cr_pct.min(*ratios.last()?))?;
        let of = |i: usize| all[i].1.total_kw(out_c, inside);
        Some(mix(of(a)?, of(b)?, part))
    }

    /// Whether `set` is for such a system.
    pub fn fits(&self, set: &Set, of: &Wanted) -> Result<Fits, Unfit> {
        if !(set.indoor[0]..=set.indoor[1]).contains(&of.index) {
            return Err(Unfit::Index(set.indoor));
        }
        if let Some(most) = set.most.filter(|n| *n < of.units) {
            return Err(Unfit::Units(most));
        }
        let cr_pct = 100.0 * of.index / set.index;
        let unit = |hp: &f64| self.unit_kw(*hp, cr_pct, of.out_c, of.inside);
        let table_kw = set.modules.iter().map(unit).sum::<Option<f64>>();
        let keeps = self.lengths.keeps(of.equal_m, of.up_m);
        let (Some(table_kw), Some(keeps)) = (table_kw, keeps) else {
            return Err(Unfit::Beyond);
        };
        let fits = Fits {
            set: set.clone(),
            cr_pct,
            table_kw,
            keeps,
        };
        match fits.gives_kw() >= of.load_kw {
            true => Ok(fits),
            false => Err(Unfit::Weak(fits.gives_kw())),
        }
    }

    /// The smallest that is for such a system; else why none is, set by set.
    pub fn choose(&self, of: &Wanted) -> Result<Fits, Vec<(Set, Unfit)>> {
        let mut why = Vec::new();
        for set in &self.sets {
            match self.fits(set, of) {
                Ok(fits) => return Ok(fits),
                Err(e) => why.push((set.clone(), e)),
            }
        }
        Err(why)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tables::tests::{changed, pack};
    use super::*;

    /// The house of the maker's example: six rooms, 454 of indoor units, 34 kW.
    const HOUSE: Wanted = Wanted {
        index: 454.0,
        units: 6,
        load_kw: 34.0,
        out_c: 33.0,
        inside: Inside { db: 25.0, wb: 18.0 },
        equal_m: 60.0,
        up_m: 40.0,
    };

    /// The papers of V6R do not say how weakly a unit works: it is what others like it do, and the
    /// certificate of its smallest one says 7.24 kW. Of two units one rests.
    #[test]
    fn a_unit_works_no_weaker_than_so() {
        let v6r = Outdoor::of(&pack("midea-v6r-vrf-outdoor")).unwrap();
        let low = |u: &Outdoor, hp: f64| {
            let set = u.sets.iter().find(|s| s.hp == hp).unwrap();
            u.lowest(set).unwrap()
        };
        let eight = low(&v6r, 8.0);
        assert!(
            !eight.told && (eight.kw / 7.24 - 1.0).abs() < 0.02,
            "{eight:?}"
        );
        let two = v6r.sets.iter().find(|s| s.modules.len() == 2).unwrap();
        let least = two.modules.iter().copied().fold(f64::INFINITY, f64::min);
        assert_eq!(v6r.lowest(two), Some(low(&v6r, least)));
        // Units with two compressors go down further.
        assert!(low(&v6r, 16.0).kw / 45.0 < eight.kw / 22.4);
        // Where the papers say it, they are right.
        let told = changed("midea-v6r-vrf-outdoor", |p| {
            let mut own = p["items"][0]["cooling_kw"].clone();
            own["v"] = 6.5.into();
            p["items"][0]["low_kw"] = own;
        });
        let told = Outdoor::of(&told).unwrap();
        assert_eq!(
            low(&told, 8.0),
            Lowest {
                kw: 6.5,
                told: true
            }
        );
    }

    #[test]
    fn the_maker_chooses_the_same() {
        let v6r = Outdoor::of(&pack("midea-v6r-vrf-outdoor")).unwrap();
        let own = v6r.choose(&HOUSE).unwrap();
        assert_eq!((own.set.hp, &own.set.model[..]), (14.0, "MV6-R400WV2RN1"));
        assert!((own.cr_pct - 113.5).abs() < 0.01);
        assert!((own.table_kw - 41.2).abs() < 0.03, "{}", own.table_kw);
        assert!((own.gives_kw() - 37.5).abs() < 0.1, "{}", own.gives_kw());
        // The next smaller takes 435.5 at most; with 38 kW the next larger is wanted.
        let less = v6r.sets.iter().find(|s| s.hp == 12.0).unwrap();
        assert_eq!(v6r.fits(less, &HOUSE), Err(Unfit::Index([167.5, 435.5])));
        let more = Wanted {
            load_kw: 38.0,
            ..HOUSE
        };
        assert_eq!(v6r.choose(&more).unwrap().set.hp, 16.0);
        assert!(matches!(
            v6r.fits(&own.set, &more),
            Err(Unfit::Weak(kw)) if (kw - 37.5).abs() < 0.1
        ));
    }

    #[test]
    fn a_small_house_is_too_small_for_the_smallest() {
        let v6r = Outdoor::of(&pack("midea-v6r-vrf-outdoor")).unwrap();
        let small = Wanted {
            index: 90.0,
            units: 4,
            load_kw: 6.5,
            equal_m: 20.0,
            up_m: 0.0,
            ..HOUSE
        };
        let why = v6r.choose(&small).unwrap_err();
        assert_eq!(why.len(), v6r.sets.len());
        assert_eq!(why[0].1, Unfit::Index([112.0, 291.2]));
        // Hotter than the tables go, and pipes longer than the chart.
        let own = &v6r.sets[3];
        for of in [
            Wanted {
                out_c: 53.0,
                ..HOUSE
            },
            Wanted {
                equal_m: 230.0,
                ..HOUSE
            },
        ] {
            assert_eq!(v6r.fits(own, &of), Err(Unfit::Beyond));
        }
    }

    #[test]
    fn joined_units_give_what_each_of_them_gives() {
        let v6r = Outdoor::of(&pack("midea-v6r-vrf-outdoor")).unwrap();
        let set = |hp: f64| v6r.sets.iter().find(|s| s.hp == hp).unwrap();
        let of = |index: f64| Wanted {
            index,
            load_kw: 1.0,
            ..HOUSE
        };
        let two = v6r.fits(set(20.0), &of(560.0)).unwrap();
        let one = v6r.fits(set(10.0), &of(280.0)).unwrap();
        assert_eq!(set(20.0).modules, [10.0, 10.0]);
        assert!((two.table_kw - 2.0 * one.table_kw).abs() < 1e-9);
    }

    #[test]
    fn what_nobody_has_told_is_named() {
        let mut p = pack("midea-v6r-vrf-outdoor");
        for (name, records) in &mut p.parts {
            if name == "length" {
                records.clear();
            }
            if name == "combinations" {
                records[0].remove("indoor_index.max");
            }
        }
        let missing = Outdoor::of(&p).unwrap_err();
        assert_eq!(missing, ["combinations/8/indoor_index", "length"]);
    }
}
