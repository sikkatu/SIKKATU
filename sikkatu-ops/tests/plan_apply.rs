// SPDX-License-Identifier: AGPL-3.0-or-later
//! `plan.apply` and the local edits of a plan through `dispatch` (PR 3.5): a variant of
//! a run goes into the model in one change, numbered from its counters, with the hash
//! of the brief in `arch.derived_from`; a second variant is destructive and needs a
//! reason; a run made for another brief, a missing run and a missing variant are
//! refused; `arch.move_wall`, `arch.resize_room` and `arch.swap_rooms` change the plan
//! or are refused with their reasons; a repeated `brief.confirm` keeps the brief as it
//! was.

use std::fs;
use std::path::Path;

use serde_json::{json, Value};
use sikkatu_model::{content_hash, from_json_str, OpeningKind, Project, Severity, Timestamp, Uuid};
use sikkatu_ops::{dispatch, Actor, Call, Channel, Env, Journal, Reply};
use sikkatu_verify::plan_issues;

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

/// No error of the checks of the model and of the plan.
fn sound(p: &Project) {
    let (issues, _) = plan_issues(p);
    let errors: Vec<_> = issues
        .iter()
        .chain(&sikkatu_model::validate(p))
        .filter(|i| i.severity == Severity::Error)
        .map(|i| i.message.clone())
        .collect();
    assert!(errors.is_empty(), "{errors:?}");
}

fn max_number<'a>(ids: impl Iterator<Item = &'a str>) -> u64 {
    ids.filter_map(|s| sikkatu_model::split_id(s).map(|(_, n)| n))
        .max()
        .unwrap_or(0)
}

#[test]
fn apply_writes_a_variant_in_one_change() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("b01");
    let run_id = planned(&p, "b01");
    let program: Vec<String> = model(&p)
        .brief
        .program
        .iter()
        .map(|r| r.id.to_string())
        .collect();
    // PR 3.10: the run names the line that made it.
    let made: Value = serde_json::from_str(
        &fs::read_to_string(p.join("runs").join(&run_id).join("made.json")).unwrap(),
    )
    .unwrap();
    let generated = Journal::new(&p)
        .lines()
        .unwrap()
        .into_iter()
        .rfind(|l| l.op == "plan.generate")
        .unwrap();
    assert_eq!(made["seq"], generated.seq);
    // PR 3.10: a dry run reads the run itself and gives the same model as the call.
    let journal = fs::read(p.join("ops.jsonl")).unwrap();
    let mut c = off("plan.apply", json!({"run": run_id, "candidate": "c1"}), &p);
    c.dry_run = true;
    let dry = dispatch(&c, &user());
    assert!(dry.ok, "{}", dry.to_json());
    assert_eq!(fs::read(p.join("ops.jsonl")).unwrap(), journal);
    let r = apply(&p, &run_id, "c1", None);
    assert!(r.ok, "{}", r.to_json());
    assert_eq!(dry.model_hash, r.model_hash);
    assert_eq!(serde_json::to_value(r.effect).unwrap(), "additive");
    let seq = r.seq.unwrap();
    let v = r.result.unwrap();
    let m = model(&p);
    assert_eq!(v["rooms"], m.arch.spaces.len());
    assert!(v["doors"].as_u64().unwrap() >= 1 && v["windows"].as_u64().unwrap() >= 1);
    assert_eq!(v["roofs"], 1);
    assert_eq!(v["frame_removed"], false);
    assert!(v.get("services_removed").is_none(), "{v}");
    assert_eq!(
        m.arch.derived_from,
        Some(sikkatu_model::plan_inputs_hash(&m).unwrap()),
        "the hash of the inputs of the plan"
    );
    // The rooms of the program keep their ids; every element has the origin of the line.
    for id in &program {
        assert!(m.arch.spaces.iter().any(|s| s.id.as_str() == id), "{id}");
    }
    let origins = m
        .arch
        .walls
        .iter()
        .map(|w| w.origin.as_ref())
        .chain(m.arch.openings.iter().map(|o| o.origin.as_ref()))
        .chain(m.lib.opening_types.iter().map(|t| t.origin.as_ref()))
        .chain(m.levels.iter().map(|l| l.origin.as_ref()));
    for o in origins {
        let o = o.expect("an origin");
        assert_eq!((o.op.get(), o.rule.as_str()), (seq, "plan.apply"));
    }
    // Doors that swing say how; the plan passes its checks.
    assert!(m
        .arch
        .openings
        .iter()
        .any(|o| o.kind == OpeningKind::Door && o.swing.is_some()));
    sound(&m);
    let walls_before = max_number(m.arch.walls.iter().map(|w| w.id.as_str()));
    let materials = m.lib.materials.len();

    // What the user has said of the building services stays with another plan; what was
    // designed for this one goes with it (PR 8.2).
    let tank = json!({"dhw": {"t_tank_c": 65}, "quote": "the tank at 65"});
    let r = run("mep.set", tank, &p, None);
    assert!(r.ok, "{}", r.to_json());
    let file = p.join("project.json");
    let mut v: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    v["mep"]["equipment"] = json!([{"id": "eqp-1", "kind": "tank", "pos_mm": [0, 0, 0]}]);
    fs::write(&file, v.to_string()).unwrap();
    // A second variant replaces the first: destructive, so it needs a reason.
    let r = apply(&p, &run_id, "c2", None);
    assert_eq!(
        (code(&r), reason(&r)),
        ("bad-args", json!("reason-required"))
    );
    let r = apply(&p, &run_id, "c2", Some("the second variant"));
    assert!(r.ok, "{}", r.to_json());
    assert_eq!(serde_json::to_value(r.effect).unwrap(), "destructive");
    assert_eq!(r.result.unwrap()["services_removed"], true);
    let m = model(&p);
    assert_eq!(m.mep.element_count(), 0);
    let dhw = m.mep.inputs.dhw.as_ref().unwrap();
    assert_eq!(dhw.t_tank_c.as_ref().unwrap().value.0, 65.0);
    // New numbers from the counters, none of the first variant's again; the same
    // materials are not copied.
    for w in &m.arch.walls {
        assert!(w.id.number() > walls_before, "{}", w.id.as_str());
    }
    assert_eq!(m.lib.materials.len(), materials);
    sound(&m);
}

