// SPDX-License-Identifier: AGPL-3.0-or-later
//! The limits of what one reply can state (`data/brief_limits.json`, PR 3.10): storeys,
//! the plot, setbacks, areas, the roof, the rooms and the budget. The same limits hold
//! for every reader of the words: the answer of the language model is repaired against
//! them, the `facts` of an outside agent are refused (`brief-facts-invalid`), and the
//! fallback leaves out what is beyond them and says so (`not_taken`), so that a number
//! read in the wrong unit asks the user again instead of reaching the model. From PR 3.11
//! the schema of the answer of the model carries them too ([`facts_schema`]).

use std::collections::BTreeSet;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sikkatu_llm::{schema_of, Problem};

use crate::facts::{BriefFacts, RoofPart};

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
    roof_edge_slope_deg: [f64; 2],
    roof_edge_m: [f64; 2],
    roof_overhang_m: [f64; 2],
    roof_top_m: [f64; 2],
    room_count: [f64; 2],
    room_floor: [f64; 2],
    room_area_m2: [f64; 2],
    glazing_share: [f64; 2],
    glazing_sides: [f64; 2],
    rooms_total: f64,
    budget_total: [f64; 2],
    storey_height_m: [f64; 2],
    occupants: [f64; 2],
    note_chars: usize,
}

fn limits() -> &'static Limits {
    static L: OnceLock<Limits> = OnceLock::new();
    L.get_or_init(|| {
        serde_json::from_str(include_str!("../../data/brief_limits.json"))
            .expect("data/brief_limits.json fits its type")
    })
}

impl Limits {
    /// The numbers said of a roof besides its slope: their limits and what they are called.
    fn roof(&self) -> [(RoofPart, [f64; 2], &'static str); 4] {
        [
            (
                RoofPart::EdgeSlopeDeg,
                self.roof_edge_slope_deg,
                "the slope along the edges, degrees,",
            ),
            (
                RoofPart::EdgeM,
                self.roof_edge_m,
                "the band along the edges of the roof, m,",
            ),
            (
                RoofPart::OverhangM,
                self.roof_overhang_m,
                "the overhang of the roof, m,",
            ),
            (RoofPart::TopM, self.roof_top_m, "the top of the roof, m,"),
        ]
    }
}

/// How short and how long a side round a plot may be, metres.
pub fn plot_m() -> [f64; 2] {
    limits().plot_m
}

/// Puts `range` on the number schema `v` (whole numbers for an integer, also one that may
/// be left out).
fn bound(v: &mut Value, range: [f64; 2]) {
    let whole = v["type"] == "integer"
        || v["type"]
            .as_array()
            .is_some_and(|t| t.iter().any(|x| x == "integer"));
    let n = |x: f64| if whole { json!(x as i64) } else { json!(x) };
    v["minimum"] = n(range[0]);
    v["maximum"] = n(range[1]);
}

/// The schema of the answer of the template `brief-parse` (PR 3.11): [`BriefFacts`] with
/// the limits of a reply on its numbers, so that the model knows them (a forced schema of
/// `anthropic` names them in words) and the check of the answer holds it to them. A
/// statement whose kind is shared by fields of other limits (`Said_double`) is written
/// out in its field.
pub fn facts_schema() -> Value {
    let l = limits();
    let mut s = schema_of::<BriefFacts>();
    let def = |s: &Value, name: &str| s["$defs"][name].clone();
    // The statements of one field: the value of the statement within `range`.
    let own = |s: &mut Value, field: &str, kind: &str, range: [f64; 2]| {
        let mut said = def(s, kind);
        bound(&mut said["properties"]["value"], range);
        s["properties"][field]["items"] = said;
    };
    own(&mut s, "levels_count", "Said_uint8", l.levels);
    own(&mut s, "setback_m", "Said_double", l.setback_m);
    own(&mut s, "total_area_m2", "Said_double", l.total_area_m2);
    own(&mut s, "storey_height_m", "Said_double", l.storey_height_m);
    own(&mut s, "occupants", "Said_uint8", l.occupants);
    // A note is a short wish, not a retelling.
    let mut note = def(&s, "Said_string");
    note["properties"]["value"]["maxLength"] = json!(l.note_chars);
    s["properties"]["notes"]["items"] = note;
    // Kinds of one field each: bounded where they are defined.
    let defs = &mut s["$defs"];
    bound(&mut defs["Plot"]["properties"]["width_m"], l.plot_m);
    bound(&mut defs["Plot"]["properties"]["depth_m"], l.plot_m);
    bound(
        &mut defs["FootprintSaid"]["properties"]["max_area_m2"],
        l.footprint_area_m2,
    );
    bound(
        &mut defs["FootprintSaid"]["properties"]["max_side_m"],
        l.footprint_side_m,
    );
    bound(
        &mut defs["RoofSaid"]["properties"]["slope_deg"],
        l.roof_slope_deg,
    );
    bound(
        &mut defs["BudgetSaid"]["properties"]["total"],
        l.budget_total,
    );
    bound(&mut defs["RoomSaid"]["properties"]["count"], l.room_count);
    bound(&mut defs["RoomSaid"]["properties"]["of_them"], l.room_count);
    bound(&mut defs["RoomSaid"]["properties"]["floor"], l.room_floor);
    bound(&mut defs["LinkSaid"]["properties"]["a_floor"], l.room_floor);
    bound(&mut defs["LinkSaid"]["properties"]["b_floor"], l.room_floor);
    bound(
        &mut defs["RoomSaid"]["properties"]["area_m2"],
        l.room_area_m2,
    );
    bound(
        &mut defs["GlazingSaid"]["properties"]["share"],
        l.glazing_share,
    );
    bound(
        &mut defs["GlazingSaid"]["properties"]["sides"],
        l.glazing_sides,
    );
    // Every group holds at least one room.
    s["properties"]["rooms"]["maxItems"] = json!(l.rooms_total as u64);
    s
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
        let more = it["value"]["more"].as_array();
        for (k, m) in more.into_iter().flatten().enumerate() {
            let part = l.roof().into_iter().find(|p| m["what"] == p.0.key());
            if let Some((_, range, what)) = part {
                // One said without its number says nothing: the model is asked for it.
                let n = m.get("n").unwrap_or(&Value::Bool(false));
                check(format!("/roof/{i}/value/more/{k}/n"), Some(n), range, what);
            }
        }
    }
    for (i, it) in items("budget") {
        let at = format!("/budget/{i}/value/total");
        check(at, it["value"].get("total"), l.budget_total, "the budget");
    }
    for (i, it) in items("storey_height_m") {
        let at = format!("/storey_height_m/{i}/value");
        check(
            at,
            it.get("value"),
            l.storey_height_m,
            "the height of a storey, m,",
        );
    }
    for (i, it) in items("occupants") {
        let at = format!("/occupants/{i}/value");
        check(at, it.get("value"), l.occupants, "the people in the house");
    }
    for (i, it) in items("links") {
        for end in ["a_floor", "b_floor"] {
            check(
                format!("/links/{i}/{end}"),
                it.get(end),
                l.room_floor,
                "a storey",
            );
        }
    }

