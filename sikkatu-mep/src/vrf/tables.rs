// SPDX-License-Identifier: AGPL-3.0-or-later
//! What a machine gives under the conditions of a house, by the tables of its maker (PR 8.5).
//!
//! Between two printed numbers it is reckoned in a straight line, as the makers do in their own
//! examples. Beyond the last number of a table nothing is guessed: a machine of which nobody says
//! what it gives in such a heat is no candidate.

use serde_json::Value as Json;
use sikkatu_vendor::take::Record;

use crate::heat::air::{by_wet_bulb, dry_kg_m3, full, settles_j, warms_j};

/// The air of a room: its dry and its wet bulb, °C.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Inside {
    pub db: f64,
    pub wb: f64,
}

impl Inside {
    /// A room of `t_c` with a relative humidity of `pct` per cent.
    pub fn of(t_c: f64, pct: f64, pressure_pa: f64) -> Inside {
        let w = crate::heat::air::by_humidity(t_c, pct, pressure_pa);
        let wb = half(-40.0, t_c, |wb| by_wet_bulb(t_c, wb, pressure_pa) < w);
        Inside { db: t_c, wb }
    }
}

/// Where between `lo` and `hi` that `below` ends to be so.
fn half(mut lo: f64, mut hi: f64, below: impl Fn(f64) -> bool) -> f64 {
    for _ in 0..60 {
        let x = (lo + hi) / 2.0;
        if below(x) {
            lo = x;
        } else {
            hi = x;
        }
    }
    (lo + hi) / 2.0
}

/// Where a number stands among those of an axis: the one before it, the one after it, and how far
/// it is from the first to the second.
pub(super) type Among = (usize, usize, f64);

/// None beyond the ends.
pub(super) fn among(all: &[f64], x: f64) -> Option<Among> {
    let i = all.iter().rposition(|a| *a <= x)?;
    match all.get(i + 1) {
        Some(b) => Some((i, i + 1, (x - all[i]) / (b - all[i]))),
        None => (all[i] == x).then_some((i, i, 0.0)),
    }
}

pub(super) fn mix(a: f64, b: f64, part: f64) -> f64 {
    a + (b - a) * part
}

type Cells = Vec<Vec<Option<f64>>>;

/// A table of capacities, kW: a line for the air outside, a column for the air inside.
#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    /// °C, growing; empty where the table does not tell it.
    out_c: Vec<f64>,
    /// By the wet bulb, growing.
    inside: Vec<Inside>,
    total: Cells,
    /// What of it cools the air and does not dry it; empty where the table does not tell it.
    sensible: Cells,
}

/// The numbers of a list.
fn numbers(v: &Json) -> Vec<f64> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(Json::as_f64)
        .collect()
}

/// The order in which `all` grows.
fn growing(all: &[f64]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..all.len()).collect();
    order.sort_by(|a, b| all[*a].total_cmp(&all[*b]));
    order
}

impl Table {
    /// The table of a record; none where it does not go by the wet bulb.
    pub fn of(r: &Record) -> Option<Table> {
        let field = |name: &str| r.get(name).map(|v| &v.v);
        let air = |name: &str| field("in_c").and_then(|v| v.get(name)).map(numbers);
        let wb = air("wb").filter(|all| !all.is_empty())?;
        let db = air("db").filter(|all| all.len() == wb.len());
        let out = field("out_c").map(numbers).unwrap_or_default();
        let (lines, columns) = (growing(&out), growing(&wb));
        let cells = |name: &str| -> Cells {
            let rows: Vec<&Vec<Json>> = field(name)
                .and_then(Json::as_array)
                .into_iter()
                .flatten()
                .filter_map(Json::as_array)
                .collect();
            let row = |r: usize| -> Option<Vec<Option<f64>>> {
                let own = rows.get(r)?;
                Some(columns.iter().map(|c| own.get(*c)?.as_f64()).collect())
            };
            match lines.is_empty() {
                true => row(0).into_iter().collect(),
                false => lines.iter().filter_map(|r| row(*r)).collect(),
            }
        };
        let (total, sensible) = (cells("tc_kw"), cells("sc_kw"));
        if total.len() != lines.len().max(1) {
            return None;
        }
        let one = |i: &usize| Inside {
            db: db.as_ref().map_or(f64::NAN, |all| all[*i]),
            wb: wb[*i],
        };
        Some(Table {
            out_c: lines.iter().map(|i| out[*i]).collect(),
            inside: columns.iter().map(one).collect(),
            sensible: match sensible.len() == total.len() && db.is_some() {
                true => sensible,
                false => Vec::new(),
            },
            total,
        })
    }