#[test]
fn a_stale_run_a_missing_run_or_variant_is_refused() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("b02");
    let run_id = planned(&p, "b02");
    let r = apply(&p, &run_id, "c9", None);
    assert_eq!((code(&r), reason(&r)), ("bad-args", json!("arg-invalid")));
    let r = apply(&p, &run_id, "c5", None);
    assert_eq!(
        (code(&r), reason(&r)),
        ("bad-args", json!("plan-candidate-missing"))
    );
    let r = apply(&p, "plan-000000000000", "c1", None);
    assert_eq!(
        (code(&r), reason(&r)),
        ("op-failed", json!("plan-run-missing"))
    );
    // A wish the plan does not depend on, said after the run: the run still applies
    // (PR 3.15).
    let r = run(
        "brief.parse",
        // "We want solar panels on the roof."
        json!({"text": "\u{425}\u{43e}\u{442}\u{438}\u{43c} \u{441}\u{43e}\u{43b}\u{43d}\u{435}\u{447}\u{43d}\u{44b}\u{435} \u{43f}\u{430}\u{43d}\u{435}\u{43b}\u{438} \u{43d}\u{430} \u{43a}\u{440}\u{44b}\u{448}\u{435}."}),
        &p,
        None,
    );
    assert!(r.ok, "{}", r.to_json());
    let r = apply(&p, &run_id, "c1", None);
    assert!(r.ok, "{}", r.to_json());
    // The brief changes after the run: the run is stale and the model stays.
    let before = fs::read(p.join("project.json")).unwrap();
    let r = run(
        "brief.parse",
        // "One more storeroom is needed."
        json!({"text": "\u{415}\u{449}\u{451} \u{43d}\u{443}\u{436}\u{43d}\u{430} \u{43a}\u{43b}\u{430}\u{434}\u{43e}\u{432}\u{430}\u{44f}."}),
        &p,
        None,
    );
    assert!(r.ok, "{}", r.to_json());
    let changed = fs::read(p.join("project.json")).unwrap();
    assert_ne!(before, changed);
    let r = apply(&p, &run_id, "c1", Some("the variant again"));
    assert_eq!(
        (code(&r), reason(&r)),
        ("op-failed", json!("plan-run-stale"))
    );
    assert_eq!(r.error.unwrap().data["brief_changed"], true);
    assert_eq!(fs::read(p.join("project.json")).unwrap(), changed);
}

