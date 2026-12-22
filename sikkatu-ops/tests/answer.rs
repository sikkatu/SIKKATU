// SPDX-License-Identifier: AGPL-3.0-or-later
//! `answer.read` through `dispatch` (PR 3.18): the answer the user gives to a sheet of
//! variants in SikkatuCAD, in the form that app writes (`docs/API.md` there, "An answer to
//! a sheet of plans"). The variant chosen goes to `plan.apply`, a remark at a place of the
//! plan has its storey, its room and its point, the user's own words go to `brief.parse`;
//! an answer to another project, of another version or to a sheet changed since is told
//! apart; the model does not change and the journal repeats.

use std::fs;
use std::path::Path;

use serde_json::{json, Value};
use sikkatu_model::{from_json_str, sha256_hex, Project, Timestamp, Uuid};
use sikkatu_ops::{dispatch, Actor, Call, Channel, Env, Journal, Reply};

fn clock() -> Timestamp {
    Timestamp::parse("2026-03-01T00:00:00Z").unwrap()
}

fn uuid() -> Result<Uuid, String> {
    Uuid::parse("00000000-0000-4000-8000-000000000001").map_err(|e| e.to_string())
}

fn user() -> Env<'static> {
    let mut e = Env::new(Actor::User, Channel::Cli);
    e.clock = clock;
    e.uuid = uuid;
    e
}

fn off(op: &str, args: Value, project: &Path) -> Call {
    let mut c = Call::new(op);
    c.args = args;
    c.project = Some(project.display().to_string());
    c.llm = Some("off".into());
    c
}

fn run(op: &str, args: Value, project: &Path, reason: Option<&str>) -> Reply {
    let mut c = off(op, args, project);
    c.reason = reason.map(str::to_string);
    dispatch(&c, &user())
}

fn code(r: &Reply) -> &'static str {
    r.error.as_ref().map_or("ok", |e| e.code.as_str())
}

fn reason(r: &Reply) -> Value {
    r.error.as_ref().map_or(Value::Null, |e| {
        e.data.get("reason").cloned().unwrap_or(Value::Null)
    })
}

fn model(dir: &Path) -> Project {
    from_json_str(&fs::read_to_string(dir.join("project.json")).unwrap()).unwrap()
}

