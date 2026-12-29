// SPDX-License-Identifier: AGPL-3.0-or-later
//! A choice in words, for the user (PR 8.5): by what the machines were chosen, every candidate
//! with what stands outside, where, and what hangs in each room, what one has to know of it, what
//! did not work out and why; and why one machine is the one it is.
//!
//! The words are in `data/texts_<lang>.json`, object `vrf`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sikkatu_model::lang::{list_sep, num, object, ByLang, TextFile};
use sikkatu_model::mep::{ByLoads, Chosen, Equipment, EquipmentKind, UnitForm};
use sikkatu_model::vrf::{Candidate, Note, Place, Refused, UnitAt, VrfChoice};
use sikkatu_model::{NetId, Project, SpcId};

#[derive(Deserialize)]
struct Explained {
    unit: String,
    outdoor: String,
    index: String,
    preliminary: String,
}

#[derive(Deserialize)]
struct Words {
    forms: BTreeMap<UnitForm, String>,
    kinds: BTreeMap<String, String>,
    why: BTreeMap<String, String>,
    by: String,
    preliminary: String,
    looks: BTreeMap<String, String>,
    splits: BTreeMap<String, String>,
    title: String,
    outdoor: String,
    place: String,
    place_quiet: String,
    place_said: String,
    other_places: String,
    other_place: String,
    sides: BTreeMap<String, String>,
    boxes: String,
    #[serde(rename = "box")]
    one_box: String,
    unit: String,
    rooms: String,
    room: String,
    same_head: String,
    refused_head: String,
    times: String,
    sound: String,
    strip: String,
    ceiling: String,
    notes: BTreeMap<String, String>,
    refused: BTreeMap<String, String>,
    explain: Explained,
}

fn words() -> &'static Words {
    static W: ByLang<Words> = ByLang::new();
    object(TextFile::Texts, "vrf", &W)
}

fn fill(text: &str, vars: &[(&str, String)]) -> String {
    let one = |t: String, (k, v): &(&str, String)| t.replace(&format!("{{{k}}}"), v);
    vars.iter().fold(text.to_string(), one)
}

fn kw(w: i64) -> String {
    num(w as f64 / 1000.0)
}

/// To the hundredth, as heights and the gas in the air are told.
fn fine(v: f64) -> String {
    let r = format!("{v:.2}");
    match num(0.1).contains(',') {
        true => r.replace('.', ","),
        false => r,
    }
}

/// Metres of so many millimetres.
fn metres(mm: f64) -> String {
    fine(mm / 1000.0)
}

fn name(p: &Project, id: &SpcId) -> String {
    let s = p.arch.spaces.iter().find(|s| &s.id == id);
    s.map_or_else(|| id.to_string(), |s| s.name.clone())
}

fn word(of: &BTreeMap<String, String>, key: &str) -> String {
    of.get(key).cloned().unwrap_or_else(|| key.to_string())
}

/// What an indoor unit looks like, in words.
pub fn form(f: UnitForm) -> String {
    words().forms.get(&f).cloned().unwrap_or_default()
}

/// Why the kinds of units are not for a room, in one line.
pub(super) fn reasons(all: &[Value]) -> String {
    let w = words();
    let one = |r: &Value| {
        let kind = word(&w.kinds, r["kind"].as_str().unwrap_or_default());
        let m = |k: &str| metres(r[k].as_f64().unwrap_or_default());
        let vars = [
            ("kind", kind),
            ("would", m("would_mm")),
            ("least", m("least_mm")),
        ];
        fill(&word(&w.why, r["why"].as_str().unwrap_or_default()), &vars)
    };
    let mut lines: Vec<String> = Vec::new();
    // Kinds that sound alike and fail alike are said once.
    for l in all.iter().map(one) {
        if !lines.contains(&l) {
            lines.push(l);
        }
    }
    lines.join("; ")
}

/// Something the user has to know, in words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Said {
    pub text: String,
    /// It speaks against the candidate.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub warns: bool,
}

/// A candidate in words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ToldCandidate {
    pub id: String,
    pub title: String,
    /// How many places there are for its first outdoor unit.
    pub places: usize,
    /// What stands outside, where, and the boxes.
    pub lines: Vec<String>,
    /// What hangs in the rooms.
    pub rooms: Vec<String>,
    pub notes: Vec<Said>,
}

