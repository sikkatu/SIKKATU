// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the numbers of a pack say of one another: a capacity index is ten times the kilowatts,
//! the pipes of a table grow with what flows through them and leave no capacity without a size, a
//! refrigerant tube is one of those that are made. None of this is an error of the pack, a maker
//! may have his reasons: it is shown to the person who compares it with the document.
//!
//! And what is not there ([`missing`]): what a system cannot be designed without. Nobody makes a
//! number up for it.

use serde_json::Value as Json;

use crate::doc::Doc;
use crate::kinds::{data, Checks, Kind, Part, Type};
use crate::pack::Pack;
use crate::read::{path_of, Candidate, Item};
use crate::take::{key_of, Record, Value};

/// A refrigerant tube nobody makes.
pub const SIZE: &str = "vendor-size";
/// The rows of a table leave a gap, or two of them are for one thing.
pub const GAP: &str = "vendor-gap";
/// A number falls where it should grow.
pub const FALLS: &str = "vendor-falls";
/// The capacity index is not that of the capacity.
pub const INDEX: &str = "vendor-index";
/// The cooling is not that of the horse powers of the name.
pub const POWER: &str = "vendor-hp";

fn item(path: String, code: &str, values: &[&Value]) -> Item {
    let one = |v: &&Value| Candidate {
        v: v.v.clone(),
        src: v.src.clone(),
        q: v.q.clone(),
        by: Vec::new(),
    };
    Item {
        path,
        code: code.to_string(),
        values: values.iter().map(one).collect(),
    }
}

fn number(record: &Record, field: &str) -> Option<f64> {
    record.get(field)?.v.as_f64()
}

/// The kinds whose pipes are of refrigerant.
fn of_refrigerant(kind: Kind) -> bool {
    use Kind::{VrfDesign, VrfHydro, VrfIndoor, VrfMs, VrfOutdoor};
    [VrfOutdoor, VrfIndoor, VrfHydro, VrfMs, VrfDesign].contains(&kind)
}

/// The fields of a record that are diameters of refrigerant pipes.
fn is_tube(field: &str) -> bool {
    let tube = ["liquid_mm", "gas_mm", "gas_low_mm", "gas_high_mm"];
    let of_box = field.starts_with("out_") || field.starts_with("in_");
    tube.contains(&field)
        || (of_box && field.ends_with("_mm"))
        || ["from_mm", "to_mm"].contains(&field)
}

/// What the numbers say of one another.
pub fn odd(pack: &Pack) -> Vec<Item> {
    let checks = &data().checks;
    let mut out = Vec::new();
    for (name, records) in &pack.parts {
        let part = pack
            .kind
            .spec()
            .parts
            .get(name)
            .expect("a part of its kind");
        for r in records {
            let path = |field: &str| path_of(name, &key_of(part, r), field);
            if of_refrigerant(pack.kind) {
                for (field, v) in r.iter().filter(|(f, _)| is_tube(f)) {
                    let all: Vec<f64> = match &v.v {
                        Json::Array(all) => all.iter().filter_map(Json::as_f64).collect(),
                        v => v.as_f64().into_iter().collect(),
                    };
                    let known = |d: &f64| checks.tube_mm.iter().any(|t| (t - d).abs() < 0.11);
                    if !all.iter().all(known) {
                        out.push(item(path(field), SIZE, &[v]));
                    }
                }
            }
            out.extend(power(checks, r, &path));
        }
        if !part.chart.is_empty() {
            out.extend(lines(name, part, records));
        } else if !part.matrix {
            out.extend(rows(name, part, records));
        }
    }
    out
}

/// Where a line of a chart is on its lower scale at no level difference.
fn across(line: &Value) -> Option<f64> {
    let point = |p: &Json| Some((p.get(0)?.as_f64()?, p.get(1)?.as_f64()?));
    let all: Vec<(f64, f64)> = line
        .v
        .as_array()?
        .iter()
        .map(point)
        .collect::<Option<_>>()?;
    if let Some((x, _)) = all.iter().find(|(_, y)| *y == 0.0) {
        return Some(*x);
    }
    let through = all.windows(2).find(|w| (w[0].1 > 0.0) != (w[1].1 > 0.0));
    let ((x, y), (u, v)) = through
        .map(|w| (w[0], w[1]))
        .or(Some((*all.first()?, *all.get(1)?)))?;
    (y != v).then(|| x + (u - x) * y / (y - v))
}