/// A project with the brief `name` read without a model, confirmed and planned: the run.
fn planned(dir: &Path, name: &str) -> String {
    assert!(run("project.new", json!({"title": name}), dir, None).ok);
    let text = fs::read_to_string(format!(
        "{}/../tests/briefs/{name}.txt",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap();
    for reply in text.split("\n---\n") {
        let r = run("brief.parse", json!({"text": reply.trim()}), dir, None);
        assert!(r.ok, "{name}: {}", r.to_json());
    }
    confirm(dir);
    let r = run("plan.generate", json!({}), dir, None);
    assert!(r.ok, "{name}: {}", r.to_json());
    r.result.unwrap()["run"].as_str().unwrap().to_string()
}

fn confirm(dir: &Path) -> Reply {
    let s = run("brief.summary", json!({}), dir, None);
    let hash = s.result.unwrap()["summary_hash"]
        .as_str()
        .unwrap()
        .to_string();
    let r = run(
        "brief.confirm",
        json!({"summary_hash": hash, "owner_reply": "yes"}),
        dir,
        None,
    );
    assert!(r.ok, "{}", r.to_json());
    r
}

fn apply(dir: &Path, run_id: &str, cand: &str, why: Option<&str>) -> Reply {
    run(
        "plan.apply",
        json!({"run": run_id, "candidate": cand}),
        dir,
        why,
    )
}

/// The answer as SikkatuCAD writes it beside the sheet, to the sheet of `run_id`.
fn answer(dir: &Path, run_id: &str, choice: Value, variants: Value, notes: Value) -> Value {
    let sheet = fs::read(dir.join("runs").join(run_id).join("variants.dxf")).unwrap();
    json!({
        "format": "sikkatucad-answer", "version": 1,
        "sheet": {"name": "variants.dxf", "sha256": sha256_hex(&sheet).as_str()},
        "run": run_id, "choice": choice, "variants": variants, "notes": notes,
        "text": "all of it in sentences", "language": "en",
        "time": "2026-12-22T17:11:09Z", "app": "1.3.5",
    })
}

const FILE: &str = "inputs/variants.answer.json";

fn put(dir: &Path, v: &Value) {
    fs::create_dir_all(dir.join("inputs")).unwrap();
    fs::write(dir.join(FILE), serde_json::to_vec_pretty(v).unwrap()).unwrap();
}

fn read(dir: &Path) -> Reply {
    run("answer.read", json!({"file": FILE}), dir, None)
}

fn ok(r: Reply) -> Value {
    assert!(r.ok, "{}", r.to_json());
    r.result.unwrap()
}

/// The middle of the caption of a room of variant `cand` on the sheet, found again in the
/// file by the words of the room: the point the user taps.
fn tap(dir: &Path, run_id: &str, name: &str, nth: usize) -> [i64; 2] {
    let text = fs::read_to_string(dir.join("runs").join(run_id).join("variants.dxf")).unwrap();
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    let mut found = Vec::new();
    let (mut x, mut y, mut mtext) = (0.0, 0.0, false);
    for p in lines.chunks(2).filter(|p| p.len() == 2) {
        match p[0] {
            "0" => mtext = p[1] == "MTEXT",
            "10" => x = p[1].parse().unwrap_or(0.0),
            "20" => y = p[1].parse().unwrap_or(0.0),
            "1" if mtext && p[1].starts_with(name) => found.push([x, y]),
            _ => {}
        }
    }
    found.sort_by(|a: &[f64; 2], b| a[0].total_cmp(&b[0]));
    let at = found[nth];
    [at[0].round() as i64, at[1].round() as i64]
}

#[test]
fn the_choice_goes_to_plan_apply() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("b01");
    let run_id = planned(&p, "b01");
    let kitchen = model(&p)
        .brief
        .program
        .iter()
        .find(|r| r.kind == sikkatu_model::RoomKind::Kitchen)
        .map(|r| (r.id.to_string(), r.name.clone()))
        .unwrap();
    // One caption of the kitchen in each column: the second is that of c2.
    let at = tap(&p, &run_id, &kitchen.1, 1);
    let mut a = answer(
        &p,
        &run_id,
        json!("c2"),
        json!([
            {"id": "c1", "score": 3, "remark": "The hall is dark."},
            {"id": "c2", "score": 5, "remark": " The best one. "},
            {"id": "c3", "score": null, "remark": null},
        ]),
        json!([
            {"variant": "c2", "storey": 1, "near": kitchen.1, "at": at, "text": "A window here."},
            {"variant": "c1", "storey": null, "near": null, "at": null, "text": "Why so long?"},
        ]),
    );
    // A field no reader knows yet is passed over.
    a["photo"] = json!({"name": "x.jpg"});
    a["notes"][0]["colour"] = json!("red");
    put(&p, &a);
    let before = fs::read(p.join("project.json")).unwrap();
    let v = ok(read(&p));
    assert_eq!(fs::read(p.join("project.json")).unwrap(), before);
    assert_eq!(v["run"], run_id.as_str());
    assert_eq!(v["sheet"], "same");
    assert_eq!(v["stale"], false);
    assert_eq!(v["choice"], "c2");
    assert_eq!(v["apply"], json!({"run": run_id, "candidate": "c2"}));
    assert_eq!(
        v["variants"],
        json!([
            {"id": "c1", "score": 3, "remark": "The hall is dark."},
            {"id": "c2", "score": 5, "remark": "The best one."},
            {"id": "c3", "score": null, "remark": null},
        ])
    );
    let n = &v["notes"][0];
    assert_eq!(n["room"], kitchen.1.as_str());
    assert_eq!(n["room_id"], kitchen.0.as_str());
    assert_eq!(n["text"], "A window here.");
    assert!(n["level"].is_string() && n["at_mm"][0].is_i64(), "{n}");
    assert_eq!(
        v["notes"][1],
        json!({"variant": "c1", "storey": null, "near": null, "text": "Why so long?"})
    );
    // The words of the variant chosen alone: the rest is of the others.
    assert_eq!(
        v["words"],
        json!(format!("The best one.\n{}: A window here.", kitchen.1))
    );

    // The answer stays in the project: the line names its bytes, and the file may go.
    let line = Journal::new(&p).lines().unwrap().pop().unwrap();
    assert_eq!(
        (line.op.as_str(), line.result.as_str()),
        ("answer.read", "ok")
    );
    assert_eq!(line.before, line.after);
    let blob = line.args["blob"].as_str().unwrap().to_string();
    assert_eq!(v["sha256"], blob.as_str());
    fs::remove_file(p.join(FILE)).unwrap();
    let again = ok(run("answer.read", json!({"blob": blob}), &p, None));
    assert_eq!(again["notes"], v["notes"]);

    // `apply` is what `plan.apply` takes, and the room of the remark keeps its id there;
    // the point of the remark stands in it.
    ok(run("plan.apply", v["apply"].clone(), &p, None));
    let m = model(&p);
    let room = m
        .arch
        .spaces
        .iter()
        .find(|s| s.id.as_str() == kitchen.0)
        .unwrap();
    let (xs, ys): (Vec<i64>, Vec<i64>) = room.contour.iter().map(|q| (q.0 .0, q.1 .0)).unzip();
    let (x, y) = (
        n["at_mm"][0].as_i64().unwrap(),
        n["at_mm"][1].as_i64().unwrap(),
    );
    assert!(
        xs.iter().min() < Some(&x) && Some(&x) < xs.iter().max(),
        "{x} {xs:?}"
    );
    assert!(
        ys.iter().min() < Some(&y) && Some(&y) < ys.iter().max(),
        "{y} {ys:?}"
    );

    let replay = ok(run("ops.replay", json!({}), &p, None));
    assert!(replay["stopped"].is_null(), "{replay}");
    let last = Journal::new(&p).lines().unwrap().pop().unwrap();
    assert_eq!(replay["after"], json!(last.after));
}

#[test]
fn without_a_choice_the_words_go_to_the_brief() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("b01");
    let run_id = planned(&p, "b01");
    // The answer itself in the call, as an agent takes it from SikkatuCAD.
    let a = answer(
        &p,
        &run_id,
        Value::Null,
        json!([
            {"id": "c1", "score": 2, "remark": "Too narrow."},
            {"id": "c2", "score": null, "remark": null},
            {"id": "c3", "score": 5, "remark": null},
        ]),
        json!([{"variant": "c3", "storey": 1, "near": "Hall", "at": [0, 0], "text": "Wider."}]),
    );
    let r = run("answer.read", json!({"data": a}), &p, None);
    let v = ok(r);
    assert_eq!(v["choice"], Value::Null);
    // The best mark is no choice.
    assert!(v.get("apply").is_none(), "{v}");
    assert_eq!(v["words"].as_str().unwrap().lines().count(), 2);
    assert!(v["words"].as_str().unwrap().starts_with("Too narrow.\n"));
    let line = Journal::new(&p).lines().unwrap().pop().unwrap();
    assert!(line.args.get("data").is_none() && line.args["blob"].is_string());

    // A dry run says the same and keeps nothing.
    let mut c = off("answer.read", json!({"data": a}), &p);
    c.dry_run = true;
    let dry = ok(dispatch(&c, &user()));
    assert_eq!(dry, v);
}