/// Notes that say the same of several rooms, as one: the rooms, and every number from its least to
/// its most.
struct Alike<'a> {
    what: &'a str,
    warns: bool,
    rooms: Vec<&'a SpcId>,
    numbers: BTreeMap<&'a str, [f64; 2]>,
}

/// What speaks against a candidate first, then the rest, in the order it was found.
fn alike(notes: &[Note]) -> Vec<Alike<'_>> {
    let mut out: Vec<Alike> = Vec::new();
    for warns in [true, false] {
        for n in notes.iter().filter(|n| n.warns == warns) {
            // A low ceiling is told in numbers, a wall too short is not.
            let same = |a: &&mut Alike| {
                let low = |has: bool| has == n.numbers.contains_key("would");
                a.what == n.what && a.warns == warns && low(a.numbers.contains_key("would"))
            };
            let own = out.iter_mut().find(same);
            let to = match own {
                Some(a) => a,
                None => {
                    out.push(Alike {
                        what: &n.what,
                        warns,
                        rooms: Vec::new(),
                        numbers: BTreeMap::new(),
                    });
                    out.last_mut().expect("just put there")
                }
            };
            if let Some(room) = n.room.as_ref().filter(|r| !to.rooms.contains(r)) {
                to.rooms.push(room);
            }
            for (k, v) in &n.numbers {
                let ends = to.numbers.entry(k).or_insert([*v, *v]);
                *ends = [ends[0].min(*v), ends[1].max(*v)];
            }
        }
    }
    out
}

fn note(p: &Project, n: &Alike) -> Said {
    let w = words();
    let low = n.numbers.contains_key("would");
    let key = match (n.what, low) {
        (k @ ("other_form" | "wish_unmet"), true) => format!("{k}_low"),
        // How weakly a unit works is told by its own papers, or by those of others like it.
        ("night", _) if n.numbers.contains_key("about") => "night_about".to_string(),
        (k, _) => k.to_string(),
    };
    let rooms: Vec<String> = n.rooms.iter().map(|id| name(p, id)).collect();
    let mut vars = vec![("name", rooms.join(list_sep()))];
    for (k, ends) in &n.numbers {
        let text = |v: f64| match *k {
            "would" | "least" if low => metres(v),
            // An index is told as what it stands for: hundreds of watts.
            "index" | "least" => num(v / 10.0),
            "front_mm" | "back_mm" | "w_mm" | "d_mm" => num(v / 1000.0),
            "kg_m3" => fine(v),
            "limit" if key == "gas" => fine(v),
            "pct" | "db" => format!("{}", v.round() as i64),
            // How much of the time is not known to a per cent.
            "run_pct" | "all_pct" => format!("{}", 5 * (v / 5.0).round() as i64),
            _ => num(v),
        };
        let name = match *k {
            "front_mm" => "front",
            "back_mm" => "back",
            "w_mm" => "w",
            "d_mm" => "d",
            "run_pct" => "run",
            "all_pct" => "all",
            k => k,
        };
        let (a, b) = (text(ends[0]), text(ends[1]));
        vars.push((name, if a == b { a } else { format!("{a}\u{2013}{b}") }));
    }
    let mut text = word(&w.notes, &key);
    // With the other rooms on at night the unit has more to do.
    if let Some([least, _]) = n.numbers.get("all_pct") {
        let more = if *least < 95.0 {
            "night_all"
        } else {
            "night_all_on"
        };
        text.push_str(&word(&w.notes, more));
    }
    Said {
        text: fill(&text, &vars),
        warns: n.warns,
    }
}

fn side(place: &Place) -> String {
    word(&words().sides, place.side.as_deref().unwrap_or_default())
}

/// The units of a room as they are told of: alike, so many of them.
struct InRoom<'a> {
    room: &'a SpcId,
    form: UnitForm,
    model: &'a str,
    n: i64,
    chosen: &'a Chosen,
    sound_db: Option<[f64; 2]>,
    /// The lowest ceiling under them, mm over the floor.
    ceiling_mm: Option<i64>,
}