/// The lines of a chart: the less is left, the longer the pipe is.
fn lines(name: &str, part: &Part, records: &[Record]) -> Vec<Item> {
    let mut all: Vec<(String, f64, f64, &Record)> = Vec::new();
    for r in records {
        let place = r.get("line").and_then(across);
        let mode = r
            .get("mode")
            .and_then(|m| m.v.as_str())
            .unwrap_or_default()
            .to_string();
        if let (Some(x), Some(rate)) = (place, number(r, "rate")) {
            all.push((mode, rate, x, r));
        }
    }
    all.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.total_cmp(&a.1)));
    let falls = all
        .windows(2)
        .filter(|w| w[0].0 == w[1].0 && w[1].2 <= w[0].2);
    falls
        .map(|w| {
            let path = path_of(name, &key_of(part, w[1].3), "line");
            item(path, FALLS, &[&w[0].3["line"], &w[1].3["line"]])
        })
        .collect()
}

/// The index and the horse powers of a unit beside its kilowatts.
fn power(checks: &Checks, r: &Record, path: &dyn Fn(&str) -> String) -> Vec<Item> {
    let kw = ["cooling_kw", "heat_kw"]
        .iter()
        .find_map(|f| number(r, f).map(|v| (*f, v)));
    let Some((field, kw)) = kw else {
        return Vec::new();
    };
    let off = |v: f64, of: f64| (v - of).abs() > checks.near * of;
    let mut out = Vec::new();
    if let Some(i) = number(r, "index").filter(|i| off(*i, kw * checks.index_per_kw)) {
        let _ = i;
        out.push(item(path("index"), INDEX, &[&r["index"], &r[field]]));
    }
    // The smallest units are named by a rounded power.
    if let Some(hp) = number(r, "hp").filter(|hp| *hp >= 8.0 && off(kw / hp, checks.kw_per_hp)) {
        let _ = hp;
        out.push(item(path("hp"), POWER, &[&r["hp"], &r[field]]));
    }
    out
}

/// Where a row begins and ends, and whether its ends are in it.
#[derive(Clone, Copy)]
struct Ends {
    from: Option<f64>,
    /// Whether `from` itself is of the row.
    at_from: bool,
    to: Option<f64>,
    at_to: bool,
}

fn ends(v: &Json) -> Option<Ends> {
    let o = v.as_object()?;
    let of = |n: &str| o.get(n).and_then(Json::as_f64);
    Some(Ends {
        from: of("from").or(of("above")),
        at_from: o.contains_key("from"),
        to: of("to").or(of("below")),
        at_to: o.contains_key("to"),
    })
}