#[test]
fn local_edits_change_the_plan_or_say_why_not() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("b02");
    let run_id = planned(&p, "b02");
    assert!(apply(&p, &run_id, "c1", None).ok);
    let m = model(&p);

    // Refusals before any change.
    let r = run(
        "arch.move_wall",
        json!({"id": "wal-999", "offset_mm": 100}),
        &p,
        Some("t"),
    );
    assert_eq!((code(&r), reason(&r)), ("bad-args", json!("id-unknown")));
    let inner: Vec<&sikkatu_model::Wall> = m.arch.walls.iter().filter(|w| !w.external).collect();
    let r = run(
        "arch.move_wall",
        json!({"id": inner[0].id.as_str(), "offset_mm": 50}),
        &p,
        Some("t"),
    );
    assert_eq!((code(&r), reason(&r)), ("bad-args", json!("arg-lattice")));
    let first = m.arch.spaces[0].id.as_str().to_string();
    let r = run(
        "arch.swap_rooms",
        json!({"a": first, "b": first}),
        &p,
        Some("t"),
    );
    assert_eq!((code(&r), reason(&r)), ("bad-args", json!("same-room")));
    let stair = m
        .arch
        .spaces
        .iter()
        .find(|s| s.kind == sikkatu_model::RoomKind::Stair)
        .unwrap();
    let r = run(
        "arch.swap_rooms",
        json!({"a": stair.id.as_str(), "b": first}),
        &p,
        Some("t"),
    );
    assert_eq!((code(&r), reason(&r)), ("bad-args", json!("room-fixed")));
    let r = run("arch.resize_room", json!({"id": first}), &p, Some("t"));
    assert_eq!((code(&r), reason(&r)), ("bad-args", json!("arg-missing")));

    // A wall inside moves by one step of the lattice; the plan stays sound.
    let mut moved = false;
    for w in &inner {
        for step in [100, -100] {
            let r = run(
                "arch.move_wall",
                json!({"id": w.id.as_str(), "offset_mm": step}),
                &p,
                Some("move a wall"),
            );
            if !r.ok {
                assert_eq!(code(&r), "rolled-back", "{}", r.to_json());
                continue;
            }
            let after = model(&p);
            let n = after.arch.walls.iter().find(|x| x.id == w.id).unwrap();
            let across = |x: &sikkatu_model::Wall| {
                if x.a.1 == x.b.1 {
                    x.a.1 .0
                } else {
                    x.a.0 .0
                }
            };
            assert_eq!(across(n), across(w) + step, "{}", w.id.as_str());
            sound(&after);
            moved = true;
            break;
        }
        if moved {
            break;
        }
    }
    assert!(moved, "no wall inside could move one step");

    // A bedroom grows or shrinks by one step.
    let m = model(&p);
    let mut resized = false;
    for s in m
        .arch
        .spaces
        .iter()
        .filter(|s| s.kind == sikkatu_model::RoomKind::Bedroom)
    {
        let xs: Vec<i64> = s.contour.iter().map(|v| v.0 .0).collect();
        let w = xs.iter().max().unwrap() - xs.iter().min().unwrap();
        for step in [100, -100] {
            let r = run(
                "arch.resize_room",
                json!({"id": s.id.as_str(), "width_mm": w + step}),
                &p,
                Some("resize a room"),
            );
            if r.ok {
                let after = model(&p);
                let n = after.arch.spaces.iter().find(|x| x.id == s.id).unwrap();
                let xs: Vec<i64> = n.contour.iter().map(|v| v.0 .0).collect();
                assert_eq!(
                    xs.iter().max().unwrap() - xs.iter().min().unwrap(),
                    w + step
                );
                sound(&after);
                resized = true;
                break;
            }
        }
        if resized {
            break;
        }
    }
    assert!(resized, "no bedroom could change its width");

    // Two rooms of one storey trade places; the openings of the storey are placed anew.
    let m = model(&p);
    let mut swapped = false;
    let rooms: Vec<&sikkatu_model::Space> = m
        .arch
        .spaces
        .iter()
        .filter(|s| s.kind != sikkatu_model::RoomKind::Stair)
        .collect();
    'outer: for (i, a) in rooms.iter().enumerate() {
        for b in rooms[i + 1..].iter().filter(|b| b.level == a.level) {
            let r = run(
                "arch.swap_rooms",
                json!({"a": a.id.as_str(), "b": b.id.as_str()}),
                &p,
                Some("swap two rooms"),
            );
            if r.ok {
                let after = model(&p);
                let get = |id: &sikkatu_model::SpcId| {
                    after
                        .arch
                        .spaces
                        .iter()
                        .find(|x| &x.id == id)
                        .unwrap()
                        .contour
                        .clone()
                };
                assert_eq!(
                    get(&a.id),
                    b.contour,
                    "{} takes the place of {}",
                    a.id,
                    b.id
                );
                assert_eq!(get(&b.id), a.contour);
                sound(&after);
                swapped = true;
                break 'outer;
            }
        }
    }
    assert!(swapped, "no two rooms could trade places");
}

