// SPDX-License-Identifier: AGPL-3.0-or-later
//! `walls.set` on whole projects (PR 4.9): walls of layers as a user says them, a slip in a
//! thickness, the rooms and the roof after it, what a facing stands on and its weight, and the
//! beams that go round the house in place of a ring beam.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use sikkatu_model::design::Design;
use sikkatu_model::facade::{outside_mm, skins};
use sikkatu_model::rebar::{BarSet, Rebar, Role};
use sikkatu_model::walls::LayerOf;
use sikkatu_model::{from_json_str, Lang, Load, LoadWhat, Project, Timestamp, Uuid};
use sikkatu_ops::{dispatch, Actor, Call, Channel, Env, Reply, Store};
use sikkatu_verify::{verify_in, Beside, Scope};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures")
}

fn run(op: &str, args: Value, project: &Path) -> Reply {
    let mut c = Call::new(op);
    c.args = args;
    c.project = Some(project.display().to_string());
    c.reason = Some("test".into());
    c.llm = Some("off".into());
    let mut e = Env::new(Actor::User, Channel::Cli);
    e.uuid = || Uuid::parse("00000000-0000-4000-8000-000000000049").map_err(|e| e.to_string());
    e.clock = || Timestamp::parse("2026-02-01T00:00:00Z").unwrap();
    dispatch(&c, &e)
}

fn ok(op: &str, args: Value, project: &Path) -> Value {
    let r = run(op, args, project);
    assert!(r.ok, "{}", r.to_json());
    r.result.unwrap()
}

fn refused(op: &str, args: Value, project: &Path) -> Value {
    let r = run(op, args, project);
    assert!(!r.ok, "{}", r.to_json());
    serde_json::from_str(&r.to_json()).unwrap()
}

fn house(name: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let text = fs::read_to_string(fixtures().join(format!("{name}/project.json"))).unwrap();
    Store::create(dir.path(), &from_json_str(&text).unwrap()).unwrap();
    dir
}

fn model(dir: &Path) -> Project {
    from_json_str(&fs::read_to_string(dir.join("project.json")).unwrap()).unwrap()
}

/// What the owner of a house in Thailand says: panels of concrete, a facing of solid brick as
/// thick as the brick is wide, stone wool between them.
fn said() -> Value {
    json!({
        "outer": {"of": "rc_panel", "thickness_mm": 100},
        "insulation": {"of": "stone_wool"},
        "facing": {"of": "brick"},
        "quote": "panels of 100 mm, stone wool, a facing of solid brick",
    })
}

/// Panels 10 mm thick are a slip: the refusal says what was probably meant, and nothing changes.
#[test]
fn a_slip_in_a_thickness_is_asked_about() {
    let dir = house("house-b");
    let before = model(dir.path());
    let mut args = said();
    args["outer"]["thickness_mm"] = json!(10);
    let r = refused("walls.set", args, dir.path());
    assert_eq!(r["error"]["code"], "bad-args");
    let limits = &r["error"]["data"]["limits"];
    assert_eq!(
        (&limits["guess_mm"], &limits["least_mm"]),
        (&json!(100), &json!(60))
    );
    let message = r["error"]["message"].as_str().unwrap();
    assert!(
        message.contains("100") && message.contains("10"),
        "{message}"
    );
    let after = model(dir.path());
    assert_eq!((&after.arch, &after.lib), (&before.arch, &before.lib));
    assert_eq!(after.design_settings, before.design_settings);
    // A number nothing comes near to has no guess.
    let args = json!({"insulation": {"of": "eps", "thickness_mm": 9000}, "quote": "9 metres"});
    let r = refused("walls.set", args, dir.path());
    assert_eq!(r["error"]["data"]["limits"]["guess_mm"], Value::Null);
    // Air with nothing in front of it.
    let r = refused(
        "walls.set",
        json!({"gap_mm": 40, "quote": "a gap"}),
        dir.path(),
    );
    assert_eq!(r["error"]["code"], "bad-args");
}