/// A later wish the plan does not depend on leaves the choice good, one it depends on makes
/// the answer stale; `project.status` lists the run just as long as `plan.apply` takes it.
#[test]
fn an_answer_to_variants_of_another_brief_is_stale() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("b01");
    let run_id = planned(&p, "b01");
    let marks = json!([{"id": "c1", "score": 4, "remark": null}]);
    put(&p, &answer(&p, &run_id, json!("c1"), marks, json!([])));
    let runs = |p: &Path| ok(run("project.status", json!({}), p, None))["plan_runs"].clone();
    // "We want solar panels on the roof."
    let solar = "\u{425}\u{43e}\u{442}\u{438}\u{43c} \u{441}\u{43e}\u{43b}\u{43d}\u{435}\u{447}\u{43d}\u{44b}\u{435} \u{43f}\u{430}\u{43d}\u{435}\u{43b}\u{438} \u{43d}\u{430} \u{43a}\u{440}\u{44b}\u{448}\u{435}.";
    ok(run("brief.parse", json!({"text": solar}), &p, None));
    let v = ok(read(&p));
    assert_eq!(
        (v["stale"].clone(), v["apply"]["candidate"].clone()),
        (json!(false), json!("c1"))
    );
    assert_eq!(runs(&p)[0]["run"], run_id.as_str());
    // "One more storeroom is needed."
    let store = "\u{415}\u{449}\u{451} \u{43d}\u{443}\u{436}\u{43d}\u{430} \u{43a}\u{43b}\u{430}\u{434}\u{43e}\u{432}\u{430}\u{44f}.";
    ok(run("brief.parse", json!({"text": store}), &p, None));
    let v = ok(read(&p));
    assert_eq!(v["stale"], true);
    assert_eq!(v["choice"], "c1");
    assert!(v.get("apply").is_none(), "{v}");
    assert_eq!(runs(&p), json!([]));
    assert_eq!(reason(&apply(&p, &run_id, "c1", None)), "plan-run-stale");
}