#[test]
fn a_repeated_confirmation_keeps_the_brief() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("b01");
    assert!(run("project.new", json!({"title": "b01"}), &p, None).ok);
    let text = fs::read_to_string(format!(
        "{}/../tests/briefs/b01.txt",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap();
    assert!(run("brief.parse", json!({"text": text.trim()}), &p, None).ok);
    confirm(&p);
    let once = model(&p).brief;
    confirm(&p);
    let twice = model(&p).brief;
    assert_eq!(
        once.confirmed, twice.confirmed,
        "the first confirmation stays"
    );
    assert_eq!(content_hash(&once).unwrap(), content_hash(&twice).unwrap());
}

/// PR 3.14: a wish of the user's words the plan does is kept by the edits. A bedroom of
/// b02 is told to look out on the facade its windows face; a swap that takes it where
/// it has no window on that facade is rolled back with `brief-unmet`, and the model
/// stays as it was.
#[test]
fn an_edit_does_not_undo_a_wish_the_plan_does() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("b02");
    let run_id = planned(&p, "b02");
    assert!(apply(&p, &run_id, "c1", None).ok);
    let mut m = model(&p);
    // The facade each bedroom's windows face, by the side of its outside walls.
    let facing = |m: &Project, id: &sikkatu_model::SpcId| -> Vec<sikkatu_model::Facade> {
        let mut q = m.clone();
        let all = [
            sikkatu_model::Facade::N,
            sikkatu_model::Facade::E,
            sikkatu_model::Facade::S,
            sikkatu_model::Facade::W,
        ];
        all.into_iter()
            .filter(|f| {
                let r = q.brief.program.iter_mut().find(|r| &r.id == id).unwrap();
                r.glazing = Some(sikkatu_model::Fact::new(
                    sikkatu_model::Glazing {
                        share: None,
                        to_floor: None,
                        operation: None,
                        side: Some(*f),
                        sides: None,
                    },
                    sikkatu_model::Source::User {
                        op: std::num::NonZeroU64::new(1).unwrap(),
                        quote: "a view to that side".into(),
                    },
                ));
                sikkatu_verify::brief_issues(&q).is_empty()
            })
            .collect()
    };
    let bedrooms: Vec<sikkatu_model::SpcId> = m
        .arch
        .spaces
        .iter()
        .filter(|s| s.kind == sikkatu_model::RoomKind::Bedroom)
        .map(|s| s.id.clone())
        .collect();
    let (id, side) = bedrooms
        .iter()
        .find_map(|id| facing(&m, id).first().map(|f| (id.clone(), *f)))
        .expect("a bedroom with a window");
    let r = m.brief.program.iter_mut().find(|r| r.id == id).unwrap();
    r.glazing = Some(sikkatu_model::Fact::new(
        sikkatu_model::Glazing {
            share: None,
            to_floor: None,
            operation: None,
            side: Some(side),
            sides: None,
        },
        sikkatu_model::Source::User {
            op: std::num::NonZeroU64::new(1).unwrap(),
            quote: "a view to that side".into(),
        },
    ));
    fs::write(p.join("project.json"), m.to_canonical_json().unwrap()).unwrap();
    let level = m
        .arch
        .spaces
        .iter()
        .find(|s| s.id == id)
        .unwrap()
        .level
        .clone();
    let others: Vec<sikkatu_model::SpcId> = m
        .arch
        .spaces
        .iter()
        .filter(|s| s.level == level && s.id != id && s.kind != sikkatu_model::RoomKind::Stair)
        .map(|s| s.id.clone())
        .collect();
    let mut kept = false;
    for o in &others {
        let before = model(&p);
        let r = run(
            "arch.swap_rooms",
            json!({"a": id.as_str(), "b": o.as_str()}),
            &p,
            Some("swap"),
        );
        if r.ok {
            // A swap that is made keeps the wish.
            assert!(sikkatu_verify::brief_issues(&model(&p)).is_empty());
            continue;
        }
        let wishes: Vec<_> = r
            .error
            .iter()
            .flat_map(|e| &e.issues)
            .filter(|i| i.code == sikkatu_model::Code::BriefUnmet)
            .collect();
        if code(&r) == "rolled-back" && !wishes.is_empty() {
            assert_eq!(wishes[0].ids, [id.to_string()]);
            assert_eq!(model(&p).arch, before.arch, "the model stays as it was");
            kept = true;
            break;
        }
    }
    assert!(kept, "no swap took the bedroom away from its facade");
}