/// Insulation is chosen by the country, and so are the products that are named: by the one the user
/// has said, or by the language of the project, and then the answer says so.
#[test]
fn insulation_is_that_of_the_country() {
    // A plan in Russian with no report of the ground, which would show where it is.
    let dir = tempfile::tempdir().unwrap();
    let text = fs::read_to_string(fixtures().join("house-a/project.json")).unwrap();
    let mut p = from_json_str(&text).unwrap();
    (p.geology, p.structure, p.loads) = Default::default();
    (p.site.utm_origin, p.brief.lang) = (None, Some(Lang::Ru));
    Store::create(dir.path(), &p).unwrap();
    let mut args = json!({"insulation": {"of": "stone_wool"}, "quote": "stone wool"});
    let names = |v: &Value| -> Vec<String> {
        let all = v["products"].as_array().unwrap().iter();
        all.map(|p| p["name"].as_str().unwrap().to_string())
            .collect()
    };
    let guessed = ok("walls.set", args.clone(), dir.path());
    assert_eq!(guessed["country"]["by"], "language");
    let note = guessed["country"]["note"].as_str().unwrap();
    assert!(note.contains("country"), "{note}");
    args["country"] = json!("th");
    let said = ok("walls.set", args.clone(), dir.path());
    assert_eq!(said["country"], json!({"code": "th", "by": "asked"}));
    assert_eq!(
        model(dir.path()).design_settings.country.as_deref(),
        Some("th")
    );
    assert!(names(&said).contains(&"ROCKWOOL Thermalrock S80".to_string()));
    assert_ne!(names(&said), names(&guessed));
    // Slabs made for facades in China are not sold there, but the user may have them brought.
    let ventrock = "ROCKWOOL VentRock DD".to_string();
    assert!(!names(&said).contains(&ventrock));
    let mut abroad = said["products_abroad"].as_array().unwrap().iter();
    let slab = abroad.find(|p| p["name"] == json!(ventrock)).unwrap();
    assert_eq!(slab["sold_in"], json!(["cn"]));
    assert!(slab["sold_mm"].as_array().unwrap().contains(&json!(80)));
    // It snows in the one country and not in the other.
    let mm = |v: &Value| v["outer"]["layers"][1]["mm"].as_i64().unwrap();
    assert!(mm(&said) < mm(&guessed), "{} {}", mm(&said), mm(&guessed));
    args["country"] = json!("Thailand");
    assert_eq!(
        refused("walls.set", args, dir.path())["error"]["code"],
        "bad-args"
    );
}

/// The layers of the owner of a house: how thick they are together, what they weigh, what the
/// program has taken by itself; the rooms are larger, for a panel is thinner than the blocks and
/// stands farther out. The two roofs somebody has drawn over this house stay as they are.
#[test]
fn walls_as_the_owner_has_said_them() {
    let dir = house("house-b");
    let before = model(dir.path());
    let out = ok("walls.set", said(), dir.path());
    let layers = out["outer"]["layers"].as_array().unwrap();
    let of: Vec<(&str, i64, Option<f64>)> = layers
        .iter()
        .map(|l| {
            (
                l["of"].as_str().unwrap(),
                l["mm"].as_i64().unwrap(),
                l["kg_m2"].as_f64(),
            )
        })
        .collect();
    // 100 mm of wool: 50 round the columns, which come 50 mm out of the panel, and 50 before them.
    let hand = [
        ("rc_panel", 100, Some(250.0)),
        ("stone_wool", 100, Some(9.0)),
        ("air", 40, None),
        ("brick", 120, Some(216.0)),
    ];
    assert_eq!(of, hand);
    assert_eq!(
        (&out["outer"]["mm"], &out["outer"]["kg_m2"]),
        (&json!(360), &json!(475.0))
    );
    assert_eq!(out["outer"]["insulation_before_columns_mm"], 50);
    // 1/8.7 + 0.1/2.04 + 0.1/0.042 + 1/10.8 = 2.638 m² K/W.
    assert_eq!(out["outer"]["u_w_m2k"], 0.38);
    assert_eq!(out["house_out_mm"], json!({"was": 100, "now": 360}));
    // The wool, the air, the facing and the partitions nobody has named.
    assert_eq!(
        out["notes"].as_array().unwrap().len(),
        4,
        "{}",
        out["notes"]
    );
    let products = out["products"].as_array().unwrap();
    assert!(products
        .iter()
        .any(|p| p["name"] == "ROCKWOOL Thermalrock S80"));
    let after = model(dir.path());
    assert_eq!(outside_mm(&after), 360);
    // The rooms: 100 mm more along every outside wall.
    let area = |p: &Project| p.arch.spaces.iter().map(|s| s.net_area_m2.0).sum::<f64>();
    let outside = |p: &Project| -> f64 {
        let walls = p.arch.walls.iter().filter(|w| w.external);
        walls.map(|w| w.length() / 1000.0).sum()
    };
    let more = area(&after) - area(&before);
    let most = outside(&after) * 0.1;
    assert!(more > 0.85 * most && more < most, "{more} of {most}");
    assert_eq!(
        (before.arch.roofs.len(), &after.arch.roofs),
        (2, &before.arch.roofs)
    );
    // Said again with more wool, the rest stays as it was.
    let args = json!({
        "insulation": {"of": "stone_wool", "thickness_mm": 150, "product": "ROCKWOOL Thermalrock S100"},
        "quote": "150 of wool",
    });
    let out = ok("walls.set", args, dir.path());
    assert_eq!(out["outer"]["mm"], 410);
    assert_eq!(
        out["outer"]["layers"][1]["name"],
        "ROCKWOOL Thermalrock S100"
    );
    assert_eq!(out["outer"]["layers"][1]["kg_m2"], 15.0);
    assert_eq!(out["product"]["sold_mm"], json!([25, 50, 75, 100]));
    // The facing is taken back: only the wool and the air it had.
    let args = json!({"forget": ["facing"], "quote": "no brick"});
    let out = ok("walls.set", args, dir.path());
    assert_eq!(out["outer"]["layers"].as_array().unwrap().len(), 2);
    refused(
        "walls.set",
        json!({"forget": ["facing"], "quote": "no brick"}),
        dir.path(),
    );
}

