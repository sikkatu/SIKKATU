// SPDX-License-Identifier: AGPL-3.0-or-later
//! The loads of a house in words, for the user (PR 8.4): how much cooling it needs and when, each
//! room, what the heat comes by, which window lets in the most sun, what would lower it, how warm
//! the rooms without cooling get, and what was taken as usual because nobody has said it.
//!
//! The words are in `data/texts_<lang>.json`, object `cooling`.

use std::collections::BTreeMap;

use serde::Deserialize;
use sikkatu_model::cooling::{CoolingLoads, Load, LoadsMode};
use sikkatu_model::lang::{list_sep, num, object, ByLang, TextFile};
use sikkatu_model::walls::made;
use sikkatu_model::{Project, SpcId};

use crate::heat::data::data;

#[derive(Deserialize)]
struct Words {
    house: String,
    damp: String,
    guess: String,
    when: String,
    humid: String,
    months: [String; 12],
    rooms: String,
    rooms_each: String,
    /// Between items that have commas of their own.
    and: String,
    item: String,
    by: String,
    parts: BTreeMap<String, String>,
    window: String,
    sides: BTreeMap<String, String>,
    saves: String,
    savings: BTreeMap<String, String>,
    warm: String,
    warmth: String,
    taken: String,
    habits: BTreeMap<String, String>,
    glass: BTreeMap<String, String>,
    climate: String,
    climate_only: String,
}

fn words() -> &'static Words {
    static W: ByLang<Words> = ByLang::new();
    object(TextFile::Texts, "cooling", &W)
}

fn fill(text: &str, vars: &[(&str, String)]) -> String {
    let one = |t: String, (k, v): &(&str, String)| t.replace(&format!("{{{k}}}"), v);
    vars.iter().fold(text.to_string(), one)
}

fn kw(w: i64) -> String {
    num(w as f64 / 1000.0)
}

/// The hour of the clock, in words: "in April, 17:00–18:00".
pub fn when(l: &Load) -> String {
    let w = words();
    let Some(at) = &l.when else {
        return String::new();
    };
    let month = &w.months[(at.month.clamp(1, 12) - 1) as usize];
    let vars = [
        ("month", month.clone()),
        ("from", at.hour.to_string()),
        ("to", (at.hour + 1).to_string()),
    ];
    let text = fill(&w.when, &vars);
    match at.humid {
        true => fill(&w.humid, &[("when", text)]),
        false => text,
    }
}

/// Less than this is not told of a part of the heat, W.
const LEAST_W: i64 = 100;
/// So many of the windows, savings and warm rooms are named at most.
const MOST: usize = 5;
/// A room without cooling that stays under this is as one would have it, °C.
const FAIR_C: f64 = 28.0;

/// All of it, a line for each thing. `snow`: whether it snows at the place.
pub fn told(p: &Project, l: &CoolingLoads, snow: bool) -> Vec<String> {
    lines(p, l, snow, true)
}

/// The same for whoever sees the number of every room beside its name.
pub fn told_beside(p: &Project, l: &CoolingLoads, snow: bool) -> Vec<String> {
    lines(p, l, snow, false)
}

fn lines(p: &Project, l: &CoolingLoads, snow: bool, with_rooms: bool) -> Vec<String> {
    let w = words();
    let sep = list_sep();
    let mut out = Vec::new();
    let name = |id: &SpcId| {
        let s = p.arch.spaces.iter().find(|s| &s.id == id);
        s.map_or_else(|| id.to_string(), |s| s.name.clone())
    };
    let whole = ("kw", kw(l.house.total_w));
    match (&l.mode, &l.climate) {
        (LoadsMode::Detailed, Some(c)) => {
            let vars = [whole, ("when", when(&l.house)), ("t", num(c.outside_c))];
            out.push(fill(&w.house, &vars));
            if l.house.latent_w >= LEAST_W {
                out.push(fill(&w.damp, &[("kw", kw(l.house.latent_w))]));
            }
        }
        _ => out.push(fill(&w.guess, &[whole])),
    }
    let rooms: Vec<String> = l
        .rooms
        .iter()
        .map(|r| {
            fill(
                &w.item,
                &[("name", r.name.clone()), ("kw", kw(r.load.total_w))],
            )
        })
        .collect();
    let each = match l.mode {
        LoadsMode::Detailed => &w.rooms_each,
        LoadsMode::Specific => &w.rooms,
    };
    if with_rooms {
        out.push(fill(each, &[("list", rooms.join(sep))]));
    }

    let mut parts: Vec<(&String, i64)> = l
        .house
        .parts
        .iter()
        .map(|(k, v)| (k, v.total_w()))
        .collect();
    parts.retain(|p| p.1 >= LEAST_W);
    parts.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    if !parts.is_empty() {
        let one = |(k, v): &(&String, i64)| {
            let name = w.parts.get(*k).cloned().unwrap_or_default();
            fill(&w.item, &[("name", name), ("kw", kw(*v))])
        };
        let list: Vec<String> = parts.iter().map(one).collect();
        out.push(fill(&w.by, &[("list", list.join(sep))]));
    }
    if let Some(x) = l.windows.first().filter(|x| x.w >= 3 * LEAST_W) {
        let vars = [
            ("side", w.sides.get(&x.side).cloned().unwrap_or_default()),
            ("room", name(&x.room)),
            ("kw", kw(x.w)),
        ];
        out.push(fill(&w.window, &vars));
    }
    let savings: Vec<String> = l
        .savings
        .iter()
        .map(|s| {
            let text = w.savings.get(&s.what).cloned().unwrap_or_default();
            let mm = s.mm.map(|v| v.to_string()).unwrap_or_default();
            fill(&text, &[("mm", mm), ("kw", kw(s.saves_w))])
        })
        .collect();
    if !savings.is_empty() {
        out.push(fill(&w.saves, &[("list", savings.join(&w.and))]));
    }
    let mut warm: Vec<_> = l.warm.iter().filter(|r| r.most_c > FAIR_C).collect();
    warm.sort_by(|a, b| b.most_c.total_cmp(&a.most_c).then_with(|| a.id.cmp(&b.id)));
    let warm: Vec<String> = warm
        .iter()
        .take(MOST)
        .map(|r| {
            fill(
                &w.warmth,
                &[("name", r.name.clone()), ("t", num(r.most_c.round()))],
            )
        })
        .collect();
    if !warm.is_empty() {
        out.push(fill(&w.warm, &[("list", warm.join(sep))]));
    }
    let habits = habits(p, l, snow);
    if !habits.is_empty() {
        out.push(fill(&w.taken, &[("list", habits.join(&w.and))]));
    }
    if let Some(c) = &l.climate {
        let station = ("station", c.station.clone());
        out.push(match c.km {
            Some(km) => fill(&w.climate, &[station, ("km", num(km.round()))]),
            None => fill(&w.climate_only, &[station]),
        });
    }
    out
}

