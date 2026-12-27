// SPDX-License-Identifier: AGPL-3.0-or-later
//! `design.set` on whole projects (PR 5.3): the sizes and the concrete a person has fixed, by
//! `tests/struct/fx01.json` to `fx08.json`. Every file has houses, the calls that are made one
//! after another with what they answer or how they are refused, and what the frame is in the
//! end; the numbers in them are made by hand (`tests/struct/SOURCE.md`).

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use sikkatu_model::{from_json_str, from_value, Project, Timestamp, Uuid};
use sikkatu_ops::{dispatch, Actor, Call, Channel, Env, Reply, Store};

fn tests_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests")
}

fn call(op: &str, args: Value, project: &Path) -> Reply {
    let mut c = Call::new(op);
    c.args = args;
    c.project = Some(project.display().to_string());
    c.reason = Some("test".into());
    c.llm = Some("off".into());
    let mut e = Env::new(Actor::User, Channel::Cli);
    e.uuid = || Uuid::parse("00000000-0000-4000-8000-000000000053").map_err(|e| e.to_string());
    e.clock = || Timestamp::parse("2026-02-01T00:00:00Z").unwrap();
    dispatch(&c, &e)
}

fn ok(op: &str, args: Value, project: &Path) -> Value {
    let r = call(op, args, project);
    assert!(r.ok, "{}", r.to_json());
    r.result.unwrap()
}

fn read(path: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

fn model(root: &Path) -> Project {
    from_json_str(&fs::read_to_string(root.join("project.json")).unwrap()).unwrap()
}

/// The object with this id, wherever it is.
fn by_id<'v>(v: &'v mut Value, id: &str) -> Option<&'v mut Value> {
    if v["id"] == id {
        return Some(v);
    }
    match v {
        Value::Object(o) => o.values_mut().find_map(|x| by_id(x, id)),
        Value::Array(a) => a.iter_mut().find_map(|x| by_id(x, id)),
        _ => None,
    }
}

/// A sample as a project of its own, changed as the case says.
fn sample(root: &Path, case: &Value) {
    let from = tests_dir()
        .join("fixtures")
        .join(case["house"].as_str().unwrap());
    let mut v = read(&from.join("project.json"));
    for c in case["change"].as_array().into_iter().flatten() {
        let it = by_id(&mut v, c["id"].as_str().unwrap()).unwrap();
        it[c["field"].as_str().unwrap()] = c["value"].clone();
    }
    Store::create(root, &from_value(&v).unwrap()).unwrap();
    if case["local"] == true {
        let to = root.join("inputs/local");
        fs::create_dir_all(&to).unwrap();
        for e in fs::read_dir(from.join("inputs/local")).unwrap() {
            let e = e.unwrap();
            fs::copy(e.path(), to.join(e.file_name())).unwrap();
        }
    }
}

/// A variant of the plan of a brief.
fn planned(root: &Path, brief: &str, variant: &str) {
    ok("project.new", json!({"title": brief}), root);
    let text = fs::read_to_string(tests_dir().join(format!("briefs/{brief}.txt"))).unwrap();
    for said in text.split("\n---\n") {
        ok("brief.parse", json!({"text": said.trim()}), root);
    }
    let hash = ok("brief.summary", json!({}), root)["summary_hash"].clone();
    let yes = json!({"summary_hash": hash, "owner_reply": "yes"});
    ok("brief.confirm", yes, root);
    let run = ok("plan.generate", json!({}), root)["run"].clone();
    ok(
        "plan.apply",
        json!({"run": run, "candidate": variant}),
        root,
    );
}

/// Whether what is `wanted` is there: every key of an object and every item of a list; `says`
/// are words of the text of the object.
fn there(got: &Value, wanted: &Value, at: &str) {
    match (got, wanted) {
        (Value::Object(g), Value::Object(w)) => {
            for (k, v) in w {
                if k == "says" {
                    let text = got.to_string();
                    for word in v.as_array().unwrap() {
                        assert!(
                            text.contains(word.as_str().unwrap()),
                            "{at}: {word}: {text}"
                        );
                    }
                    continue;
                }
                there(g.get(k).unwrap_or(&Value::Null), v, &format!("{at}/{k}"));
            }
        }
        (Value::Array(g), Value::Array(w)) => {
            assert_eq!(g.len(), w.len(), "{at}: {got}");
            for (i, (g, w)) in g.iter().zip(w).enumerate() {
                there(g, w, &format!("{at}/{i}"));
            }
        }
        _ => assert_eq!(got, wanted, "{at}"),
    }
}