/// What the owner wants in place of the bricks: panels of 80 mm, the same wool, and solar panels
/// 20 mm thick on a frame of metal, whose brackets go through the wool to the concrete.
fn solar() -> Value {
    json!({
        "outer": {"of": "rc_panel", "thickness_mm": 80},
        "insulation": {"of": "stone_wool", "thickness_mm": 100, "product": "ROCKWOOL Thermalrock S80"},
        "facing": {"of": "solar_panels", "thickness_mm": 20},
        "quote": "panels of 80 mm, wool, and solar panels on the walls",
    })
}

fn notes(out: &Value) -> Vec<&str> {
    let all = out["notes"].as_array().map_or(&[][..], |v| &v[..]);
    all.iter().map(|n| n.as_str().unwrap()).collect()
}

/// Solar panels on the walls: the air behind them is theirs and not that of the bricks, the frame
/// weighs and lets heat out, and the answer has the sizes to choose from and the walls by the
/// sides of the world. They hang on the beams of the house and need no wider foundation.
#[test]
fn solar_panels_hang_on_a_frame() {
    let dir = house("house-a");
    let d = dir.path();
    ok("walls.set", said(), d);
    let out = ok("walls.set", solar(), d);
    let layers = out["outer"]["layers"].as_array().unwrap();
    let of: Vec<(&str, i64, Option<f64>)> = layers
        .iter()
        .map(|l| {
            (
                l["of"].as_str().unwrap(),
                l["mm"].as_i64().unwrap(),
                l["kg_m2"].as_f64(),
            )
        })
        .collect();
    // 22 kg of glass and 5 of aluminium.
    let hand = [
        ("rc_panel", 80, Some(200.0)),
        ("stone_wool", 100, Some(8.0)),
        ("air", 100, None),
        ("solar_panels", 20, Some(27.0)),
    ];
    assert_eq!(of, hand);
    assert_eq!(out["outer"]["mm"], 300);
    // 1/8.7 + 0.08/2.04 + 0.1/0.034 + 1/10.8 = 3.188 m² K/W, and two brackets on every square
    // metre, each 0.1/0.0161 + 3.15/2.04 + 4.55 = 12.31 K/W.
    let hand = 1.0 / 3.188 + 2.0 / 12.31;
    let u = out["outer"]["u_w_m2k"].as_f64().unwrap();
    assert!((u - hand).abs() < 0.006, "{u} {hand}");
    // From the concrete to the back of the panels it is 200 mm: a bracket of 180 and a rail that
    // slides out of it. The columns come 70 mm out of the panels of concrete.
    let frame = &out["frame"];
    assert_eq!(
        *frame,
        json!({
            "of": "aluminium",
            "name": frame["name"],
            "kg_m2": 5.0,
            "on": "wall",
            "reach_mm": 200,
            "rail_mm": 60,
            "bracket_mm": {"take": 180, "least": 160, "most": 197},
            "bracket_on_columns_mm": {"take": 120, "least": 90, "most": 127},
            "heat_w_m2k": 0.16,
        })
    );
    assert_eq!(
        out["sizes"],
        json!({
            "outer_mm": [80, 100, 120, 150, 180, 200],
            "insulation_mm": [25, 50, 75, 100, 150],
            "gap_mm": {"least": 40, "usual": 100, "most": 200},
        })
    );
    // The walls by their sides, all of them together the whole facade.
    let p = model(d);
    let faces = skins(&p);
    let glass = faces.iter().filter(|s| s.layer.of == LayerOf::Facing);
    let m2: f64 = glass.map(|s| s.area() * 1e-6).sum();
    let all = out["facing_m2"].as_f64().unwrap();
    let sides = out["sides"].as_array().unwrap().iter();
    let by_side: Vec<(&str, f64)> = sides
        .map(|s| (s["side"].as_str().unwrap(), s["m2"].as_f64().unwrap()))
        .collect();
    let sum: f64 = by_side.iter().map(|s| s.1).sum();
    assert!(
        (all - m2).abs() < 0.06 && (sum - m2).abs() < 0.3,
        "{by_side:?} {m2}"
    );
    assert_eq!(by_side.len(), 4);
    // The brief asked for solar panels, and these are they: the roof has none.
    let mut q = p.clone();
    let words = sikkatu_model::Source::User {
        op: std::num::NonZeroU64::new(1).unwrap(),
        quote: "solar panels".into(),
    };
    q.brief.features = vec![sikkatu_model::Fact::new("solar_panels".into(), words)];
    assert!(sikkatu_model::things::wished(&q).is_none());
    q.design_settings.wall_layers = None;
    assert!(sikkatu_model::things::wished(&q).is_some());
    // The frame of the house after them.
    let args = json!({"foundation": "pile_caps", "country": "th"});
    let out = ok("struct.derive", args, d);
    assert!(out.get("facing").is_none(), "{}", out["facing"]);
    let p = model(d);
    assert!(p.structure.footings.iter().all(|f| f.flank.is_none()));
    // Panels 100 kg heavier on every square metre make the house heavier by as much of them all.
    let tonnes = |p: &Project| {
        let (loads, _) = sikkatu_struct::build_loads(p, 1).unwrap();
        loads.house_t.unwrap().0
    };
    let mut heavy = p.clone();
    let facing = heavy.lib.materials.iter_mut();
    let facing = facing.filter(|m| m.kind == sikkatu_model::MaterialKind::Facing);
    for m in facing {
        m.density_kg_m3.0 += 100.0 / 0.02;
    }
    let more = tonnes(&heavy) - tonnes(&p);
    assert!((more - 0.1 * m2).abs() < 0.01 * more, "{more} of {m2} m2");
    ok("loads.build", json!({}), d);
    ok("solve.run", json!({}), d);
    assert_eq!(ok("design.run", json!({}), d)["issues"], json!([]));
}