    /// The line and the column of such an air. A cool evening outside is no harder than the first
    /// line, and air inside that is damper than the last column gives no less than that.
    fn at(&self, out_c: f64, wb: f64) -> Option<(Among, Among)> {
        let line = match self.out_c.first() {
            None => (0, 0, 0.0),
            Some(first) => among(&self.out_c, out_c.max(*first))?,
        };
        let all: Vec<f64> = self.inside.iter().map(|i| i.wb).collect();
        let column = among(&all, wb.min(*all.last()?))?;
        Some((line, column))
    }

    fn cell(cells: &Cells, ((a, b, line), (c, d, column)): (Among, Among)) -> Option<f64> {
        let row = |r: usize| -> Option<f64> {
            let own = cells.get(r)?;
            Some(mix((*own.get(c)?)?, (*own.get(d)?)?, column))
        };
        Some(mix(row(a)?, row(b)?, line))
    }

    /// Whether it tells what of the whole cools the air.
    pub fn tells_sensible(&self) -> bool {
        !self.sensible.is_empty()
    }

    /// All it gives to a room of such an air, kW.
    pub fn total_kw(&self, out_c: f64, inside: Inside) -> Option<f64> {
        Table::cell(&self.total, self.at(out_c, inside.wb)?)
    }

    /// What of that cools the air, kW. A table has it for one dry bulb to each wet one; in a
    /// room of another the same coil, as wet and as cold, takes more heat off warmer air and less
    /// off cooler: as much as that air is over the point at which the coil works.
    pub fn sensible_kw(
        &self,
        out_c: f64,
        inside: Inside,
        airflow_m3h: f64,
        pressure_pa: f64,
    ) -> Option<f64> {
        let place = self.at(out_c, inside.wb)?;
        let (total, own) = (
            Table::cell(&self.total, place)?,
            Table::cell(&self.sensible, place)?,
        );
        let (_, (c, d, part)) = place;
        let db = mix(self.inside[c].db, self.inside[d].db, part);
        let wb = mix(self.inside[c].wb, self.inside[d].wb, part);
        let w = by_wet_bulb(db, wb, pressure_pa);
        let kg_s = airflow_m3h / 3600.0 * dry_kg_m3(db, w, pressure_pa);
        if kg_s <= 0.0 {
            return None;
        }
        // The air that leaves it, and the way from the room through that to where it is full.
        let cooler = own * 1000.0 / (kg_s * warms_j(w));
        let drier = (total - own).max(0.0) * 1000.0 / (kg_s * settles_j(db));
        let over = |far: f64| w - drier * far > full(db - cooler * far, pressure_pa);
        let coil = match over(8.0) {
            true => db - cooler * half(1.0, 8.0, |far| !over(far)),
            // A coil that stays dry works at the air that leaves it.
            false => db - cooler,
        };
        let now = own * (inside.db - coil) / (db - coil);
        Some(now.clamp(0.0, total))
    }
}

/// How much of its capacity an outdoor unit keeps, by the length of its pipes and how high it
/// stands: a chart of straight lines, each of one part.
#[derive(Clone, Debug, PartialEq)]
pub struct Lengths {
    /// The part and the points of its line, [m of pipes, m over the rooms], the largest part first.
    lines: Vec<(f64, Vec<[f64; 2]>)>,
}