/// A table whose rows are for more and more of something: no gap between two of them, and
/// nothing in them falls.
fn rows(name: &str, part: &Part, records: &[Record]) -> Vec<Item> {
    let mut out = Vec::new();
    let axis = part.key.iter().find(|k| {
        let kind = part.fields.get(k).map(|f| f.kind);
        kind == Some(Type::Span) || (kind == Some(Type::Number) && part.key.len() == 1)
    });
    let spans: Vec<&String> = part
        .key
        .iter()
        .filter(|k| part.fields.get(k).is_some_and(|f| f.kind == Type::Span))
        .collect();
    // A table for each of the other parts of the key: of the main pipe, of the branches.
    let mut groups: Vec<(String, Vec<&Record>)> = Vec::new();
    for r in records {
        let others: Vec<String> = part
            .key
            .iter()
            .filter(|k| Some(*k) != axis && !spans.contains(k))
            .map(|k| r.get(k).map(|v| v.v.to_string()).unwrap_or_default())
            .collect();
        let which = spans.iter().position(|k| r.contains_key(*k));
        let group = format!("{} {which:?}", others.join(" "));
        match groups.iter_mut().find(|(g, _)| *g == group) {
            Some((_, all)) => all.push(r),
            None => groups.push((group, vec![r])),
        }
    }
    let begin = |r: &Record| -> Option<(f64, Option<Ends>)> {
        for k in &spans {
            if let Some(v) = r.get(*k) {
                let e = ends(&v.v)?;
                return Some((e.from.or(e.to.map(|t| t - 1e6))?, Some(e)));
            }
        }
        let k = axis?;
        Some((number(r, k)?, None))
    };
    for (_, group) in groups {
        let mut all: Vec<(f64, Option<Ends>, &Record)> = group
            .into_iter()
            .filter_map(|r| begin(r).map(|(v, e)| (v, e, r)))
            .collect();
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        for w in all.windows(2) {
            let ((_, a, x), (_, b, y)) = (&w[0], &w[1]);
            let path = |field: &str| path_of(name, &key_of(part, y), field);
            if let (Some(a), Some(b)) = (a, b) {
                let span = spans
                    .iter()
                    .find(|k| y.contains_key(**k))
                    .expect("it has its ends by it");
                if !follows(*a, *b) {
                    out.push(item(path(span), GAP, &[&x[*span], &y[*span]]));
                }
            }
            for (field, f) in part.fields.iter() {
                let grows = is_tube(field)
                    || ["kg_m", "l_m", "wall_mm", "level_m", "dry_mm", "humid_mm"].contains(&field);
                if !grows
                    || !f
                        .of
                        .as_deref()
                        .is_some_and(|q| ["mm", "kg_m", "l_m", "m"].contains(&q))
                {
                    continue;
                }
                let both = number(x, field).zip(number(y, field));
                if both.is_some_and(|(u, v)| v < u) {
                    out.push(item(path(field), FALLS, &[&x[field], &y[field]]));
                }
            }
        }
    }
    out
}

/// Whether the row `b` begins where `a` ends. Whole numbers may step by one: 14-16, then 18, is
/// how horse powers go.
fn follows(a: Ends, b: Ends) -> bool {
    let (Some(end), Some(start)) = (a.to, b.from) else {
        return false;
    };
    match a.at_to && b.at_from {
        true => start > end && start - end <= 2.0,
        false => start == end && (a.at_to || b.at_from),
    }
}

/// What a system cannot be designed without and this pack has not, by its path. `must` are those
/// without which its own records say nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Missing {
    pub must: Vec<String>,
    pub need: Vec<String>,
}

/// Whether a record of the part `items` is a set of several units. The papers tell of both in one
/// table, and what of a set is not there its units have.
pub fn is_set(pack: &Pack, r: &Record) -> bool {
    let several = |c: &Record| {
        let modules = c.get("modules").and_then(|v| v.v.as_array());
        number(c, "units").is_some_and(|n| n > 1.0) || modules.is_some_and(|m| m.len() > 1)
    };
    let model = |r: &Record| r.get("model").map(|v| v.v.clone());
    let hp = number(r, "hp");
    let sets = pack.records("combinations");
    let alone = || sets.iter().any(|c| !several(c) && number(c, "hp") == hp);
    sets.iter().filter(|c| several(c)).any(|c| match model(c) {
        Some(own) => Some(own) == model(r),
        None => hp.is_some() && number(c, "hp") == hp && !alone(),
    })
}

pub fn missing(pack: &Pack) -> Missing {
    let spec = pack.kind.spec();
    let mut out = Missing::default();
    for (name, part) in spec.parts.iter() {
        let records = pack.records(name);
        if records.is_empty() && part.need {
            out.need.push(name.to_string());
        }
        let whole = |r: &&Record| name != "items" || !is_set(pack, r);
        for r in records.iter().filter(whole) {
            let key = key_of(part, r);
            for (field, f) in part.fields.iter().filter(|(_, f)| f.need) {
                let has = r.contains_key(field)
                    || r.keys()
                        .any(|k| k.strip_prefix(field).is_some_and(|k| k.starts_with('.')));
                if !has {
                    let path = path_of(name, &key, field);
                    if f.must { &mut out.must } else { &mut out.need }.push(path);
                }
            }
        }
    }
    out
}