/// The thickness is the choice of the user, and the answer says what there is: slabs nobody sells
/// are made up of two, and where no two do, the sizes there are are named.
#[test]
fn slabs_that_are_not_sold() {
    let dir = house("house-b");
    let d = dir.path();
    let wool = |mm: i64| {
        let mut args = solar();
        args["insulation"]["thickness_mm"] = json!(mm);
        let out = ok("walls.set", args, d);
        assert_eq!(out["outer"]["layers"][1]["mm"], mm);
        notes(&out).join("\n")
    };
    let known = "25, 50, 75, 100, 150";
    assert!(!wool(100).contains(known));
    // 125 is 75 on the wall and 50 before it, and not 100 with 25.
    let two = wool(125);
    assert!(
        two.contains(known) && two.contains("75") && two.contains("100"),
        "{two}"
    );
    let none = wool(80);
    assert!(none.contains(known), "{none}");
    // Before columns that come 70 mm out of the panel it takes 120, which 75 and 50 make up.
    assert!(none.contains("125"), "{none}");
    let mut args = solar();
    args["insulation"]["thickness_mm"] = json!(125);
    let out = ok("walls.set", args, d);
    assert!(out["outer"].get("insulation_to_cover_columns_mm").is_none());
    // Nobody has said how thick the panels are: the answer names the sizes there are.
    let mut args = solar();
    args["outer"] = json!({"of": "rc_panel"});
    let out = ok("walls.set", args, d);
    assert_eq!(out["outer"]["layers"][0]["mm"], 100);
    let said = notes(&out).join("\n");
    assert!(said.contains("80, 100, 120, 150, 180, 200"), "{said}");
}

