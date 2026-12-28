// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the user says of the building services goes into the model with the words it was said
//! in, and nothing that cannot be.

use serde_json::{json, Value};
use sikkatu_mep::inputs::{limits, Number, Said, Why};
use sikkatu_model::ids::{Timestamp, Title, Uuid};
use sikkatu_model::lang::{with, Lang};
use sikkatu_model::{validate, Issue, Project, Source};

fn said(v: Value) -> Said {
    serde_json::from_value(v).unwrap_or_else(|e| panic!("{e}"))
}

fn empty() -> Project {
    Project::new(
        Uuid::parse("00000000-0000-4000-8000-000000000001").unwrap(),
        Title::parse("inputs").unwrap(),
        Timestamp::parse("2026-01-01T00:00:00Z").unwrap(),
    )
}

fn user(op: u64, quote: &str) -> Source {
    Source::User {
        op: op.try_into().unwrap(),
        quote: quote.to_string(),
    }
}

#[test]
fn every_limit_has_its_source() {
    let all = limits();
    assert_eq!(all.len(), 10);
    for (n, l) in all {
        assert!(
            l.possible[0] <= l.usual[0] && l.usual[1] <= l.possible[1],
            "{n:?}"
        );
        assert!(
            !l.source.doc.is_empty() && !l.source.clause.is_empty(),
            "{n:?}"
        );
    }
    // The code of water supply: 60 to 75 C where it is drawn.
    let tank = &all[&Number::TankC];
    assert_eq!(tank.usual, [60.0, 75.0]);
    assert!(tank.source.doc.contains("30.13330.2020"), "{tank:?}");
}

#[test]
fn what_cannot_be_is_named() {
    let wrong = |v: Value| {
        let mut v = v;
        v["quote"] = json!("so");
        said(v).wrong().map(|w| (w.at, w.why))
    };
    let at = |at: &str, why: Why| Some((at.to_string(), why));
    assert_eq!(wrong(json!({})), at("/indoor", Why::Nothing));
    assert_eq!(wrong(json!({"dhw": {}})), at("/dhw", Why::Nothing));
    assert_eq!(wrong(json!({"plant": {}})), at("/plant", Why::Nothing));
    let line = json!({"plant": {"pad": [[0, 0], [1000, 0]]}});
    assert_eq!(wrong(line), at("/plant/pad", Why::Contour));
    let twice = json!({"fixtures": [
        {"room": "spc-3", "kinds": ["wc"]},
        {"room": "spc-3", "kinds": ["bath"]},
    ]});
    assert_eq!(wrong(twice), at("/fixtures/1/room", Why::Twice));
    // One room may be cooled and have its appliances; an empty list says that it has none.
    let both = json!({
        "cool_rooms": [{"room": "spc-3", "cool": false}],
        "fixtures": [{"room": "spc-3", "kinds": []}],
        "plant": {"room": "spc-3"},
    });
    assert_eq!(wrong(both), None);
    assert_eq!(wrong(json!({"forget": ["dhw"]})), None);
    // Only what there is a field for.
    for bad in [
        json!({"heating": {"t_c": 20}, "quote": "so"}),
        json!({"indoor": {"t_f": 77}, "quote": "so"}),
        json!({"fixtures": [{"room": "spc-1", "kinds": ["sauna"]}], "quote": "so"}),
        json!({"indoor": {"t_c": 25}}),
    ] {
        assert!(
            serde_json::from_value::<Said>(bad.clone()).is_err(),
            "{bad}"
        );
    }
}

/// Three bar said as they are, a flow in cubic metres an hour, a tank that boils, a room like
/// a cellar: each is named with what it may be.
#[test]
fn a_number_that_cannot_be_is_named_with_its_limits() {
    let beyond = |v: Value| {
        let mut v = v;
        v["quote"] = json!("so");
        with(Lang::En, || said(v).impossible())
    };
    let b = beyond(json!({"water_inlet": {"pressure_kpa": 3}})).unwrap();
    assert_eq!(b.at, "/water_inlet/pressure_kpa");
    assert_eq!(b.name, "Pressure of the incoming water");
    let words = [&b.v, &b.unit, &b.from, &b.to].map(String::as_str);
    assert_eq!(words, ["3", "kPa", "50", "1600"]);
    let at = |v: Value| beyond(v).map(|b| b.at);
    let flow = json!({"water_inlet": {"flow_l_s": 25}});
    assert_eq!(at(flow).as_deref(), Some("/water_inlet/flow_l_s"));
    let hot = json!({"dhw": {"t_tank_c": 100}});
    assert_eq!(at(hot).as_deref(), Some("/dhw/t_tank_c"));
    let cold = json!({"cool_rooms": [
        {"room": "spc-1", "cool": true},
        {"room": "spc-2", "cool": true, "t_c": 12},
    ]});
    assert_eq!(at(cold).as_deref(), Some("/cool_rooms/1/t_c"));
    // The ends of the limits can be.
    let ends = json!({"dhw": {"t_tank_c": 90, "t_heat_h": 0.5}, "indoor": {"t_c": 16}});
    assert_eq!(at(ends), None);
}