/// Another roof over a finished plan (PR 5.7): the user says what he wants, confirms the
/// brief, and `arch.fit_roof` puts it over the rooms as they are, edits and all; the plan is
/// current again and no other has to be made.
#[test]
fn another_roof_over_the_same_plan() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("b02");
    let run_id = planned(&p, "b02");
    assert!(apply(&p, &run_id, "c1", None).ok);
    let was = model(&p);
    let codes = || -> Vec<String> {
        let r = run("verify.all", json!({"scope": "plan"}), &p, None);
        let issues = r.result.as_ref().unwrap()["issues"].clone();
        let codes = issues.as_array().unwrap().iter();
        codes.map(|i| i["code"].as_str().unwrap().into()).collect()
    };
    let has = |code: &str| codes().iter().any(|c| c == code);
    let fresh = codes();
    let fit = || {
        run(
            "arch.edit_batch",
            json!({"edits": [{"op": "arch.fit_roof", "args": {}}]}),
            &p,
            Some("another roof"),
        )
    };
    let words = "A hip roof, slope 35 degrees, 20 degrees at the edges. The eaves shorter.";
    assert!(run("brief.parse", json!({"text": words}), &p, None).ok);
    confirm(&p);
    assert!(has("stale-plan"), "{:?}", codes());
    let r = fit();
    assert!(r.ok, "{}", r.to_json());
    let told = r.result.as_ref().unwrap()["roof"].as_str().unwrap();
    assert!(
        told.contains("20\u{b0}") && told.contains("35\u{b0}"),
        "{told}"
    );
    let now = model(&p);
    sound(&now);
    assert_eq!(codes(), fresh);
    // The rooms, the doors and the windows stay; the roof keeps its number.
    assert_eq!(now.arch.spaces, was.arch.spaces);
    assert_eq!(now.arch.openings, was.arch.openings);
    let roof = &now.arch.roofs[0];
    assert_eq!(roof.id, was.arch.roofs[0].id);
    assert_eq!(roof.kind, sikkatu_model::RoofKind::Hip);
    assert_eq!(
        (roof.slope_deg.0, roof.edge.unwrap().slope_deg.0),
        (35.0, 20.0)
    );
    assert_eq!(roof.overhang_mm.0, 500);
    assert!(now.arch.derived_from.is_some() && now.arch.derived_from != was.arch.derived_from);
    assert_eq!(now.arch.rooms_from, was.arch.rooms_from);
    // Once more room is asked for, a roof alone does not make the plan current.
    let more = "One more bedroom, three bedrooms in all. A gable roof.";
    assert!(run("brief.parse", json!({"text": more}), &p, None).ok);
    confirm(&p);
    assert!(fit().ok);
    let now = model(&p);
    assert_eq!(now.arch.roofs[0].kind, sikkatu_model::RoofKind::Gable);
    assert!(has("stale-plan"), "{:?}", codes());
}