#[test]
fn what_is_no_answer_to_this_project_is_refused() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("b01");
    let run_id = planned(&p, "b01");
    let marks = json!([{"id": "c1", "score": 4, "remark": null}]);
    let notes =
        json!([{"variant": "c1", "storey": 1, "near": "Hall", "at": [100, -9000], "text": "?"}]);
    let good = answer(&p, &run_id, json!("c1"), marks, notes);

    // The sheet changed since: the choice holds, for the run is named by its variants; the
    // remark keeps what SikkatuCAD wrote and gets no point.
    let mut other = good.clone();
    other["sheet"]["sha256"] = json!("");
    put(&p, &other);
    let v = ok(read(&p));
    assert_eq!(
        (&v["sheet"], &v["apply"]["candidate"]),
        (&json!("other"), &json!("c1"))
    );
    assert_eq!(
        v["notes"][0],
        json!({"variant": "c1", "storey": 1, "near": "Hall", "text": "?"})
    );

    let refused = |change: &dyn Fn(&mut Value), want: &str| {
        let mut a = good.clone();
        change(&mut a);
        put(&p, &a);
        let r = read(&p);
        assert_eq!(
            (code(&r), reason(&r)),
            ("op-failed", json!(want)),
            "{}",
            r.to_json()
        );
        r.error.unwrap().message
    };
    let m = refused(&|a| a["version"] = json!(2), "answer-version");
    assert!(m.contains('2') && m.contains('1'), "{m}");
    let m = refused(
        &|a| a["run"] = json!("plan-000000000000"),
        "answer-run-missing",
    );
    assert!(m.contains("plan-000000000000"), "{m}");
    refused(&|a| a["format"] = json!("sketch"), "answer-invalid");
    refused(&|a| a["run"] = json!("../../etc"), "answer-invalid");
    refused(&|a| a["choice"] = json!("c9"), "answer-invalid");
    refused(
        &|a| a["notes"][0]["variant"] = json!("c9"),
        "answer-invalid",
    );
    refused(&|a| a["variants"][0]["score"] = json!(6), "answer-invalid");
    refused(&|a| a["variants"] = json!("c1"), "answer-invalid");
    fs::write(p.join(FILE), "not an answer").unwrap();
    assert_eq!(reason(&read(&p)), "answer-invalid");
    fs::remove_file(p.join(FILE)).unwrap();
    assert_eq!(reason(&read(&p)), "file-missing");

    let refuse = |args: Value| {
        let r = run("answer.read", args, &p, None);
        assert_eq!(code(&r), "bad-args", "{}", r.to_json());
        reason(&r)
    };
    refuse(json!({}));
    assert_eq!(refuse(json!({"file": "../b.json"})), "file-path");
    assert_eq!(
        refuse(json!({"file": "inputs/local/llm.json"})),
        "file-path"
    );
    refuse(json!({"file": FILE, "sheet": "x"}));
}