fn refused(r: &Reply, wanted: &Value, at: &str) {
    let e = r
        .error
        .as_ref()
        .unwrap_or_else(|| panic!("{at}: not refused"));
    assert_eq!(e.code.as_str(), wanted["code"], "{at}: {e:?}");
    if let Some(reason) = wanted.get("reason") {
        assert_eq!(e.data.get("reason"), Some(reason), "{at}: {e:?}");
    }
    let codes: Vec<String> = e.issues.iter().map(|i| i.code.to_string()).collect();
    if let Some(issues) = wanted.get("issues") {
        assert_eq!(&json!(codes), issues, "{at}: {e:?}");
    }
    let data = serde_json::to_value(&e.data).unwrap();
    there(&data, wanted.get("data").unwrap_or(&json!({})), at);
    for word in wanted["says"].as_array().into_iter().flatten() {
        let word = word.as_str().unwrap();
        assert!(e.message.contains(word), "{at}: {word}: {}", e.message);
    }
}

/// The frame with its sections and materials; which line of the journal made a part does not
/// count.
fn frame(root: &Path) -> String {
    fn bare(v: &mut Value) {
        match v {
            Value::Object(o) => {
                if let Some(Value::Object(origin)) = o.get_mut("origin") {
                    origin.remove("op");
                }
                o.values_mut().for_each(bare);
            }
            Value::Array(a) => a.iter_mut().for_each(bare),
            _ => {}
        }
    }
    let p = read(&root.join("project.json"));
    let mut v = json!([p["struct"], p["lib"]["sections"], p["lib"]["materials"]]);
    bare(&mut v);
    v.to_string()
}

/// The numbers of all the parts of the frame.
fn ids(p: &Project) -> BTreeSet<String> {
    let s = &p.structure;
    let mut all: BTreeSet<String> = BTreeSet::new();
    all.extend(s.columns.iter().map(|x| x.id.to_string()));
    all.extend(s.beams.iter().map(|x| x.id.to_string()));
    all.extend(s.slabs.iter().map(|x| x.id.to_string()));
    all.extend(s.footings.iter().map(|x| x.id.to_string()));
    all.extend(s.piles.iter().map(|x| x.id.to_string()));
    all
}

/// The size of a part as the files name it; none of a part that is not there.
fn size(p: &Project, id: &str) -> Value {
    let s = &p.structure;
    let sides = |section: &sikkatu_model::SecId| {
        let q = p.lib.sections.iter().find(|q| &q.id == section).unwrap();
        json!({"b_mm": q.b_mm, "h_mm": q.h_mm})
    };
    if let Some(c) = s.columns.iter().find(|x| x.id.as_str() == id) {
        assert_eq!(c.rotation_deg, 0, "{id}");
        return sides(&c.section);
    }
    if let Some(b) = s.beams.iter().find(|x| x.id.as_str() == id) {
        return sides(&b.section);
    }
    let slab = s.slabs.iter().find(|x| x.id.as_str() == id);
    slab.map_or(Value::Null, |q| json!({"thickness_mm": q.thickness_mm}))
}

/// The classes of the concrete of the parts of a kind.
fn classes(p: &Project, kind: &str) -> Vec<String> {
    let s = &p.structure;
    let of: Vec<_> = match kind {
        "columns" => s.columns.iter().map(|x| &x.material).collect(),
        "beams" => s.beams.iter().map(|x| &x.material).collect(),
        "slabs" => s.slabs.iter().map(|x| &x.material).collect(),
        "footings" => s.footings.iter().map(|x| &x.material).collect(),
        "piles" => s.piles.iter().map(|x| &x.material).collect(),
        other => panic!("{other}"),
    };
    let class = |id: &sikkatu_model::MatId| {
        let m = p.lib.materials.iter().find(|m| &m.id == id).unwrap();
        m.norm_class.clone()
    };
    let all: BTreeSet<String> = of.into_iter().map(class).collect();
    all.into_iter().collect()
}