/// The air behind a facing goes by the facing. What the user has said of it stays as long as the
/// facing wants as much; too little of it, foam in the draught, a panel too thin for anchors and
/// brackets too long are named.
#[test]
fn air_and_brackets_by_the_rules() {
    let dir = house("house-b");
    let d = dir.path();
    let gap = |out: &Value| {
        let layers = out["outer"]["layers"].as_array().unwrap();
        let air = layers.iter().find(|l| l["of"] == "air");
        air.map_or(0, |l| l["mm"].as_i64().unwrap())
    };
    let count = |args: Value| {
        let out = ok("walls.set", args, d);
        (gap(&out), notes(&out).len())
    };
    // Bricks with air of 60 mm, as the user says.
    let mut bricks = said();
    bricks["gap_mm"] = json!(60);
    assert_eq!(count(bricks.clone()).0, 60);
    let hollow = json!({"facing": {"of": "hollow_brick"}, "quote": "with holes"});
    assert_eq!(count(hollow).0, 60);
    // Solar panels want theirs.
    let (mm, plain) = count(solar());
    assert_eq!(mm, 100);
    // Less than they do well with, and too little for the rules, where no rail fits either: a word
    // more of that, and none of the brackets; the air is not among what the program has taken by
    // itself any more. Between the two there is room for the air and none for a rail.
    let mut args = solar();
    args["gap_mm"] = json!(60);
    assert_eq!(count(args.clone()), (60, plain));
    args["gap_mm"] = json!(30);
    assert_eq!(count(args.clone()), (30, plain - 2));
    args["gap_mm"] = json!(50);
    assert_eq!(count(args.clone()), (50, plain - 1));
    args["gap_mm"] = json!(120);
    assert_eq!(count(args), (120, plain - 1));
    // Foam burns, and the panel is thinner than an anchor needs; the air is still as said.
    let mut args = solar();
    args["insulation"] = json!({"of": "eps", "thickness_mm": 100});
    assert_eq!(count(args), (120, plain));
    let mut args = solar();
    args["outer"]["thickness_mm"] = json!(70);
    assert_eq!(count(args), (120, plain));
    // The brackets reach 400 mm.
    let mut args = solar();
    args["insulation"]["thickness_mm"] = json!(150);
    args["gap_mm"] = json!(200);
    let out = ok("walls.set", args.clone(), d);
    assert_eq!(out["frame"]["reach_mm"], 350);
    let short = notes(&out).len();
    args["insulation"] = json!({"of": "stone_wool", "thickness_mm": 200});
    let out = ok("walls.set", args, d);
    assert_eq!(
        (&out["frame"]["reach_mm"], notes(&out).len()),
        (&json!(400), short + 1)
    );
    // A frame of another metal, and one that hangs on the beams: blocks of air hold no anchors.
    let mut args = solar();
    args["outer"] = json!({"of": "aac", "thickness_mm": 200});
    args["facing"]["frame"] = json!("stainless");
    let out = ok("walls.set", args, d);
    assert_eq!(
        (&out["frame"]["of"], &out["frame"]["on"]),
        (&json!("stainless"), &json!("beams"))
    );
    // Render has neither air behind it nor a frame.
    let render = json!({"facing": {"of": "render"}, "quote": "render"});
    assert_eq!(gap(&ok("walls.set", render.clone(), d)), 0);
    for (key, value) in [
        ("gap_mm", json!(40)),
        ("facing", json!({"of": "render", "frame": "steel"})),
    ] {
        let mut args = render.clone();
        args[key] = value;
        assert_eq!(refused("walls.set", args, d)["error"]["code"], "bad-args");
    }
}