impl Lengths {
    /// The lines of `records` for `mode`.
    pub fn of(records: &[Record], mode: &str) -> Lengths {
        let own = |r: &&Record| r.get("mode").and_then(|v| v.v.as_str()) == Some(mode);
        let line = |r: &Record| {
            let point = |p: &Json| match numbers(p)[..] {
                [m, up] => Some([m, up]),
                _ => None,
            };
            let rate = r.get("rate")?.v.as_f64()?;
            let points = r.get("line")?.v.as_array()?.iter().filter_map(point);
            Some((rate, points.collect::<Vec<_>>()))
        };
        let mut lines: Vec<(f64, Vec<[f64; 2]>)> = records
            .iter()
            .filter(own)
            .filter_map(line)
            .filter(|(_, points)| points.len() > 1)
            .collect();
        lines.sort_by(|a, b| b.0.total_cmp(&a.0));
        Lengths { lines }
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// The length at which a line crosses the height `up`; a line that ends before goes on
    /// straight.
    fn crosses(points: &[[f64; 2]], up: f64) -> Option<f64> {
        let along = |[a, b]: [[f64; 2]; 2]| {
            let part = (up - a[1]) / (b[1] - a[1]);
            part.is_finite().then(|| mix(a[0], b[0], part))
        };
        let pairs: Vec<[[f64; 2]; 2]> = points.windows(2).map(|w| [w[0], w[1]]).collect();
        let far = |[a, b]: &[[f64; 2]; 2]| {
            let (lo, hi) = (a[1].min(b[1]), a[1].max(b[1]));
            (lo - up).max(up - hi).max(0.0)
        };
        let nearest = pairs.into_iter().min_by(|a, b| far(a).total_cmp(&far(b)))?;
        along(nearest)
    }

    /// The part it keeps with pipes of so many metres to the farthest room, every bend counted as
    /// so much pipe, when it stands `up_m` over the rooms, or under them. None beyond the chart.
    pub fn keeps(&self, equal_m: f64, up_m: f64) -> Option<f64> {
        let at =
            |(rate, points): &(f64, Vec<[f64; 2]>)| Some((*rate, Lengths::crosses(points, up_m)?));
        let all: Vec<(f64, f64)> = self.lines.iter().filter_map(at).collect();
        let (first, last) = (all.first()?, all.last()?);
        if equal_m <= first.1 {
            return Some(first.0);
        }
        if equal_m > last.1 {
            return None;
        }
        let mut pairs = all.windows(2);
        let own = pairs.find(|w| w[0].1 <= equal_m && equal_m <= w[1].1)?;
        Some(mix(
            own[0].0,
            own[1].0,
            (equal_m - own[0].1) / (own[1].1 - own[0].1),
        ))
    }
}

#[cfg(test)]
pub(super) mod tests {
    use std::path::Path;

    use sikkatu_vendor::pack::Pack;

    use super::*;

    const SEA: f64 = 101_325.0;

    pub fn pack(name: &str) -> Pack {
        changed(name, |_| ())
    }

    /// The same with something in it otherwise.
    pub fn changed(name: &str, change: impl Fn(&mut serde_json::Value)) -> Pack {
        let at = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/vendor/midea");
        let text = std::fs::read_to_string(at.join(format!("{name}.pack.json"))).unwrap();
        let mut own = serde_json::from_str(&text).unwrap();
        change(&mut own);
        Pack::read(&own.to_string()).unwrap()
    }

    fn table(p: &Pack, is: impl Fn(&Record) -> bool) -> Table {
        Table::of(p.records("cooling").iter().find(|r| is(r)).unwrap()).unwrap()
    }

    fn number(r: &Record, field: &str) -> f64 {
        r[field].v.as_f64().unwrap()
    }