/// A name that stands by itself, within a sentence: its first letter is a small one.
fn within(name: &str) -> String {
    let mut letters = name.chars();
    let first = letters.next().into_iter().flat_map(char::to_lowercase);
    first.chain(letters).collect()
}

/// What nobody has said, with what was taken in its place.
fn habits(p: &Project, l: &CoolingLoads, snow: bool) -> Vec<String> {
    let w = words();
    let d = data();
    let one = |key: &String| -> Option<String> {
        let text = w.habits.get(key)?;
        let vars: Vec<(&str, String)> = match key.as_str() {
            "indoor" => vec![("t", num(l.t_c)), ("rh", num(l.rh_pct))],
            "people" => vec![("n", l.people.to_string())],
            "walls" => {
                let made = made(p);
                let core = made.outer.first()?;
                let of = sikkatu_model::catalog::wall_data().types.first()?.material;
                let name = p.design_settings.walls.unwrap_or(of);
                let name = sikkatu_model::catalog::masonry_name(name);
                vec![("name", within(name)), ("mm", core.mm.to_string())]
            }
            "glass" => vec![("name", w.glass.get(d.usual_glass(snow).as_str())?.clone())],
            "roof_insulation" => vec![("mm", num(*d.roof_mm.at(snow)))],
            _ => Vec::new(),
        };
        Some(fill(text, &vars))
    };
    l.taken.iter().filter_map(one).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sikkatu_model::lang::{with, Lang};

    /// Every name the program gives has its words in every language, and none is left over.
    #[test]
    fn every_name_has_its_words() {
        for l in Lang::ALL {
            with(l, || {
                let w = words();
                for by in crate::heat::house::By::ALL {
                    assert!(w.parts.contains_key(by.as_str()), "{l:?} {}", by.as_str());
                }
                assert_eq!(w.parts.len(), crate::heat::house::By::ALL.len());
                assert_eq!((w.sides.len(), w.savings.len(), w.habits.len()), (8, 6, 7));
                assert_eq!(w.glass.len(), 7);
                for (texts, needs) in [
                    (vec![&w.house], vec!["{kw}", "{when}", "{t}"]),
                    (vec![&w.item, &w.damp, &w.guess], vec!["{kw}"]),
                    (vec![&w.when], vec!["{month}", "{from}", "{to}"]),
                    (vec![&w.window], vec!["{side}", "{room}", "{kw}"]),
                    (vec![&w.climate], vec!["{station}", "{km}"]),
                    (w.savings.values().collect(), vec!["{kw}"]),
                ] {
                    for text in texts {
                        assert!(needs.iter().all(|n| text.contains(n)), "{l:?} {text}");
                    }
                }
            });
        }
    }

    /// The loads of a house in every language: whole sentences with their numbers, nothing left to
    /// be filled in.
    #[test]
    fn a_house_is_told_of_in_every_language() {
        let text = include_str!("../../tests/mep/loads/ld03/project.json");
        let p = sikkatu_model::from_json_str(text).unwrap();
        let loads: CoolingLoads =
            serde_json::from_str(include_str!("../../tests/mep/loads/ld03/loads.json")).unwrap();
        for l in Lang::ALL {
            with(l, || {
                let lines = told(&p, &loads, true);
                assert!(lines.len() >= 6, "{l:?} {lines:?}");
                let kw = num(1.3);
                assert!(lines[0].contains(&kw), "{l:?} {}", lines[0]);
                assert!(
                    lines[0].contains("10:00") && lines[0].contains("28"),
                    "{}",
                    lines[0]
                );
                for line in &lines {
                    assert!(!line.contains(['{', '}']) && !line.contains("  "), "{line}");
                }
                assert!(lines.iter().any(|line| line.contains("Plain")));
            });
        }
        // Of a guess there is only the whole and the rooms.
        let snow = crate::heat::house::Given {
            snow: true,
            ..Default::default()
        };
        let guess = crate::cooling::specific(&p, &snow).unwrap();
        let lines = with(Lang::En, || told(&p, &guess, true));
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!(lines[0].starts_with("A guess by floor area"));
    }
}