/// How long the brackets are to be goes by the wool and the air together, and is shorter on the
/// columns that come out of the wall: what the owner of a house asked, a panel of 80 mm with 80 mm
/// of wool, and the slabs for facades he has brought from China.
#[test]
fn brackets_by_the_wool_and_the_air() {
    let dir = house("house-b");
    let d = dir.path();
    let frame = |mm: Option<i64>, facing: &str, product: Option<&str>| {
        let mut args = solar();
        args["facing"] = json!({"of": facing});
        args["insulation"] = json!({"of": "stone_wool", "product": product, "thickness_mm": mm});
        ok("walls.set", args, d)["frame"].clone()
    };
    let ventrock = Some("ROCKWOOL VentRock DD");
    // Wool, facing, how far it is, the rail, and the brackets on the wall and on the columns.
    let hand = [
        (80, "solar_panels", 180, 60, [150, 140, 177], [90, 70, 107]),
        (
            100,
            "solar_panels",
            200,
            60,
            [180, 160, 197],
            [120, 90, 127],
        ),
        (
            120,
            "solar_panels",
            220,
            60,
            [210, 180, 217],
            [120, 110, 147],
        ),
        (80, "panels", 140, 40, [120, 120, 137], [50, 50, 67]),
        // No usual length does here: one of the tens in between.
        (100, "panels", 160, 40, [150, 140, 157], [80, 70, 87]),
        (120, "siding", 180, 40, [160, 160, 177], [90, 90, 107]),
    ];
    for (mm, facing, reach, rail, wall, column) in hand {
        let f = frame(Some(mm), facing, ventrock);
        let of = |v: &Value| ["take", "least", "most"].map(|k| v[k].as_i64().unwrap());
        assert_eq!(
            (&f["reach_mm"], &f["rail_mm"]),
            (&json!(reach), &json!(rail)),
            "{f}"
        );
        assert_eq!(of(&f["bracket_mm"]), wall, "{mm} {facing}");
        assert_eq!(of(&f["bracket_on_columns_mm"]), column, "{mm} {facing}");
    }
    // Blocks full of air: from the beams, which stand 50 mm behind them, and from the columns,
    // which are flush with them.
    let mut args = solar();
    args["outer"] = json!({"of": "aac", "thickness_mm": 200});
    let f = ok("walls.set", args, d)["frame"].clone();
    assert_eq!((&f["on"], &f["reach_mm"]), (&json!("beams"), &json!(250)));
    assert_eq!(
        (
            &f["bracket_mm"]["take"],
            &f["bracket_on_columns_mm"]["take"]
        ),
        (&json!(240), &json!(180))
    );
    // Battens have neither rails nor brackets.
    let mut args = solar();
    args["facing"] = json!({"of": "wood"});
    let out = ok("walls.set", args, d);
    let f = &out["frame"];
    assert_eq!((&f["of"], &f["on"]), (&json!("wood"), &json!("wall")));
    assert!(
        f.get("rail_mm").is_none() && f.get("bracket_mm").is_none(),
        "{f}"
    );
    let battens = "\u{431}\u{440}\u{443}\u{441}\u{43a}";
    let said = notes(&out);
    assert!(said.iter().any(|n| n.contains(battens)), "{said:?}");
}

/// A facing of bricks stands on the foundation: every grade beam under an outside wall is as wide
/// as the bricks go out, and the loads have all of its weight there, beside the axis of the beam.
#[test]
fn a_facing_stands_on_wider_beams() {
    let dir = house("house-a");
    ok("walls.set", said(), dir.path());
    let args = json!({"foundation": "pile_caps", "country": "th"});
    let out = ok("struct.derive", args, dir.path());
    assert_eq!(out["facing"]["beams_out_mm"], 360);
    assert_eq!(out["belts"]["closed"], true, "{}", out["belts"]);
    for l in out["belts"]["at"].as_array().unwrap() {
        assert!(l["beams"].as_array().unwrap().len() >= 4, "{l}");
    }
    ok("loads.build", json!({}), dir.path());
    let p = model(dir.path());
    let flanks = p
        .structure
        .footings
        .iter()
        .filter(|f| f.flank.is_some())
        .count();
    assert!(flanks >= 4, "{flanks}");
    // The bricks: their area, 0.12 m thick, 1800 kg/m³.
    let faces = skins(&p);
    let bricks = faces.iter().filter(|s| s.layer.of == LayerOf::Facing);
    let kn: f64 = bricks
        .map(|s| s.area() * 1e-6 * 0.12 * 1800.0 * 9.81 / 1000.0)
        .sum();
    assert!(kn > 100.0, "{kn}");
    let mut laid = 0.0;
    for l in p.loads.cases.iter().flat_map(|c| &c.loads) {
        let Load::Line { on, what, a, b, .. } = l else {
            continue;
        };
        let Some(f) = p.structure.footings.iter().find(|f| f.id.as_str() == on) else {
            continue;
        };
        let at = |n: &Option<sikkatu_model::Node>| {
            let n = n.as_ref().unwrap();
            let of = |id| p.grid.iter().find(|g| &g.id == id).unwrap().pos_mm.0;
            (of(&n.x), of(&n.y))
        };
        let (from, to) = (at(&f.a), at(&f.b));
        let aside = match from.1 == to.1 {
            true => a.1 .0 - from.1,
            false => a.0 .0 - from.0,
        };
        assert!(a.0 == b.0 || a.1 == b.1);
        if *what == LoadWhat::Wall && aside != 0 {
            // In the middle of the bricks, 240 to 360 mm out.
            assert_eq!(aside.abs(), 300, "{on}");
            laid += l.kn();
        }
    }
    assert!((laid - kn).abs() < 0.01 * kn, "{laid} {kn}");
}