    /// The example of the maker of V6R: a house of six rooms at 25 degrees with a wet bulb of 18,
    /// 33 degrees outside, 454 of indoor units on one of 400. The extract printed with it has
    /// another number for 120 %, but the answer of the maker, 41.21, is by the table itself.
    #[test]
    fn the_example_of_the_maker_comes_out() {
        let p = pack("midea-v6r-vrf-outdoor");
        let inside = Inside { db: 25.0, wb: 18.0 };
        let of = |cr: f64| {
            table(&p, |r| number(r, "hp") == 14.0 && number(r, "cr_pct") == cr)
                .total_kw(33.0, inside)
                .unwrap()
        };
        assert_eq!((of(110.0), of(120.0)), (40.62, 42.35));
        let b = mix(of(110.0), of(120.0), 0.35);
        assert!((b - 41.21).abs() < 0.02, "{b}");
        let k1 = Lengths::of(p.records("length"), "cooling")
            .keeps(60.0, 40.0)
            .unwrap();
        assert!((k1 - 0.91).abs() < 0.002, "{k1}");
        assert!((b * k1 - 37.5).abs() < 0.1, "{}", b * k1);
    }

    #[test]
    fn beyond_a_table_nothing_is_guessed() {
        let p = pack("midea-v6r-vrf-outdoor");
        let t = table(&p, |r| {
            number(r, "hp") == 8.0 && number(r, "cr_pct") == 100.0
        });
        let inside = Inside { db: 25.0, wb: 18.0 };
        assert!(t.total_kw(52.0, inside).is_some());
        assert_eq!(t.total_kw(52.5, inside), None);
        assert_eq!(t.total_kw(-20.0, inside), t.total_kw(-5.0, inside));
        // Drier than the first column, and damper than the last.
        assert_eq!(t.total_kw(35.0, Inside { db: 25.0, wb: 14.0 }), None);
        let damp = |wb: f64| t.total_kw(35.0, Inside { db: 32.0, wb });
        assert!(damp(26.0).is_some() && damp(26.0) == damp(24.0));
        let lengths = Lengths::of(p.records("length"), "cooling");
        assert_eq!(lengths.keeps(5.0, 0.0), Some(1.0));
        assert_eq!(lengths.keeps(205.0, 0.0), None);
        // Under the rooms the same pipes cost less than over them.
        let of = |up: f64| lengths.keeps(60.0, up).unwrap();
        assert!(of(-40.0) > of(0.0) && of(0.0) > of(40.0));
    }

    #[test]
    fn a_wet_bulb_is_found() {
        // The psychrometric chart: 24 degrees and half full, 17.1; 27 degrees and 47 per cent, 19.
        let of = |t: f64, pct: f64| Inside::of(t, pct, SEA).wb;
        assert!((of(24.0, 50.0) - 17.05).abs() < 0.1, "{}", of(24.0, 50.0));
        assert!((of(27.0, 47.0) - 19.0).abs() < 0.1, "{}", of(27.0, 47.0));
        assert!((of(20.0, 100.0) - 20.0).abs() < 1e-6);
    }

    #[test]
    fn cooler_air_leaves_less_heat_on_the_same_coil() {
        let p = pack("midea-mi2-t2-vrf-indoor");
        let t = table(&p, |r| number(r, "size_kw") == 5.6);
        // At the pair of the table itself it is the number of the table.
        let own = Inside { db: 27.0, wb: 19.0 };
        let at = |i: Inside| t.sensible_kw(35.0, i, 850.0, SEA).unwrap();
        assert_eq!((t.total_kw(35.0, own), at(own)), (Some(5.6), 3.7));
        let cooler = at(Inside { db: 25.0, wb: 19.0 });
        let warmer = at(Inside { db: 29.0, wb: 19.0 });
        assert!(cooler < 3.4 && cooler > 2.6, "{cooler}");
        assert!(warmer > 4.0 && warmer <= 5.6, "{warmer}");
    }
}