/// The units of a room in one line.
fn room_line(p: &Project, u: &InRoom) -> String {
    let w = words();
    let times = match u.n > 1 {
        true => fill(&w.times, &[("n", u.n.to_string())]),
        false => String::new(),
    };
    let sound = u.sound_db.map(|[low, high]| {
        let vars = [("low", num(low)), ("high", num(high))];
        fill(&w.sound, &vars)
    });
    let ceiling = u.ceiling_mm.map(|mm| {
        let text = match u.form {
            UnitForm::Duct => &w.strip,
            _ => &w.ceiling,
        };
        fill(text, &[("m", metres(mm as f64))])
    });
    let vars = [
        ("name", name(p, u.room)),
        ("form", form(u.form)),
        ("model", u.model.to_string()),
        ("n", times),
        ("gives", kw(u.chosen.gives_w * u.n)),
        ("need", kw(u.chosen.need_w * u.n)),
        ("sound", sound.unwrap_or_default()),
        ("ceiling", ceiling.unwrap_or_default()),
    ];
    fill(&w.unit, &vars)
}

/// An outdoor unit and what hangs on it, in one line.
fn outdoor_line(system: &str, models: &[&str], c: &Chosen, units: usize) -> String {
    let ratio = c.of_system.as_ref().map(|x| x.ratio_pct.0.round() as i64);
    let vars = [
        ("system", system.to_string()),
        ("models", models.join(" + ")),
        ("gives", kw(c.gives_w)),
        ("need", kw(c.need_w)),
        ("units", units.to_string()),
        ("ratio", ratio.map(|r| r.to_string()).unwrap_or_default()),
    ];
    fill(&words().outdoor, &vars)
}

/// The air conditioners a house has, in words.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct ToldMachines {
    /// A line for each outdoor unit.
    pub lines: Vec<String>,
    /// A line for each room.
    pub rooms: Vec<String>,
    /// What each of the machines is, by its id.
    pub each: BTreeMap<String, String>,
}

/// The air conditioners of `p`: those somebody has put there by hand are told of by their names
/// alone.
pub fn machines(p: &Project) -> ToldMachines {
    let mut out = ToldMachines::default();
    let of = |net: &NetId, kind: EquipmentKind| -> Vec<&Equipment> {
        let all = p.mep.equipment.iter();
        all.filter(|e| e.kind == kind && e.net.as_ref() == Some(net))
            .collect()
    };
    for e in &p.mep.equipment {
        if matches!(
            e.kind,
            EquipmentKind::Odu | EquipmentKind::Idu | EquipmentKind::Ms
        ) {
            let word = crate::explain::device_word(e);
            let own = e.model.as_deref().unwrap_or_default();
            out.each
                .insert(e.id.to_string(), format!("{word} {own}").trim().to_string());
        }
    }
    for net in &p.mep.nets {
        let (outdoor, indoor) = (
            of(&net.id, EquipmentKind::Odu),
            of(&net.id, EquipmentKind::Idu),
        );
        let models: Vec<&str> = outdoor.iter().filter_map(|e| e.model.as_deref()).collect();
        if let Some(c) = outdoor.iter().find_map(|e| e.chosen.as_ref()) {
            let line = outdoor_line(net.name(), &models, c, indoor.len());
            for e in &outdoor {
                out.each.insert(e.id.to_string(), line.clone());
            }
            out.lines.push(line);
        }
        let mut seen: Vec<&SpcId> = Vec::new();
        for e in &indoor {
            let (Some(room), Some(form), Some(model), Some(chosen)) =
                (&e.room, e.form, &e.model, &e.chosen)
            else {
                continue;
            };
            let one = |n: i64| InRoom {
                room,
                form,
                model,
                n,
                chosen,
                sound_db: None,
                ceiling_mm: None,
            };
            out.each.insert(e.id.to_string(), room_line(p, &one(1)));
            if !seen.contains(&room) {
                seen.push(room);
                let n = indoor.iter().filter(|x| x.room == e.room).count();
                out.rooms.push(room_line(p, &one(n as i64)));
            }
        }
    }
    out
}