/// Without a facing the grade beams are as they were, and the answer says nothing of one.
#[test]
fn walls_without_a_facing_need_no_wider_beams() {
    let dir = house("house-a");
    let out = ok("struct.derive", json!({"walls": "rc_panel"}), dir.path());
    assert!(out.get("facing").is_none());
    let of = out["walls"]["of"].as_array().unwrap();
    assert!(of.iter().all(|m| m["density_kg_m3"] == 2500.0), "{of:?}");
    let p = model(dir.path());
    assert!(p.structure.footings.iter().all(|f| f.flank.is_none()));
    let thick: Vec<i64> = p.lib.wall_types.iter().map(|t| t.thickness_mm.0).collect();
    assert_eq!(thick, [100, 100]);
}

/// The bars under a facing: nothing is found in the house with its bricks as it is reinforced;
/// without the rings, with one of four of them, with the outer bars along the beam only and without
/// the hooks at the columns the check of the bars names the beam and what is wrong.
#[test]
fn a_facing_has_its_bars_under_it() {
    let dir = house("house-a");
    let d = dir.path();
    ok("walls.set", said(), d);
    let args = json!({"foundation": "pile_caps", "country": "th"});
    ok("struct.derive", args, d);
    ok("loads.build", json!({}), d);
    ok("solve.run", json!({}), d);
    let out = ok("design.run", json!({}), d);
    assert_eq!(out["issues"], json!([]));
    let run = d.join("runs").join(out["run"].as_str().unwrap());
    let read = |name: &str| fs::read_to_string(run.join(name)).unwrap();
    let design: Design = serde_json::from_str(&read("design.json")).unwrap();
    let good: Rebar = serde_json::from_str(&read("rebar.json")).unwrap();
    let p = model(d);
    let judged = |rebar: &Rebar| -> Vec<(String, String)> {
        let beside = Beside {
            design: Some(&design),
            rebar: Some(rebar),
            ..Beside::default()
        };
        let r = verify_in(&p, Some(Scope::Design), beside).unwrap();
        let of = |i: &sikkatu_model::Issue| {
            let what = i
                .data
                .as_ref()
                .and_then(|d| d.get("rule").or(d.get("check")));
            (
                i.ids[0].clone(),
                what.and_then(|v| v.as_str()).unwrap_or("").to_string(),
            )
        };
        r.issues.iter().map(of).collect()
    };
    assert_eq!(judged(&good), []);
    let id = p
        .structure
        .footings
        .iter()
        .find(|f| f.flank.is_some())
        .unwrap()
        .id
        .to_string();
    let of = |s: &BarSet, role: Role| s.role == role && s.part() == id;
    let rings = good.sets.iter().filter(|s| of(s, Role::FlankRing));
    let rings: usize = rings.map(|s| s.places_mm.len()).sum();
    assert!(rings > 5, "{rings}");
    let has = |bad: &Rebar, id: &str, what: &str| {
        let found = judged(bad);
        assert!(
            found.iter().any(|(i, w)| i == id && w == what),
            "{what}: {found:?}"
        );
    };
    // No rings.
    let mut bad = good.clone();
    bad.sets.retain(|s| !of(s, Role::FlankRing));
    has(&bad, &id, "missing");
    // One of four.
    let mut bad = good.clone();
    let mut n = 0;
    for s in bad.sets.iter_mut().filter(|s| of(s, Role::FlankRing)) {
        s.places_mm.retain(|_| {
            n += 1;
            n % 4 == 0
        });
    }
    bad.sets.retain(|s| !s.places_mm.is_empty());
    has(&bad, &id, "step");
    // The outer bars only.
    let mut bad = good.clone();
    let mut outer = std::collections::BTreeSet::new();
    bad.sets.retain(|s| {
        s.role != Role::Flank || outer.insert((s.part().to_string(), s.at_mm[2].0 as i64))
    });
    has(&bad, &id, "strength");
    // No hooks at the columns.
    let mut bad = good.clone();
    bad.sets.retain(|s| s.role != Role::FlankHook);
    has(&bad, &id, "missing");
}