#[test]
fn every_value_keeps_the_words_it_was_said_in() {
    let mut p = empty();
    let first = "24 degrees, the tank 65, water from the north, 3 bar";
    said(json!({
        "indoor": {"t_c": 24},
        "dhw": {"t_tank_c": 65},
        "water_inlet": {"side": "N", "pressure_kpa": 300},
        "cool_rooms": [{"room": "spc-2", "cool": true}, {"room": "spc-1", "cool": false}],
        "quote": first,
    }))
    .write(&mut p, &user(4, first));
    let i = &p.mep.inputs;
    let t = i.indoor.as_ref().unwrap().t_c.as_ref().unwrap();
    assert_eq!((t.value.0, &t.source), (24.0, &user(4, first)));
    // In the order of their ids, whatever the order they were said in.
    let rooms: Vec<&str> = i.cool_rooms.iter().map(|c| c.room.as_str()).collect();
    assert_eq!(rooms, ["spc-1", "spc-2"]);

    // More of the same later: what is not named stays, with its own words.
    let second = "make it 25 at 55 %, and the second room at 23";
    said(json!({
        "indoor": {"t_c": 25, "rh_pct": 55},
        "cool_rooms": [{"room": "spc-2", "cool": true, "t_c": 23}],
        "water_inlet": {"flow_l_s": 0.8, "pos_mm": [1700, 5000, 400]},
        "install_t_c": 30,
        "quote": second,
    }))
    .write(&mut p, &user(9, second));
    let i = p.mep.inputs.clone();
    let indoor = i.indoor.unwrap();
    let (t, h) = (indoor.t_c.unwrap(), indoor.rh_pct.unwrap());
    assert_eq!((t.value.0, h.value.0), (25.0, 55.0));
    assert_eq!((&t.source, &h.source), (&user(9, second), &user(9, second)));
    assert_eq!(i.dhw.unwrap().t_tank_c.unwrap().source, user(4, first));
    let inlet = i.water_inlet.unwrap();
    assert_eq!(inlet.pressure_kpa.unwrap().source, user(4, first));
    assert_eq!(inlet.flow_l_s.unwrap().source, user(9, second));
    assert_eq!(i.cool_rooms.len(), 2);
    assert_eq!(i.cool_rooms[1].t_c.as_ref().unwrap().value.0, 23.0);
    let issues = validate(&p);
    let of_mep = |i: &Issue| serde_json::to_string(i).unwrap().contains("/mep/");
    assert!(!issues.iter().any(of_mep), "{issues:?}");

    // What is forgotten is as if nobody had said it; the rest of the same words is taken.
    said(json!({"forget": ["cool_rooms", "dhw"], "dhw": {"t_heat_h": 2}, "quote": "so"}))
        .write(&mut p, &user(12, "so"));
    let i = &p.mep.inputs;
    assert!(i.cool_rooms.is_empty());
    let dhw = i.dhw.as_ref().unwrap();
    assert_eq!(
        (&dhw.t_tank_c, dhw.t_heat_h.as_ref().unwrap().value.0),
        (&None, 2.0)
    );
    said(json!({
        "forget": ["indoor", "dhw", "water_inlet", "install_t_c", "fixtures", "sewer_outlet", "plant"],
        "quote": "all of it",
    }))
    .write(&mut p, &user(13, "all of it"));
    assert!(p.mep.is_empty(), "{:?}", p.mep);
}