/// How the values of a figure name it: `figure 2-9.1` of `Figure 2-9.1: Rate of change`.
pub fn figure(title: &str) -> String {
    let number = title
        .split_whitespace()
        .take(3)
        .find(|w| w.starts_with(|c: char| c.is_ascii_digit()));
    let own = |c: char| c.is_ascii_alphanumeric() || "-.\u{2013}".contains(c);
    let number: String = number
        .unwrap_or_default()
        .chars()
        .take_while(|c| own(*c))
        .collect();
    let number = number.trim_end_matches(['.', '-']);
    match (1..12).contains(&number.len()) {
        true => format!("figure {number}"),
        false => "figure".to_string(),
    }
}

/// A curve a document draws and does not write out.
pub fn curves(kind: Kind, doc: &Doc) -> Vec<Candidate> {
    let of = |(name, page, title): (&str, u32, String)| Candidate {
        v: Json::from(name),
        src: format!("{}:{page}:{}", doc.id, figure(&title)),
        q: title,
        by: Vec::new(),
    };
    doc.curves(kind.spec()).into_iter().map(of).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack::{Source, Status};
    use serde_json::json;
    use sikkatu_model::sha256_hex;

    fn pack(kind: Kind, part: &str, rows: &[&[(&str, Json)]]) -> Pack {
        let value = |v: &Json| Value {
            v: v.clone(),
            src: "d1:1:#1".into(),
            q: String::new(),
            when: None,
            also: Vec::new(),
        };
        let record = |r: &&[(&str, Json)]| {
            r.iter()
                .map(|(k, v)| (k.to_string(), value(v)))
                .collect::<Record>()
        };
        let of = |name: &str| {
            if name == part {
                rows.iter().map(record).collect()
            } else {
                Vec::new()
            }
        };
        Pack {
            pack: "a".into(),
            kind,
            status: Status::Draft,
            maker: "A".into(),
            series: "B".into(),
            sources: vec![Source {
                id: "d1".into(),
                file: "a.pdf".into(),
                sha256: sha256_hex(b""),
                edition: None,
                pages: 1,
            }],
            parts: kind
                .spec()
                .parts
                .names()
                .map(|n| (n.to_string(), of(n)))
                .collect(),
            history: Vec::new(),
            confirmed: None,
        }
    }

    fn codes(p: &Pack) -> Vec<(String, String)> {
        odd(p).into_iter().map(|i| (i.code, i.path)).collect()
    }

    fn is(all: &[(&str, &str)]) -> Vec<(String, String)> {
        all.iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect()
    }

    #[test]
    fn pipes_grow_and_leave_no_gap() {
        let row = |from: f64, below: f64, liquid: f64| {
            vec![
                ("place", json!("main")),
                ("index", json!({"from": from, "below": below})),
                ("liquid_mm", json!(liquid)),
            ]
        };
        let good = [row(168.0, 224.0, 9.53), row(224.0, 330.0, 12.7)];
        let rows: Vec<&[(&str, Json)]> = good.iter().map(|r| &r[..]).collect();
        assert!(codes(&pack(Kind::VrfDesign, "pipes", &rows)).is_empty());
        let bad = [
            row(168.0, 224.0, 12.7),
            row(230.0, 330.0, 9.53),
            row(330.0, 400.0, 13.0),
        ];
        let rows: Vec<&[(&str, Json)]> = bad.iter().map(|r| &r[..]).collect();
        let want = is(&[
            (SIZE, "pipes/main,330..400/liquid_mm"),
            (GAP, "pipes/main,230..330/index"),
            (FALLS, "pipes/main,230..330/liquid_mm"),
        ]);
        assert_eq!(codes(&pack(Kind::VrfDesign, "pipes", &rows)), want);
    }

    #[test]
    fn an_index_is_ten_times_the_kilowatts() {
        let unit = |hp: f64, kw: f64, index: f64| {
            vec![
                ("hp", json!(hp)),
                ("cooling_kw", json!(kw)),
                ("index", json!(index)),
                ("model", json!("MV6-R252")),
            ]
        };
        let good = unit(8.0, 22.4, 224.0);
        assert!(codes(&pack(Kind::VrfOutdoor, "items", &[&good[..]])).is_empty());
        let bad = unit(8.0, 25.2, 224.0);
        let want = is(&[
            (INDEX, "items/MV6-R252/index"),
            (POWER, "items/MV6-R252/hp"),
        ]);
        assert_eq!(codes(&pack(Kind::VrfOutdoor, "items", &[&bad[..]])), want);
    }

    #[test]
    fn a_longer_pipe_leaves_less() {
        let line = |rate: f64, points: Json| -> Vec<(&'static str, Json)> {
            vec![
                ("mode", json!("cooling")),
                ("rate", json!(rate)),
                ("line", points),
            ]
        };
        let good = line(0.98, json!([[17, 17], [21, -21]]));
        let next = line(0.9, json!([[64, 64], [78, -78]]));
        let slip = line(0.88, json!([[7, 7], [9, -9]]));
        let p = pack(Kind::VrfOutdoor, "length", &[&good, &next]);
        assert_eq!(odd(&p), Vec::new());
        let p = pack(Kind::VrfOutdoor, "length", &[&good, &next, &slip]);
        let found = odd(&p);
        assert_eq!(
            (found.len(), &found[0].path[..]),
            (1, "length/cooling,0.88/line")
        );
        assert_eq!(found[0].code, FALLS);
    }

    #[test]
    fn what_is_not_there_is_named() {
        let tank = [
            ("model", json!("SBB 300")),
            ("volume_l", json!(281)),
            ("coil_m2", json!(3.1)),
            ("coil_kw", json!(20)),
        ];
        let m = missing(&pack(Kind::Tank, "items", &[&tank[..]]));
        assert!(m.must.is_empty());
        assert_eq!(
            m.need,
            [
                "items/SBB 300/bar",
                "items/SBB 300/max_c",
                "items/SBB 300/weight_kg"
            ]
        );
        let m = missing(&pack(Kind::Tank, "items", &[&tank[..2]]));
        assert_eq!(m.must, ["items/SBB 300/coil_m2"]);
        assert_eq!(missing(&pack(Kind::Tank, "items", &[])).need, ["items"]);
        let m = missing(&pack(Kind::VrfOutdoor, "items", &[]));
        assert!(m.need.contains(&"length".to_string()));
    }

    /// A set of two units in the table of the units: what it weighs its units say. A single unit of
    /// as many horse powers is one all the same.
    #[test]
    fn a_set_among_the_units_is_asked_for_nothing() {
        let unit = |model: &str, hp: i64| vec![("model", json!(model)), ("hp", json!(hp))];
        let set = |model: Option<&str>, hp: i64, of: Json| {
            let model = model.map(|m| ("model", json!(m)));
            let own = [("hp", json!(hp)), ("modules", of)];
            model.into_iter().chain(own).collect::<Vec<_>>()
        };
        let weighs = |sets: &[Vec<(&'static str, Json)>]| {
            let (a, b) = (unit("MV6-R280", 10), unit("MV6-R560", 20));
            let mut p = pack(Kind::VrfOutdoor, "items", &[&a, &b]);
            let sets: Vec<&[(&'static str, Json)]> = sets.iter().map(|s| &s[..]).collect();
            let other = pack(Kind::VrfOutdoor, "combinations", &sets);
            for (name, records) in other.parts {
                if name == "combinations" {
                    let own = p.parts.iter_mut().find(|(n, _)| *n == name);
                    own.unwrap().1 = records;
                }
            }
            let need = missing(&p).need;
            need.iter().filter(|p| p.ends_with("weight_kg")).count()
        };
        let one = set(Some("MV6-R280"), 10, json!([10]));
        assert_eq!(weighs(&[]), 2);
        assert_eq!(weighs(std::slice::from_ref(&one)), 2);
        assert_eq!(
            weighs(&[one.clone(), set(Some("MV6-R560"), 20, json!([10, 10]))]),
            1
        );
        // The sets have no names of their own.
        assert_eq!(weighs(&[one.clone(), set(None, 20, json!([10, 10]))]), 1);
        let alone = set(None, 20, json!([20]));
        assert_eq!(weighs(&[one, set(None, 20, json!([10, 10])), alone]), 2);
    }
}
