// SPDX-License-Identifier: AGPL-3.0-or-later
//! The limits of what one reply can state (`data/brief_limits.json`, PR 3.10): storeys,
//! the plot, setbacks, areas, the roof, the rooms and the budget. The same limits hold
//! for every reader of the words: the answer of the language model is repaired against
//! them, the `facts` of an outside agent are refused (`brief-facts-invalid`), and the
//! fallback leaves out what is beyond them and says so (`not_taken`), so that a number
//! read in the wrong unit asks the user again instead of reaching the model.

use std::collections::BTreeSet;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sikkatu_llm::Problem;

use crate::facts::BriefFacts;

/// One pair is `[least, most]`, both allowed.
#[derive(Deserialize)]
struct Limits {
    #[allow(dead_code)]
    note: String,
    levels: [f64; 2],
    plot_m: [f64; 2],
    setback_m: [f64; 2],
    total_area_m2: [f64; 2],
    footprint_area_m2: [f64; 2],
    footprint_side_m: [f64; 2],
    roof_slope_deg: [f64; 2],
    room_count: [f64; 2],
    room_floor: [f64; 2],
    room_area_m2: [f64; 2],
    glazing_share: [f64; 2],
    rooms_total: f64,
    budget_total: [f64; 2],
}

fn limits() -> &'static Limits {
    static L: OnceLock<Limits> = OnceLock::new();
    L.get_or_init(|| {
        serde_json::from_str(include_str!("../../data/brief_limits.json"))
            .expect("data/brief_limits.json fits its type")
    })
}

/// A statement of a reply left out because it is beyond the limits: its words, where it
/// was and what is wrong with it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct NotTaken {
    pub quote: String,
    pub pointer: String,
    pub problem: String,
}

/// The statements of `answer` (the JSON of [`BriefFacts`]) beyond the limits. A wrong
/// number of storeys keeps the words the repair of the model has always had.
pub fn limit_problems(answer: &Value) -> Vec<Problem> {
    let l = limits();
    let mut out = Vec::new();
    let mut check = |pointer: String, v: Option<&Value>, range: [f64; 2], what: &str| {
        let Some(v) = v.filter(|v| !v.is_null()) else {
            return;
        };
        let ok = v
            .as_f64()
            .is_some_and(|x| x.is_finite() && x >= range[0] && x <= range[1]);
        if !ok {
            out.push(Problem::new(
                pointer,
                format!("{what} is {} to {}, not {v}", range[0], range[1]),
            ));
        }
    };
    let items = |key: &str| -> Vec<(usize, &Value)> {
        answer
            .get(key)
            .and_then(Value::as_array)
            .map(|a| a.iter().enumerate().collect())
            .unwrap_or_default()
    };
    let mut storeys = Vec::new();
    for (i, it) in items("levels_count") {
        let n = it.get("value").and_then(Value::as_f64);
        if !n.is_some_and(|n| n >= l.levels[0] && n <= l.levels[1] && n.fract() == 0.0) {
            storeys.push(Problem::new(
                format!("/levels_count/{i}/value"),
                "a house has 1 to 3 storeys",
            ));
        }
    }
    for (i, it) in items("plot") {
        for side in ["width_m", "depth_m"] {
            let at = format!("/plot/{i}/value/{side}");
            check(
                at,
                it["value"].get(side),
                l.plot_m,
                "a side of the plot, m,",
            );
        }
    }
    for (i, it) in items("setback_m") {
        let at = format!("/setback_m/{i}/value");
        check(at, it.get("value"), l.setback_m, "a setback, m,");
    }
    for (i, it) in items("total_area_m2") {
        let at = format!("/total_area_m2/{i}/value");
        check(
            at,
            it.get("value"),
            l.total_area_m2,
            "the area of the house, m2,",
        );
    }
    for (i, it) in items("footprint") {
        let v = &it["value"];
        let at = format!("/footprint/{i}/value/max_area_m2");
        check(
            at,
            v.get("max_area_m2"),
            l.footprint_area_m2,
            "the footprint, m2,",
        );
        let at = format!("/footprint/{i}/value/max_side_m");
        check(
            at,
            v.get("max_side_m"),
            l.footprint_side_m,
            "a side of the footprint, m,",
        );
    }
    for (i, it) in items("roof") {
        let at = format!("/roof/{i}/value/slope_deg");
        check(
            at,
            it["value"].get("slope_deg"),
            l.roof_slope_deg,
            "the roof slope, degrees,",
        );
    }
    for (i, it) in items("budget") {
        let at = format!("/budget/{i}/value/total");
        check(at, it["value"].get("total"), l.budget_total, "the budget");
    }
    let mut total = 0.0;
    for (i, it) in items("rooms") {
        check(
            format!("/rooms/{i}/count"),
            it.get("count"),
            l.room_count,
            "a group of rooms",
        );
        check(
            format!("/rooms/{i}/floor"),
            it.get("floor"),
            l.room_floor,
            "a storey",
        );
        check(
            format!("/rooms/{i}/area_m2"),
            it.get("area_m2"),
            l.room_area_m2,
            "a room, m2,",
        );
        let share = it.get("glazing").and_then(|g| g.get("share"));
        check(
            format!("/rooms/{i}/glazing/share"),
            share,
            l.glazing_share,
            "a share of glass",
        );
        total += it.get("count").and_then(Value::as_f64).unwrap_or(0.0);
    }
    if total > l.rooms_total {
        out.push(Problem::new(
            "/rooms",
            format!(
                "one reply names at most {} rooms, not {total}",
                l.rooms_total
            ),
        ));
    }
    storeys.extend(out);
    storeys
}