    let mut total = 0.0;
    let mut both = Vec::new();
    for (i, it) in items("rooms") {
        check(
            format!("/rooms/{i}/count"),
            it.get("count"),
            l.room_count,
            "a group of rooms",
        );
        check(
            format!("/rooms/{i}/of_them"),
            it.get("of_them"),
            l.room_count,
            "a part of a group of rooms",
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
        let sides = it.get("glazing").and_then(|g| g.get("sides"));
        check(
            format!("/rooms/{i}/glazing/sides"),
            sides,
            l.glazing_sides,
            "the sides of a room with windows",
        );
        // A group without a count adds a room at most.
        total += it.get("count").and_then(Value::as_f64).unwrap_or(1.0);
        if it.get("count").is_some() && it.get("of_them").is_some() {
            both.push(i);
        }
    }
    for i in both {
        out.push(Problem::new(
            format!("/rooms/{i}/of_them"),
            "a group says either how many rooms there are (count) or how many of those \
             already counted it speaks of (of_them), not both",
        ));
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
    for (i, it) in items("notes") {
        let n = it["value"].as_str().map_or(0, |t| t.chars().count());
        if n > l.note_chars {
            out.push(Problem::new(
                format!("/notes/{i}/value"),
                format!("a note is at most {} characters, not {n}", l.note_chars),
            ));
        }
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
            count: Some(count),
            of_them: None,
            name: None,
            floor,
            area_m2: area,
            area_bound: None,
            ensuite: None,
            daylight: None,
            glazing: None,
            double_height: None,
            source: Quote::new("bedroom"),
        }
    }

    /// The statements an outside agent was able to pass before PR 3.10: each is beyond
    /// a limit now.
    /// The schema of the answer carries the limits of the file, field by field, and the
    /// forced schema of `anthropic` stays within what its API compiles.
    #[test]
    fn the_schema_of_the_answer_carries_the_limits() {
        let s = facts_schema();
        let at = |p: &str| s.pointer(p).cloned().unwrap_or(Value::Null);
        let range = |p: &str| (at(&format!("{p}/minimum")), at(&format!("{p}/maximum")));
        assert_eq!(
            range("/properties/levels_count/items/properties/value"),
            (json!(1), json!(3))
        );
        assert_eq!(
            range("/properties/setback_m/items/properties/value"),
            (json!(0.0), json!(100.0))
        );
        assert_eq!(
            range("/properties/total_area_m2/items/properties/value"),
            (json!(10.0), json!(2000.0))
        );
        assert_eq!(
            range("/$defs/RoofSaid/properties/slope_deg"),
            (json!(0.0), json!(60.0))
        );
        assert_eq!(
            range("/$defs/BudgetSaid/properties/total"),
            (json!(1.0), json!(1e13))
        );
        assert_eq!(
            range("/$defs/FootprintSaid/properties/max_side_m"),
            (json!(3.0), json!(200.0))
        );
        assert_eq!(
            range("/$defs/RoomSaid/properties/count"),
            (json!(1), json!(10))
        );
        assert_eq!(at("/properties/rooms/maxItems"), json!(40));
        // An answer beyond them breaks the schema itself.
        let v = json!({"setback_m": [{"value": 150.0, "source": {"kind": "user", "quote": "x"}}]});
        assert!(
            breaks_schema(&s, &v),
            "a setback of 150 m breaks the schema"
        );
        let v = json!({"setback_m": [{"value": 5.0, "source": {"kind": "user", "quote": "x"}}]});
        assert!(!breaks_schema(&s, &v));
        let forced =
            sikkatu_llm::forced_schema(sikkatu_llm::Format::Messages, &s).expect("within limits");
        assert!(
            forced.to_string().contains("[minimum 0.0, maximum 100.0]"),
            "{forced}"
        );
    }

    /// Whether `v` as the answer of the model breaks `schema`: the answer is served from a
    /// record through the client, which checks it against the schema of the request (and
    /// misses the record of its repair when it does not pass).
    fn breaks_schema(schema: &Value, v: &Value) -> bool {
        let mut req = sikkatu_llm::Request {
            task: sikkatu_llm::TaskClass::Extract,
            prompt_id: "brief-parse".into(),
            prompt_version: 1,
            system: String::new(),
            messages: Vec::new(),
            schema: Some(schema.clone()),
            temperature: 0.0,
            max_tokens: 1,
        };
        req.messages.push(sikkatu_llm::Message::user(v.to_string()));
        // A replay file with this answer, read back through the client.
        let d = std::env::temp_dir().join(format!("sikkatu-limits-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let rec = json!([{"key": req.key(), "task": "extract", "prompt_id": "brief-parse",
            "prompt_version": 1, "profile": "hand", "model": "hand",
            "request": req.to_record(), "response": {"text": v.to_string(), "json": v},
            "usage": {"input_tokens": 0, "output_tokens": 0}, "attempt": 1, "ts": "t"}]);
        let file = d.join("r.json");
        std::fs::write(&file, rec.to_string()).unwrap();
        let mut c =
            sikkatu_llm::LlmClient::new(sikkatu_llm::Mode::Replay(file), &d).expect("replay");
        let broken = c.structured::<BriefFacts>(req, &|_| Vec::new()).is_err();
        let _ = std::fs::remove_dir_all(&d);
        broken
    }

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
        // A group with both a count and a part of a count; a part of 20 (PR 3.12).
        let both = json!({"rooms": [{"kind": "bedroom", "count": 2, "of_them": 1,
                                     "source": {"kind": "user", "quote": "x"}},
                                    {"kind": "bedroom", "of_them": 20,
                                     "source": {"kind": "user", "quote": "x"}}]});
        let p = limit_problems(&both);
        let at: Vec<&str> = p.iter().map(|p| p.pointer.as_str()).collect();
        assert_eq!(at, ["/rooms/1/of_them", "/rooms/0/of_them"]);
        assert!(p[1].message.contains("not both"), "{}", p[1].message);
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