/// Walls of layers round a house whose wings carry terraces (PR 5.7): the parapets have the same
/// facing and end with the walls under them, the gullies keep 600 mm from every face as it is now,
/// and no check of the plan finds an error.
#[test]
fn the_terraces_among_walls_of_layers() {
    use sikkatu_model::terrace::{parapet_of, terraces};
    use sikkatu_model::DrainKind;
    for (name, gullies) in [("b32-snow", 4), ("b33", 0)] {
        let dir = tempfile::tempdir().unwrap();
        let path = fixtures().join(format!("../rafters/{name}.project.json"));
        let before = from_json_str(&fs::read_to_string(path).unwrap()).unwrap();
        Store::create(dir.path(), &before).unwrap();
        ok("walls.set", said(), dir.path());
        let p = model(dir.path());
        let (issues, _) = sikkatu_verify::plan_issues(&p);
        let errors = issues.iter();
        let errors: Vec<_> = errors
            .filter(|i| i.severity == sikkatu_model::Severity::Error)
            .collect();
        assert!(errors.is_empty(), "{name}: {errors:?}");
        let kind = |w: &sikkatu_model::Wall| {
            let all = p.lib.wall_types.iter();
            all.clone().find(|t| t.id == w.wall_type).unwrap()
        };
        let mut seen = 0;
        for (s, sky) in terraces(&p) {
            let outside = p.arch.walls.iter().filter(|w| w.external);
            let round: Vec<_> = outside.filter(|w| w.level == s.level).collect();
            let own = |w: &&&sikkatu_model::Wall| parapet_of(&p, w).is_some_and(|t| t.id == s.id);
            let parapets: Vec<_> = round.iter().filter(own).collect();
            assert!(parapets.len() >= 3, "{name}");
            let house = p.arch.walls.iter();
            let house = house.clone().find(|w| w.external && w.level != s.level);
            for w in &parapets {
                let has = |t: &sikkatu_model::WallType| {
                    let own = t.outside.iter().find(|l| l.of == LayerOf::Facing);
                    own.map(|l| l.thickness_mm.0)
                };
                assert_eq!(has(kind(w)), Some(120), "{name}");
                assert_eq!(
                    kind(w).faces()[1],
                    kind(house.unwrap()).faces()[1],
                    "{name}"
                );
            }
            for d in sky.drains.iter().filter(|d| d.kind == DrainKind::Gully) {
                let (x, y) = (d.at.0 .0, d.at.1 .0);
                for w in &round {
                    let ((x0, y0), (x1, y1)) = ((w.a.0 .0, w.a.1 .0), (w.b.0 .0, w.b.1 .0));
                    let (off, along, ends) = match y0 == y1 {
                        true => (y - y0, x, [x0.min(x1), x0.max(x1)]),
                        false => (x - x0, y, [y0.min(y1), y0.max(y1)]),
                    };
                    if along < ends[0] || along > ends[1] {
                        continue;
                    }
                    // Of a parapet its inner face looks at the gully, of the house the outer one.
                    let inner = parapet_of(&p, w).is_some();
                    let face = kind(w).faces()[usize::from(!inner)].round() as i64;
                    assert!(off.abs() - face >= 600, "{name}: ({x}, {y}) and {}", w.id);
                }
                seen += 1;
            }
        }
        assert_eq!(seen, gullies, "{name}");
    }
}