/// `arch.edit_batch` (PR 3.14): local edits in their order as one change, the checks after
/// the last. A move the checks roll back alone stands in a batch with the move that takes
/// it back; a batch is one line of the journal; a step refused names itself and changes
/// nothing.
#[test]
fn a_batch_of_edits_is_one_change_judged_after_the_last() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("b02");
    let run_id = planned(&p, "b02");
    assert!(apply(&p, &run_id, "c1", None).ok);
    let m = model(&p);
    // A move the checks roll back on its own.
    let mut lone = None;
    'walls: for w in &m.arch.walls {
        for step in [600, -600, 300, -300] {
            let r = run(
                "arch.move_wall",
                json!({"id": w.id.as_str(), "offset_mm": step}),
                &p,
                Some("try"),
            );
            if code(&r) == "rolled-back" {
                lone = Some((w.id.clone(), step));
                break 'walls;
            }
            if r.ok {
                // Back to the plan as it was.
                let r = run(
                    "arch.move_wall",
                    json!({"id": w.id.as_str(), "offset_mm": -step}),
                    &p,
                    Some("back"),
                );
                assert!(r.ok, "{}", r.to_json());
            }
        }
    }
    let (id, step) = lone.expect("a move the checks roll back");
    let before = model(&p);
    let lines = Journal::new(&p).lines().unwrap().len();
    let r = run(
        "arch.edit_batch",
        json!({"edits": [
            {"op": "arch.move_wall", "args": {"id": id.as_str(), "offset_mm": step}},
            {"op": "arch.move_wall", "args": {"id": id.as_str(), "offset_mm": -step}},
        ]}),
        &p,
        Some("there and back"),
    );
    assert!(r.ok, "{}", r.to_json());
    assert_eq!(r.result.as_ref().unwrap()["edits"], json!(2));
    assert_eq!(Journal::new(&p).lines().unwrap().len(), lines + 1);
    let after = model(&p);
    let shape = |m: &Project| -> Vec<(String, Vec<sikkatu_model::Xy>)> {
        m.arch
            .spaces
            .iter()
            .map(|s| (s.id.to_string(), s.contour.clone()))
            .collect()
    };
    assert_eq!(shape(&after), shape(&before));
    // A step refused names itself; nothing changes.
    let r = run(
        "arch.edit_batch",
        json!({"edits": [
            {"op": "arch.move_wall", "args": {"id": id.as_str(), "offset_mm": 100}},
            {"op": "arch.resize_room", "args": {"id": "spc-999", "width_mm": 3000}},
        ]}),
        &p,
        Some("t"),
    );
    assert_eq!((code(&r), reason(&r)), ("bad-args", json!("id-unknown")));
    let e = r.error.as_ref().unwrap();
    assert_eq!(e.data["edit"], json!(1));
    assert_eq!(e.data["path"], json!("/edits/1/args/id"));
    assert_eq!(shape(&model(&p)), shape(&before));
    // Arguments of a step are checked before anything runs; so are the operations and the
    // number of steps.
    let r = run(
        "arch.edit_batch",
        json!({"edits": [{"op": "arch.move_wall", "args": {"id": id.as_str(), "offset_mm": 50}}]}),
        &p,
        Some("t"),
    );
    assert_eq!((code(&r), reason(&r)), ("bad-args", json!("arg-lattice")));
    let r = run(
        "arch.edit_batch",
        json!({"edits": [{"op": "plan.apply", "args": {}}]}),
        &p,
        Some("t"),
    );
    assert_eq!((code(&r), reason(&r)), ("bad-args", json!("arg-invalid")));
    let many: Vec<Value> = (0..13)
        .map(|_| json!({"op": "arch.move_wall", "args": {"id": id.as_str(), "offset_mm": 100}}))
        .collect();
    let r = run("arch.edit_batch", json!({"edits": many}), &p, Some("t"));
    assert_eq!((code(&r), reason(&r)), ("bad-args", json!("arg-range")));
}