/// Every cap goes so much beyond the faces of its column.
fn caps_hold_their_columns(p: &Project) {
    let ledge = sikkatu_struct::struct_rules().cap.ledge_mm;
    let axis = |id| p.grid.iter().find(|g| &g.id == id).unwrap().pos_mm.0;
    for c in &p.structure.columns {
        let at = [axis(&c.node.x), axis(&c.node.y)];
        let q = p.lib.sections.iter().find(|q| q.id == c.section).unwrap();
        let sides = [q.b_mm.0, q.h_mm.0];
        let range = |f: &sikkatu_model::Footing, k: usize| -> [i64; 2] {
            let all = f.contour.as_ref().unwrap().iter();
            let all = all.map(|v| [v.0 .0, v.1 .0][k]);
            [all.clone().min().unwrap(), all.max().unwrap()]
        };
        let caps = p.structure.footings.iter().filter(|f| f.contour.is_some());
        let mut caps = caps.filter(|f| {
            (0..2).all(|k| {
                let [a, b] = range(f, k);
                a <= at[k] - sides[k] / 2 - ledge && at[k] + sides[k] / 2 + ledge <= b
            })
        });
        assert!(caps.next().is_some(), "{}", c.id.as_str());
    }
}

/// The frame of the case in the end.
fn ends(root: &Path, case: &Value, before: &Project, at: &str) {
    let p = model(root);
    for (id, wanted) in case["sizes"].as_object().into_iter().flatten() {
        assert_eq!(&size(&p, id), wanted, "{at}: {id}");
    }
    for id in case["without"].as_array().into_iter().flatten() {
        assert!(!ids(&p).contains(id.as_str().unwrap()), "{at}: {id}");
    }
    if case["same_ids"] == true {
        assert_eq!(ids(&p), ids(before), "{at}");
    }
    if let Some(records) = case.get("records") {
        let all = p.design_settings.sizes.iter().map(|s| s.of.clone());
        assert_eq!(&json!(all.collect::<Vec<String>>()), records, "{at}");
    }
    for (kind, wanted) in case["classes"].as_object().into_iter().flatten() {
        assert_eq!(&json!(classes(&p, kind)), wanted, "{at}: {kind}");
    }
    if case["same_piles"] == true {
        assert_eq!(classes(&p, "piles"), classes(before, "piles"), "{at}");
        let of = |p: &Project| -> Vec<_> {
            let all = p.structure.piles.iter();
            all.map(|q| (q.x_mm, q.y_mm, q.length_mm)).collect()
        };
        assert_eq!(of(&p), of(before), "{at}");
    }
    if case["caps"] == true {
        caps_hold_their_columns(&p);
    }
    if case["whole"] == true {
        whole(root, case, at);
    }
}

/// From the loads to the bars: nothing is found, the columns weigh what they do by hand, and
/// the file of the building has them as they are.
fn whole(root: &Path, case: &Value, at: &str) {
    ok("loads.build", json!({}), root);
    let p = read(&root.join("project.json"));
    let cases = p["loads"]["cases"].as_array().unwrap();
    let frame = cases.iter().find(|c| c["id"] == "lc-1").unwrap();
    for (id, wanted) in case["kn_m"].as_object().into_iter().flatten() {
        let mut loads = frame["loads"].as_array().unwrap().iter();
        let load = loads.find(|l| l["on"] == id.as_str()).unwrap();
        let (has, wanted) = (load["kn_m"].as_f64().unwrap(), wanted.as_f64().unwrap());
        assert!((has - wanted).abs() < 0.0015, "{at}: {id}: {has}");
    }
    assert_eq!(
        ok("solve.run", json!({}), root)["issues"],
        json!([]),
        "{at}"
    );
    assert_eq!(
        ok("design.run", json!({}), root)["issues"],
        json!([]),
        "{at}"
    );
    let found = ok("verify.all", json!({"scope": "design"}), root);
    assert_eq!(found["issues"], json!([]), "{at}");
    ok("export.all", json!({}), root);
    let text = fs::read_to_string(root.join("out/model.ifc")).unwrap();
    let sides = &case["ifc"][1];
    let profile = format!("{}.,{}.);", sides[0], sides[1]);
    let mut lines = text.lines();
    let has = |l: &str| l.contains("IFCRECTANGLEPROFILEDEF") && l.ends_with(&profile);
    assert!(lines.any(has), "{at}: {profile}");
}