/// What a candidate is called.
pub fn title(c: &Candidate) -> String {
    let w = words();
    let vars = [
        ("n", c.id.trim_start_matches('c').to_string()),
        ("look", word(&w.looks, c.look.as_str())),
        ("split", word(&w.splits, c.split.as_str())),
    ];
    fill(&w.title, &vars)
}

/// A candidate in words.
pub fn candidate(p: &Project, c: &Candidate) -> ToldCandidate {
    let w = words();
    let mut lines = Vec::new();
    let mut rooms = Vec::new();
    for s in &c.systems {
        let o = &s.outdoor;
        let models: Vec<&str> = o.modules.iter().map(String::as_str).collect();
        lines.push(outdoor_line(&s.name, &models, &o.chosen, s.units.len()));
        if let Some(first) = o.places.first() {
            let vars = |place: &Place| {
                [
                    ("side", side(place)),
                    ("m", num(place.window_m.unwrap_or_default())),
                    (
                        "db",
                        format!("{}", place.window_db.unwrap_or_default().round() as i64),
                    ),
                ]
            };
            let text = match (first.said, first.window_db) {
                (true, _) => &w.place_said,
                (false, Some(_)) => &w.place,
                (false, None) => &w.place_quiet,
            };
            lines.push(fill(text, &vars(first)));
            let others = o.places.iter().enumerate().skip(1);
            let others: Vec<String> = others
                .map(|(i, place)| {
                    let mut all = vars(place).to_vec();
                    all.push(("n", (i + 1).to_string()));
                    fill(&w.other_place, &all)
                })
                .collect();
            if !others.is_empty() {
                lines.push(fill(&w.other_places, &[("list", others.join("; "))]));
            }
        }
        if !s.boxes.is_empty() {
            let one = |b: &sikkatu_model::vrf::BoxAt| {
                let room = b.room.as_ref().map(|id| name(p, id)).unwrap_or_default();
                let vars = [
                    ("model", b.model.clone()),
                    ("room", room),
                    ("ceiling", metres(b.ceiling_mm as f64)),
                ];
                fill(&w.one_box, &vars)
            };
            let all: Vec<String> = s.boxes.iter().map(one).collect();
            lines.push(fill(&w.boxes, &[("list", all.join("; "))]));
        }
        let mut seen: Vec<&SpcId> = Vec::new();
        for u in &s.units {
            if seen.contains(&&u.room) {
                continue;
            }
            seen.push(&u.room);
            let all: Vec<&UnitAt> = s.units.iter().filter(|x| x.room == u.room).collect();
            let line = InRoom {
                room: &u.room,
                form: u.form,
                model: &u.model,
                n: all.len() as i64,
                chosen: &u.chosen,
                sound_db: u.sound_db,
                ceiling_mm: all.iter().filter_map(|u| u.ceiling_mm).min(),
            };
            rooms.push(room_line(p, &line));
        }
    }
    let notes = alike(&c.notes)
        .iter()
        .map(|n| note(p, n))
        .collect::<Vec<_>>();
    let issues = c.issues.iter().map(|i| Said {
        text: i.message.clone(),
        warns: true,
    });
    ToldCandidate {
        id: c.id.clone(),
        title: title(c),
        places: c.systems.first().map_or(0, |s| s.outdoor.places.len()),
        lines,
        rooms,
        notes: issues.chain(notes).collect(),
    }
}

/// By what a choice was made: the first lines of it.
pub fn head(choice: &VrfChoice, house_w: i64) -> Vec<String> {
    let w = words();
    let a = &choice.airs;
    let vars = [
        ("kw", kw(house_w)),
        ("out", num(a.outside_c)),
        ("in", num(a.inside_c)),
        ("rh", num(a.rh_pct)),
    ];
    let mut out = vec![fill(&w.by, &vars)];
    if choice.loads.preliminary {
        out.push(w.preliminary.clone());
    }
    out
}