/// The statement a pointer of [`limit_problems`] is in: its field and index (`/rooms` as
/// a whole is every room).
fn statement(pointer: &str) -> Option<(String, Option<usize>)> {
    let mut parts = pointer.trim_start_matches('/').split('/');
    let key = parts.next()?.to_string();
    let index = parts.next().and_then(|i| i.parse().ok());
    Some((key, index))
}

/// Leaves out of `f` every statement beyond the limits; what was left out, with its
/// words, in the order of the reply.
pub fn take_within_limits(f: &mut BriefFacts) -> Vec<NotTaken> {
    let Ok(mut v) = serde_json::to_value(&*f) else {
        return Vec::new();
    };
    let problems = limit_problems(&v);
    if problems.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut gone: BTreeSet<(String, usize)> = BTreeSet::new();
    for p in &problems {
        let Some((key, index)) = statement(&p.pointer) else {
            continue;
        };
        let len = v[&key].as_array().map_or(0, Vec::len);
        let indices: Vec<usize> = match index {
            Some(i) => vec![i],
            None => (0..len).collect(),
        };
        for i in indices {
            let quote = v[&key][i]["source"]["quote"]
                .as_str()
                .unwrap_or("")
                .to_string();
            if gone.insert((key.clone(), i)) {
                out.push(NotTaken {
                    quote,
                    pointer: p.pointer.clone(),
                    problem: p.message.clone(),
                });
            }
        }
    }
    for (key, i) in gone.iter().rev() {
        if let Some(a) = v[key].as_array_mut() {
            if *i < a.len() {
                a.remove(*i);
            }
        }
    }
    if let Ok(kept) = serde_json::from_value(v) {
        *f = kept;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::facts::{BudgetSaid, Currency, Plot, Quote, RoomSaid, Said};
    use serde_json::json;
    use sikkatu_model::RoomKind;

    fn room(count: u8, area: Option<f64>, floor: Option<u8>) -> RoomSaid {
        RoomSaid {
            kind: RoomKind::Bedroom,
            count,
            name: None,
            floor,
            area_m2: area,
            ensuite: None,
            daylight: None,
            glazing: None,
            source: Quote::new("bedroom"),
        }
    }

    /// The statements an outside agent was able to pass before PR 3.10: each is beyond
    /// a limit now.
    #[test]
    fn facts_beyond_the_limits_are_named() {
        let mut f = BriefFacts::default();
        f.levels_count.push(Said::new(9, "9 storeys"));
        f.plot.push(Said::new(
            Plot {
                width_m: -20.0,
                depth_m: 30.0,
            },
            "plot -20 by 30",
        ));
        f.setback_m.push(Said::new(15000.0, "setback 15000 m"));
        f.rooms.push(room(10, Some(1_000_000.0), Some(9)));
        f.rooms.push(room(10, None, None));
        f.rooms.push(room(10, None, None));
        f.rooms.push(room(10, None, None));
        f.rooms.push(room(10, None, None));
        f.budget.push(Said::new(
            BudgetSaid {
                total: -1.0,
                currency: Currency::Thb,
            },
            "budget -1",
        ));
        let v = serde_json::to_value(&f).unwrap();
        let at: Vec<String> = limit_problems(&v).into_iter().map(|p| p.pointer).collect();
        assert_eq!(
            at,
            [
                "/levels_count/0/value",
                "/plot/0/value/width_m",
                "/setback_m/0/value",
                "/budget/0/value/total",
                "/rooms/0/floor",
                "/rooms/0/area_m2",
                "/rooms",
            ]
        );
        let p = limit_problems(&v);
        assert_eq!(p[0].message, "a house has 1 to 3 storeys");
        assert_eq!(p[2].message, "a setback, m, is 0 to 100, not 15000.0");
        // A roof of 500 degrees and a group of 255 rooms.
        let roof = json!({"roof": [{"value": {"type": "gable", "slope_deg": 500.0},
                                     "source": {"kind": "user", "quote": "x"}}],
                          "rooms": [{"kind": "bedroom", "count": 255,
                                     "source": {"kind": "user", "quote": "x"}}]});
        let at: Vec<String> = limit_problems(&roof)
            .into_iter()
            .map(|p| p.pointer)
            .collect();
        assert_eq!(at, ["/roof/0/value/slope_deg", "/rooms/0/count", "/rooms"]);
    }

    #[test]
    fn the_fallback_leaves_out_what_is_beyond_and_says_so() {
        let mut f = BriefFacts::default();
        f.plot.push(Said::new(
            Plot {
                width_m: 20000.0,
                depth_m: 30000.0,
            },
            "plot 20000 by 30000",
        ));
        f.setback_m.push(Said::new(3.0, "setback 3 m"));
        let left = take_within_limits(&mut f);
        assert_eq!(left.len(), 1, "{left:?}");
        assert_eq!(left[0].quote, "plot 20000 by 30000");
        assert_eq!(left[0].pointer, "/plot/0/value/width_m");
        assert!(f.plot.is_empty());
        assert_eq!(f.setback_m.len(), 1);
        let mut many = BriefFacts::default();
        for _ in 0..5 {
            many.rooms.push(room(10, None, None));
        }
        assert_eq!(take_within_limits(&mut many).len(), 5);
        assert!(many.rooms.is_empty());
    }
}