fn check(name: &str) {
    let file = read(&tests_dir().join(format!("struct/{name}.json")));
    for (n, case) in file["cases"].as_array().unwrap().iter().enumerate() {
        let dir = tempfile::tempdir().unwrap();
        let root = &dir.path().join("house");
        match case["brief"].as_str() {
            Some(brief) => planned(root, brief, case["variant"].as_str().unwrap()),
            None => sample(root, case),
        }
        let before = model(root);
        let mut kept = String::new();
        for (i, step) in case["steps"].as_array().unwrap().iter().enumerate() {
            let at = format!("{name}, case {n}, step {i}");
            let Some(op) = step["op"].as_str() else {
                let now = frame(root);
                match (&step["keep"], &step["same"], &step["differs"]) {
                    (Value::Bool(true), ..) => kept = now,
                    (_, Value::Bool(true), _) => assert_eq!(now, kept, "{at}"),
                    (_, _, Value::Bool(true)) => assert_ne!(now, kept, "{at}"),
                    _ => panic!("{at}: {step}"),
                }
                continue;
            };
            let r = call(op, step["args"].clone(), root);
            match step.get("refused") {
                Some(wanted) => refused(&r, wanted, &at),
                None => {
                    assert!(r.ok, "{at}: {}", r.to_json());
                    let wanted = step.get("answer").cloned().unwrap_or(json!({}));
                    there(&r.result.unwrap(), &wanted, &at);
                }
            }
        }
        ends(root, case, &before, &format!("{name}, case {n}"));
    }
}

#[test]
fn design_set_fx01_a_floor_of_one_thickness() {
    check("fx01");
}

#[test]
fn design_set_fx02_a_release_gives_the_former_frame() {
    check("fx02");
}

#[test]
fn design_set_fx03_columns_with_two_sides_on_the_whole_way() {
    check("fx03");
}

#[test]
fn design_set_fx04_beams_there_is_no_room_for() {
    check("fx04");
}

#[test]
fn design_set_fx05_one_concrete_for_the_frame() {
    check("fx05");
}

#[test]
fn design_set_fx06_the_plan_changes() {
    check("fx06");
}

#[test]
fn design_set_fx07_limits_and_what_is_sold() {
    check("fx07");
}

#[test]
fn design_set_fx08_a_number_before_a_word() {
    check("fx08");
}

/// A dry run writes nothing down, and the words of the person are kept with the size, with the
/// line of the journal that has them.
#[test]
fn design_set_keeps_the_words() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    sample(root, &json!({"house": "house-a"}));
    let args = json!({
        "sizes": [{"of": "col-4", "b_mm": 300, "h_mm": 500}],
        "quote": "  the corner column 30 by 50 ",
    });
    let mut c = Call::new("design.set");
    c.args = args.clone();
    c.project = Some(root.display().to_string());
    c.reason = Some("test".into());
    c.dry_run = true;
    let dry = dispatch(&c, &Env::new(Actor::User, Channel::Cli));
    assert!(dry.ok, "{}", dry.to_json());
    assert!(model(root).design_settings.sizes.is_empty());
    let status = || ok("project.status", json!({}), root)["fixed"].clone();
    assert_eq!(status(), Value::Null);
    let r = call("design.set", args, root);
    let seq = r.seq.unwrap();
    let sides = json!({"b_mm": 300, "h_mm": 500});
    assert_eq!(status(), json!({"sizes": [{"of": "col-4", "size": sides}]}));
    let kept = serde_json::to_value(&model(root).design_settings.sizes).unwrap();
    assert_eq!(
        kept,
        json!([{
            "of": "col-4", "b_mm": 300, "h_mm": 500,
            "source": {"kind": "user", "op": seq, "quote": "the corner column 30 by 50"},
        }])
    );
    // An edit of the drawing is kept with the file and the place in it; one of the two.
    let from = json!({"file": "edited/2/passport.json", "pointer": "/changes/3"});
    let args = json!({"sizes": [{"of": "col-4", "b_mm": 300, "h_mm": 400}], "from": from});
    ok("design.set", args.clone(), root);
    let kept = serde_json::to_value(&model(root).design_settings.sizes[0].source).unwrap();
    assert_eq!(
        kept,
        json!({"kind": "file", "file": "edited/2/passport.json", "pointer": "/changes/3"})
    );
    let mut both = args;
    both["quote"] = json!("as well");
    let r = call("design.set", both, root);
    let e = r.error.unwrap();
    assert_eq!(
        (e.code.as_str(), &e.data["reason"]),
        ("bad-args", &json!("size-source"))
    );
}