/// A whole choice as it is said to the user, line by line: by what it was made, every candidate
/// with what hangs in the rooms and what speaks against it, and what did not work out.
pub fn whole(p: &Project, choice: &VrfChoice, house_w: i64) -> Vec<String> {
    let w = words();
    let mut out = head(choice, house_w);
    let all: Vec<ToldCandidate> = choice.candidates.iter().map(|c| candidate(p, c)).collect();
    // What is so whichever way is taken is said once.
    let everywhere = |n: &Said| all.len() > 1 && all.iter().all(|t| t.notes.contains(n));
    let same: Vec<String> = match all.first() {
        Some(t) => t
            .notes
            .iter()
            .filter(|n| everywhere(n))
            .map(|n| n.text.clone())
            .collect(),
        None => Vec::new(),
    };
    for (c, told) in choice.candidates.iter().zip(&all) {
        out.push(format!("{}.", told.title));
        out.extend(told.lines.iter().cloned());
        let mut rooms: Vec<(&UnitAt, usize)> = Vec::new();
        for u in c.systems.iter().flat_map(|s| &s.units) {
            match rooms.iter_mut().find(|(one, _)| one.room == u.room) {
                Some((_, n)) => *n += 1,
                None => rooms.push((u, 1)),
            }
        }
        let one = |(u, n): &(&UnitAt, usize)| {
            let times = match n {
                1 => String::new(),
                _ => fill(&w.times, &[("n", n.to_string())]),
            };
            let vars = [
                ("name", name(p, &u.room)),
                ("form", form(u.form)),
                ("gives", kw(u.chosen.gives_w * *n as i64)),
                ("n", times),
            ];
            fill(&w.room, &vars)
        };
        let list: Vec<String> = rooms.iter().map(one).collect();
        out.push(fill(&w.rooms, &[("list", list.join("; "))]));
        let own = told.notes.iter().map(|n| &n.text);
        out.extend(own.filter(|n| !same.contains(n)).cloned());
    }
    if !same.is_empty() {
        out.push(w.same_head.clone());
        out.extend(same);
    }
    if !choice.refused.is_empty() {
        out.push(w.refused_head.clone());
        out.extend(choice.refused.iter().map(refused));
    }
    out
}

/// Why something did not work out.
pub fn why(r: &Refused) -> String {
    let w = words();
    let key = match (&r.rule[..], r.numbers.contains_key("least")) {
        ("combination", true) => "small",
        (rule, _) => rule,
    };
    let vars: Vec<(&str, String)> = r
        .numbers
        .iter()
        .map(|(k, v)| {
            let text = match &k[..] {
                "index" | "least" | "most" if r.rule == "combination" => num(v / 10.0),
                _ => num(*v),
            };
            (&k[..], text)
        })
        .collect();
    fill(&word(&w.refused, key), &vars)
}

/// What did not work out, and why.
pub fn refused(r: &Refused) -> String {
    let w = words();
    let vars = [
        ("look", word(&w.looks, r.look.as_str())),
        ("split", word(&w.splits, r.split.as_str())),
        ("why", why(r)),
    ];
    fill(&word(&w.refused, "text"), &vars)
}

/// Why a machine is the one it is.
pub fn chosen(c: &Chosen) -> String {
    let w = &words().explain;
    let vars = vec![
        ("need", kw(c.need_w)),
        ("need_dry", kw(c.need_sensible_w.unwrap_or_default())),
        ("gives", kw(c.gives_w)),
        ("gives_dry", kw(c.gives_sensible_w.unwrap_or_default())),
        ("in", num(c.inside_c.0)),
        ("wet", num(c.wet_c.0)),
    ];
    match &c.of_system {
        None => fill(&w.unit, &vars),
        Some(s) => {
            let more = [
                ("out", num(s.outside_c.0)),
                ("ratio", num(s.ratio_pct.0)),
                ("table", kw(s.table_w)),
                ("equal", num(s.equal_m.0)),
                ("keeps", num(s.keeps.0 * 100.0)),
                ("units", s.units.to_string()),
            ];
            let vars: Vec<(&str, String)> = vars.into_iter().chain(more).collect();
            fill(&w.outdoor, &vars)
        }
    }
}

/// The index of a machine and what it means.
pub fn index(c: &Chosen) -> String {
    fill(&words().explain.index, &[("index", num(c.index.0))])
}

/// Whether the loads a machine was chosen by were final.
pub fn by_loads(l: &ByLoads) -> Option<String> {
    l.preliminary.then(|| words().explain.preliminary.clone())
}