#[test]
fn what_is_unusual_is_told_in_the_language_of_the_call() {
    let s = said(json!({
        "indoor": {"t_c": 18, "rh_pct": 50},
        "water_inlet": {"pressure_kpa": 800},
        "quote": "so",
    }));
    let en = with(Lang::En, || s.unusual());
    assert_eq!(
        en,
        [
            "Temperature in the rooms: 18 \u{b0}C; usually it is 20 to 28 \u{b0}C.",
            "Pressure of the incoming water: 800 kPa; usually it is 250 to 450 kPa.",
        ]
    );
    for lang in Lang::ALL {
        let told = with(lang, || s.unusual());
        assert_eq!(told.len(), 2, "{lang:?}");
        assert!(told.iter().all(|t| !t.contains('{')), "{told:?}");
    }
    assert!(said(json!({"indoor": {"t_c": 25}, "quote": "so"}))
        .unusual()
        .is_empty());
}

/// The glass, the roof and the walls (PR 8.4). What the maker of the windows tells of them goes to
/// their types and to those of the doors of glass; another glass said later takes its place.
#[test]
fn the_shell_is_said_by_its_glass_or_by_the_sheet_of_the_maker() {
    let text = include_str!("../../tests/mep/loads/ld03/project.json");
    let mut p = sikkatu_model::from_json_str(text).unwrap();
    let sheet = |p: &Project| -> Vec<(String, Option<f64>, Option<f64>)> {
        let types = p
            .lib
            .opening_types
            .iter()
            .filter(|t| t.shgc.is_some() || t.u_w_m2k.is_some());
        let one = |t: &sikkatu_model::OpeningType| {
            let of = |f: &Option<sikkatu_model::Fact<sikkatu_model::Real>>| {
                f.as_ref().map(|v| v.value.0)
            };
            (t.name.to_string(), of(&t.u_w_m2k), of(&t.shgc))
        };
        types.map(one).collect()
    };
    assert_eq!(sheet(&p), []);
    let words = "1.6 and 0.4 by the sheet, 250 of wool, a dark roof, we cook on gas";
    said(json!({
        "shell": {"window_u": 1.6, "window_shgc": 0.4, "roof_insulation_mm": 250, "roof": "dark"},
        "gas_hob": true,
        "quote": words,
    }))
    .write(&mut p, &user(7, words));
    let all = |u: Option<f64>, s: Option<f64>| {
        ["Window 2400", "Glass door 1800", "Window 1200"]
            .map(|n| (n.to_string(), u, s))
            .to_vec()
    };
    assert_eq!(sheet(&p), all(Some(1.6), Some(0.4)));
    let shell = p.mep.inputs.shell.clone().unwrap();
    assert_eq!(shell.roof_insulation_mm.as_ref().unwrap().value.0, 250);
    assert_eq!(shell.roof.as_ref().unwrap().source, user(7, words));
    // The walls were dark before and nobody has said otherwise.
    assert_eq!(shell.walls.unwrap().value, sikkatu_model::mep::Tone::Dark);
    assert!(p.mep.inputs.gas_hob.as_ref().unwrap().value);
    assert!(validate(&p).is_empty(), "{:?}", validate(&p));

    // One number of the sheet alone leaves the other as it was.
    said(json!({"shell": {"window_u": 1.2}, "quote": "no, 1.2"}))
        .write(&mut p, &user(8, "no, 1.2"));
    assert_eq!(sheet(&p), all(Some(1.2), Some(0.4)));
    said(json!({"shell": {"glass": "triple_low_e"}, "quote": "three panes"}))
        .write(&mut p, &user(9, "three panes"));
    assert_eq!(sheet(&p), []);
    said(json!({"forget": ["shell", "gas_hob"], "quote": "I do not know"}))
        .write(&mut p, &user(10, "I do not know"));
    assert_eq!((&p.mep.inputs.shell, &p.mep.inputs.gas_hob), (&None, &None));

    // A share in per cent and inches of wool are slips; a roof without any is only unusual.
    let at = |v: Value| {
        let mut v = v;
        v["quote"] = json!("so");
        said(v).impossible().map(|b| b.at)
    };
    assert_eq!(
        at(json!({"shell": {"window_shgc": 40}})).as_deref(),
        Some("/shell/window_shgc")
    );
    assert_eq!(
        at(json!({"shell": {"window_u": 0.05}})).as_deref(),
        Some("/shell/window_u")
    );
    let bare = said(json!({"shell": {"roof_insulation_mm": 0}, "quote": "none"}));
    assert_eq!((bare.impossible(), bare.unusual().len()), (None, 1));
    assert_eq!(
        said(json!({"shell": {}, "quote": "so"}))
            .wrong()
            .unwrap()
            .at,
        "/shell"
    );
}
