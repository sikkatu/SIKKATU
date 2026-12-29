// SPDX-License-Identifier: AGPL-3.0-or-later
//! The exchange with SikkatuCAD (PR 6.10): what `out.publish` puts into the folder of a
//! project, in which order and what it leaves alone, what it asks to be shown, and what
//! `edits.fetch` brings back; against a stand-in of SikkatuCAD.

#[path = "../../sikkatu-verify/tests/common/cad.rs"]
mod cad;

use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use cad::{Cad, READS, TOKEN};
use serde_json::{json, Value};
use sikkatu_model::{from_json_str, sha256_hex, Project};
use sikkatu_ops::exchange::{present, published, write_link, PublishArgs};
use sikkatu_ops::{dispatch, edits, Actor, Call, Channel, Env, Reply, Store};
use tempfile::TempDir;

/// `tests/fixtures/house-a` in a directory of its own, and SikkatuCAD beside it.
struct House {
    dir: TempDir,
    cad: Cad,
}

impl House {
    fn new() -> House {
        let dir = tempfile::tempdir().unwrap();
        let text = fs::read_to_string(fixture().join("project.json")).unwrap();
        let model: Project = from_json_str(&text).unwrap();
        Store::create(&dir.path().join("house"), &model).unwrap();
        let house = House {
            dir,
            cad: Cad::start(),
        };
        house.link(house.cad.port, TOKEN);
        house.ok("loads.build", json!({}));
        house
    }

    fn root(&self) -> PathBuf {
        self.dir.path().join("house")
    }

    fn link(&self, port: u16, token: &str) {
        write_link(&self.dir.path().join("home/cad.json"), port, token).unwrap();
    }

    fn call(&self, op: &str, args: Value) -> Reply {
        let mut env = Env::new(Actor::Agent, Channel::Http);
        env.cad = Some(self.dir.path().join("home/cad.json"));
        env.trace = Some("test".to_string());
        let mut c = Call::new(op);
        c.args = args;
        c.reason = Some("a test".to_string());
        c.project = Some(self.root().display().to_string());
        dispatch(&c, &env)
    }

    /// The result of a call that has to go well.
    fn ok(&self, op: &str, args: Value) -> Value {
        let r = self.call(op, args);
        assert!(r.ok, "{}", r.to_json());
        r.result.unwrap()
    }

    /// The names of the files that the last calls have put there or taken away, in their order.
    fn moved(&self) -> Vec<String> {
        let all = self.cad.done();
        let files = all.iter().filter(|a| !a.starts_with("POST"));
        files
            .map(|a| a.replace(" /files/house/", " ").replace("PUT ", ""))
            .collect()
    }

    fn guid(&self, id: &str) -> String {
        self.guid_of(&[id])
    }

    /// The same of a part of an element.
    fn guid_of(&self, key: &[&str]) -> String {
        let text = fs::read_to_string(self.root().join("project.json")).unwrap();
        let model: Project = from_json_str(&text).unwrap();
        sikkatu_ifc::guid(model.meta.uuid.as_str(), key)
    }

    fn put(&self, name: &str, bytes: &[u8]) {
        let name = format!("house/{name}");
        self.cad.state().files.insert(name, bytes.to_vec());
    }
}

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures/house-a")
}

fn reasons(result: &Value) -> Vec<&str> {
    let all = result["findings"].as_array().unwrap();
    for f in all {
        assert_eq!(f["code"], "cad-api-unreachable");
        assert_eq!(f["severity"], "warning");
    }
    all.iter()
        .map(|f| f["data"]["reason"].as_str().unwrap())
        .collect()
}

#[test]
fn cad_api_publish_skips_same() {
    let h = House::new();
    // Nobody has released the house yet: it goes as a draft, and says so.
    let r = h.ok("out.publish", json!({}));
    assert_eq!(r["folder"], "house");
    assert_eq!(r["draft"], true);
    assert_eq!(r["findings"], json!([]));
    let mut moved = h.moved();
    moved[..2].sort_unstable();
    // The model after what is read beside it, its drawings too, and the folder makes itself known
    // last.
    let all = [
        "manifest.json",
        "model.loads.json",
        "A-01_plan-lvl-1.dxf",
        "A-02_plan-lvl-2.dxf",
        "A-10_roof.dxf",
        "A-20_sides-1.dxf",
        "A-30_sections-1.dxf",
        "A-31_sections-2.dxf",
        "A-40_doors-windows-1.dxf",
        "A-50_plot.dxf",
        "A-51_axes.dxf",
        "model.ifc",
        "folder.json",
    ];
    assert_eq!(moved, all);
    let folder = h.cad.json("house/folder.json");
    assert_eq!(folder["source"], "sikkatu");
    assert_eq!(folder["project"], "house");
    assert_eq!(folder["draft"], true);
    assert_eq!(h.cad.json("house/manifest.json")["draft"], true);
    let ifc = sha256_hex(&h.cad.state().files["house/model.ifc"]);
    assert_eq!(published(&h.root(), ifc.as_str())["draft"], true);

    // The same once more: nothing goes, not even the time.
    let r = h.ok("out.publish", json!({}));
    assert_eq!(r["published"], json!([]));
    assert_eq!(r["skipped"].as_array().unwrap().len(), all.len() - 1);
    assert_eq!(h.moved(), [""; 0]);

    // The release is of the same house: its manifest is new, and the title is the title.
    h.ok("export.all", json!({}));
    let r = h.ok("out.publish", json!({}));
    assert_eq!(r["draft"], false);
    assert_eq!(r["published"], json!(["manifest.json", "folder.json"]));
    let now = h.cad.json("house/folder.json");
    assert_ne!(now["title"], folder["title"]);
    assert_eq!(now["model_hash"], folder["model_hash"]);
}

#[test]
fn cad_api_publish_keeps_edited() {
    let h = House::new();
    h.ok("solve.run", json!({}));
    h.ok("out.publish", json!({}));
    assert!(h
        .cad
        .names()
        .contains(&"house/model.results.json".to_string()));
    let his = [
        "model.edited.ifc",
        "model.edited.json",
        "variants.answer.json",
        "sketch.dxf",
        "mine.txt",
    ];
    for name in his {
        h.put(name, b"his");
    }
    h.cad.done();
    // The house has changed, so that nobody has calculated it: what the calculation said of the
    // other one goes away before the new one comes, and nothing of the user does.
    let dir = h.root().join("runs");
    for e in fs::read_dir(&dir).unwrap().flatten() {
        if e.file_name() != "published" {
            fs::remove_dir_all(e.path()).unwrap();
        }
    }
    let r = h.ok("out.publish", json!({}));
    assert_eq!(r["deleted"], json!(["model.results.json"]));
    let moved = h.moved();
    assert_eq!(moved[0], "DELETE model.results.json", "{moved:?}");
    let names = h.cad.names();
    for name in his {
        assert!(names.contains(&format!("house/{name}")), "{name}");
    }
}

#[test]
fn cad_api_unreachable() {
    let h = House::new();
    let published = |h: &House| h.root().join("runs/published").exists();
    h.link(h.cad.port, "another");
    assert_eq!(
        reasons(&h.ok("out.publish", json!({"show": "house"}))),
        ["token"]
    );
    assert_eq!(reasons(&h.ok("edits.fetch", json!({}))), ["token"]);
    h.link(h.cad.port, READS);
    assert_eq!(reasons(&h.ok("out.publish", json!({}))), ["read-only"]);
    h.link(h.cad.port, TOKEN);
    h.cad.state().full = true;
    let r = h.ok("out.publish", json!({}));
    assert_eq!(reasons(&r), ["full"]);
    // Which request it was that failed.
    let route = r["findings"][0]["data"]["route"].as_str().unwrap();
    assert!(route.starts_with("PUT /files/house/"), "{route}");
    // A port where nobody is.
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let free = port.local_addr().unwrap().port();
    drop(port);
    h.link(free, TOKEN);
    let r = h.ok("out.publish", json!({"show": "house"}));
    assert_eq!(reasons(&r), ["away"]);
    assert_eq!(r["published"], json!([]));
    assert_eq!(r["shown"], Value::Null);
    assert!(!published(&h), "what did not go has no copy");

    // Nobody has linked it: nothing is wrong at all.
    fs::remove_file(h.dir.path().join("home/cad.json")).unwrap();
    let r = h.ok("out.publish", json!({}));
    assert_eq!(r["skipped"], "no-cad-api");
    assert!(!r["how"].as_str().unwrap().is_empty());
    assert_eq!(h.ok("edits.fetch", json!({}))["skipped"], "no-cad-api");
    // A link that others can read is none.
    h.link(free, TOKEN);
    let link = h.dir.path().join("home/cad.json");
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&link, fs::Permissions::from_mode(0o644)).unwrap();
    let r = h.call("out.publish", json!({}));
    assert_eq!(r.error.unwrap().data["reason"], "cad-link");
}

/// The server sends the house by itself: while SikkatuCAD keeps it waiting, whoever works at the
/// project does not wait.
#[test]
fn cad_api_silent_holds_nobody_up() {
    let h = House::new();
    h.cad.state().silent = true;
    let (root, link) = (h.root(), h.dir.path().join("home/cad.json"));
    let sent =
        thread::spawn(move || present(&root, Some(&link), &PublishArgs::default(), Instant::now()));
    thread::sleep(Duration::from_millis(300));
    let began = Instant::now();
    h.ok("loads.build", json!({}));
    assert!(began.elapsed() < Duration::from_secs(5));
    assert!(!sent.is_finished(), "it is still waited for");
}

#[test]
fn cad_api_token_not_logged() {
    let h = House::new();
    let mut said = String::new();
    for (op, args) in [
        ("out.publish", json!({"show": "house"})),
        ("edits.fetch", json!({})),
    ] {
        said += &h.call(op, args).to_json();
    }
    h.link(1, TOKEN);
    said += &h.call("out.publish", json!({})).to_json();
    let mut left = vec![h.root()];
    while let Some(dir) = left.pop() {
        for e in fs::read_dir(dir).unwrap().flatten() {
            match e.path().is_dir() {
                true => left.push(e.path()),
                false => said += &String::from_utf8_lossy(&fs::read(e.path()).unwrap()),
            }
        }
    }
    assert!(said.contains("out.publish") && said.contains("cad-api-unreachable"));
    assert!(!said.contains(TOKEN));

    // A project may have its own link, which goes before the one of the machine.
    let own = h.root().join("inputs/local");
    fs::create_dir_all(&own).unwrap();
    let tools = own.join("tools.json");
    let text = json!({"cad_api": {"port": h.cad.port, "token": TOKEN}});
    fs::write(&tools, text.to_string()).unwrap();
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&tools, fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(h.ok("out.publish", json!({}))["findings"], json!([]));
}

#[test]
fn cad_api_shows_what_is_asked_for() {
    let h = House::new();
    // Out of sight, it only takes note.
    let r = h.ok("out.publish", json!({"show": "house"}));
    assert_eq!(r["shown"], false);
    assert!(!r["how"].as_str().unwrap().is_empty());
    h.cad.state().seen = true;
    let r = h.ok("out.publish", json!({"show": "way", "ids": ["col-3"]}));
    assert_eq!(r["shown"], true);
    let last = |h: &House| h.cad.state().shown.last().unwrap().clone();
    let col = h.guid("col-3");
    let way = json!({"op": "show", "file": "house/model.ifc", "select": col,
        "loads": {"mode": "way"}});
    assert_eq!(last(&h), way);
    h.ok(
        "out.publish",
        json!({"show": "loads", "storey": "lvl-2", "ids": ["col-3", "col-4"]}),
    );
    let shown = last(&h);
    assert_eq!(shown["highlight"], json!([col, h.guid("col-4")]));
    assert_eq!(shown["loads"]["storey"], h.guid("lvl-2"));
    // A roof has no body of its own: its slopes are what is seen.
    h.ok("out.publish", json!({"show": "house", "ids": ["rof-1"]}));
    assert_eq!(last(&h)["select"], h.guid_of(&["rof-1", "plane", "1"]));

    // What the house does not have yet is not shown, and nothing goes there for it.
    h.cad.done();
    let refused = |h: &House, args: Value| {
        let e = h.call("out.publish", args).error.unwrap();
        (e.data["reason"].as_str().unwrap().to_string(), e.message)
    };
    let (reason, text) = refused(&h, json!({"show": "used"}));
    assert_eq!(reason, "publish-no-look");
    assert!(text.contains("solve.run"), "{text}");
    assert_eq!(
        refused(&h, json!({"show": "variants"})).0,
        "publish-no-look"
    );
    assert_eq!(
        refused(&h, json!({"show": "house", "ids": ["col-999"]})).0,
        "id-unknown"
    );
    assert_eq!(h.moved(), [""; 0]);

    h.ok("solve.run", json!({}));
    h.ok("out.publish", json!({"show": "sag"}));
    assert_eq!(last(&h)["results"], json!({"mode": "shape"}));
    // The release has the calculation too, once it is made after it.
    h.ok("export.all", json!({}));
    assert_eq!(h.ok("out.publish", json!({"show": "used"}))["draft"], false);

    // The house has changed since: neither its loads nor its calculation are of this one.
    h.ok("arch.move_wall", json!({"id": "wal-2", "offset_mm": 100}));
    let (reason, text) = refused(&h, json!({"show": "way"}));
    assert_eq!(reason, "publish-no-look");
    assert!(text.contains("loads.build"), "{text}");
    let r = h.ok("out.publish", json!({}));
    let gone = json!(["model.loads.json", "model.results.json"]);
    assert_eq!(r["deleted"], gone);
    // Those two, and the bars of the model, that nobody has chosen.
    let left = h.cad.json("house/manifest.json")["left_out"].clone();
    assert_eq!(left.as_array().unwrap().len(), 3, "{left}");
}

/// A release of the schedules alone (PR 5.5) has no house to look at: a draft of it goes there.
#[test]
fn cad_api_shows_a_house_released_without_its_model() {
    let h = House::new();
    h.ok("export.all", json!({"only": "schedules"}));
    assert_eq!(h.ok("out.publish", json!({}))["draft"], true);
    let files = h.cad.json("house/manifest.json")["files"].clone();
    let model = |f: &Value| f["path"] == "model.ifc";
    assert!(files.as_array().unwrap().iter().any(model), "{files}");
    h.ok("export.all", json!({}));
    assert_eq!(h.ok("out.publish", json!({}))["draft"], false);
}

/// The rafters are seen under the covering in the colours of how much of their strength they use,
/// and their sheets are opened by their numbers.
#[test]
fn cad_api_shows_the_rafters_and_their_sheets() {
    let h = House::new();
    h.cad.state().seen = true;
    let refused = |args: Value| {
        let e = h.call("out.publish", args).error.unwrap();
        assert_eq!(e.data["reason"], "publish-no-look");
        e.message
    };
    assert!(refused(json!({"show": "roof"})).contains("roof.run"));
    assert!(refused(json!({"sheet": "R-03"})).contains("R-03"));

    // The release has no rafters: a draft with them goes there instead.
    h.ok("export.all", json!({}));
    assert_eq!(h.ok("out.publish", json!({}))["draft"], false);
    let made = h.ok("roof.run", json!({}));
    let r = h.ok("out.publish", json!({"show": "roof", "ids": ["RA1"]}));
    assert_eq!(r["draft"], true);
    let last = || h.cad.state().shown.last().unwrap().clone();
    let shown = last();
    assert_eq!(shown["file"], "house/model.ifc");
    assert_eq!(shown["scale"]["limit"], 100);
    let file = h.root().join(made["file"].as_str().unwrap());
    let frame: Value = serde_json::from_str(&fs::read_to_string(file).unwrap()).unwrap();
    let all = |of: &str| frame[of].as_array().cloned().unwrap_or_default();
    let (members, braces) = (all("members"), all("braces"));
    let values = shown["values"].as_object().unwrap();
    assert_eq!(values.len(), members.len() + braces.len());
    let first = h.guid_of(&["rof-1", "member", "1"]);
    let used = |mark: &Value| {
        let all = all("parts");
        let part = all.iter().find(|p| p["mark"] == *mark).unwrap();
        part["used"].as_f64().unwrap() * 100.0
    };
    let gap = values[&first].as_f64().unwrap() - used(&members[0]["mark"]);
    assert!(gap.abs() < 0.06, "{gap}");
    if !braces.is_empty() {
        assert!(values.contains_key(&h.guid_of(&["rof-1", "brace", "1"])));
    }
    // All that are cut alike have one mark.
    let alike = members.iter().filter(|m| m["mark"] == "RA1").count();
    assert_eq!(shown["highlight"].as_array().unwrap().len(), alike);
    let stays = shown["isolate"].as_array().unwrap();
    assert!(stays.contains(&json!(first)) && stays.contains(&json!(h.guid("wal-1"))));
    for gone in [
        h.guid_of(&["rof-1", "plane", "1"]),
        h.guid("spc-1"),
        h.guid("pil-1"),
    ] {
        assert!(!stays.contains(&json!(gone)), "{gone}");
    }

    h.ok("out.publish", json!({"sheet": "R-03"}));
    let opened = json!({"op": "show", "file": "house/R-03_plates.dxf"});
    assert_eq!(last(), opened);

    // A note of the user on a rafter names it.
    h.cad
        .note("house/model.ifc", "n-1", "Here goes the chimney", &[&first]);
    let r = h.ok("edits.fetch", json!({}));
    assert_eq!(r["notes"][0]["ids"], json!([members[0]["mark"]]));
}

#[test]
fn what_the_user_made_there_comes_back_once() {
    let h = House::new();
    let root = h.root();
    fs::write(root.join("inputs/sketch.dxf"), b"the sketch before").unwrap();
    h.ok("out.publish", json!({}));
    assert_eq!(h.ok("edits.fetch", json!({}))["fetched"], json!([]));

    let answer = json!({"format": "sikkatucad-answer", "choice": "c2", "notes": [{}, {}]});
    h.put("sketch.dxf", b"a sketch");
    h.put("variants.answer.json", answer.to_string().as_bytes());
    h.put("model.edited.ifc", b"an edited model");
    let passport = json!({"format": "sikkatucad-edit", "source": {"sha256": "00"}});
    h.put("model.edited.json", passport.to_string().as_bytes());
    h.put("model.edited.dxf", b"sheets do not come back");
    let r = h.ok("edits.fetch", json!({}));
    let mut whats: Vec<&str> = r["fetched"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["what"].as_str().unwrap())
        .collect();
    whats.sort_unstable();
    assert_eq!(whats, ["answer", "edited", "sketch"]);
    let read = |name: &str| fs::read(root.join(name)).unwrap();
    assert_eq!(read("inputs/sketch.dxf"), b"a sketch");
    let sha = |bytes: &[u8]| sha256_hex(bytes).as_str().to_string();
    let old = format!("inputs/blobs/{}", sha(b"the sketch before"));
    assert_eq!(read(&old), b"the sketch before");
    let edited = format!("edited/model.edited-{}", &sha(b"an edited model")[..8]);
    assert_eq!(read(&format!("{edited}.ifc")), b"an edited model");
    assert_eq!(
        read(&format!("{edited}.json")),
        passport.to_string().as_bytes()
    );

    // It is told of until somebody reads it.
    let unread = edits::unread(&root);
    assert_eq!(unread.len(), 2);
    assert_eq!(unread[1]["choice"], "c2");
    assert_eq!(unread[1]["notes"], 2);
    let r = h.ok("edits.fetch", json!({}));
    assert_eq!(r["fetched"], json!([]));
    assert_eq!(r["already"], 3);
    // A file that was read and is gone from its place does not come again.
    fs::write(
        root.join(format!("inputs/blobs/{}", sha(b"a sketch"))),
        b"a sketch",
    )
    .unwrap();
    assert_eq!(edits::unread(&root).len(), 1);
    fs::remove_file(root.join("inputs/sketch.dxf")).unwrap();
    assert_eq!(h.ok("edits.fetch", json!({}))["fetched"], json!([]));
    assert!(
        h.cad.names().contains(&"house/sketch.dxf".to_string()),
        "nothing goes from there"
    );
}

#[test]
fn edits_of_the_model_are_told_while_the_house_is_the_one_he_edited() {
    let h = House::new();
    h.ok("out.publish", json!({}));
    let of = |h: &House| sha256_hex(&h.cad.state().files["house/model.ifc"]);
    let moved = json!({"rev": 1, "action": "move", "target": h.guid("wal-2"),
        "params": {"dx": 0, "dy": 0.5}});
    let made = json!({"rev": 2, "action": "add_wall", "target": "3Zsb0O4N228A2uDaQUdr4q",
        "params": {"height": 3}});
    let save = |h: &House, at: &str, journal: Value| {
        let passport = json!({"format": "sikkatucad-edit", "source": {"sha256": of(h)},
            "saved": {"at": at}, "journal": journal});
        h.put("model.edited.ifc", at.as_bytes());
        h.put("model.edited.json", passport.to_string().as_bytes());
    };
    save(&h, "2026-12-24T10:00:00Z", json!([moved]));
    h.ok("edits.fetch", json!({}));
    save(&h, "2026-12-24T11:00:00Z", json!([moved, made]));
    let r = h.ok("edits.fetch", json!({}));
    let expected = json!([
        {"action": "move", "id": "wal-2", "params": {"dx": 0, "dy": 0.5}, "op": "arch.move_wall"},
        {"action": "add_wall", "id": null, "params": {"height": 3}},
    ]);
    assert_eq!(r["changes"], expected, "those of the file he saved last");
    assert!(r.get("more_changes").is_none());
    let call = json!({"op": "arch.move_wall", "args": {"id": "wal-2", "offset_mm": 500}});
    assert_eq!(r["repeat"], json!([call]));
    // Of very many it is said how many are not told.
    save(&h, "2026-12-24T12:00:00Z", json!(vec![moved; 53]));
    let r = h.ok("edits.fetch", json!({}));
    assert_eq!(r["changes"].as_array().unwrap().len(), 50);
    assert_eq!(r["more_changes"], 3);
    // Somebody has changed the house: the edits are of the one before.
    h.ok("arch.move_wall", json!({"id": "wal-2", "offset_mm": 100}));
    let r = h.ok("edits.fetch", json!({}));
    assert_eq!((&r["changes"], &r["repeat"]), (&json!([]), &json!([])));
}

/// SikkatuCAD moves a wall as its user likes, `arch.move_wall` across alone and by whole steps:
/// the calls are ready, so nobody has to think which way a wall goes.
#[test]
fn moves_of_walls_come_back_as_calls() {
    let h = House::new();
    h.ok("out.publish", json!({}));
    let ifc = sha256_hex(&h.cad.state().files["house/model.ifc"]);
    let step = |id: &str, action: &str, params: Value| json!({"action": action, "target": h.guid(id), "params": params});
    let left = |id: &str, by: f64| step(id, "move_normal", json!({"by": by}));
    let journal = [
        // What he took it along the wall says nothing; the wall over it goes with it.
        step("wal-2", "move", json!({"dx": 0.31, "dy": 0.48, "dz": 1e-9})),
        step("wal-17", "move", json!({"dx": 0.0, "dy": 0.52})),
        // To the left of the way they run: to larger x, y, smaller x, y.
        left("wal-1", 0.3),
        left("wal-4", 0.3),
        left("wal-7", 0.3),
        left("wal-9", 0.3),
        // As often as he likes, and undecided to the last.
        left("wal-13", 0.06),
        left("wal-13", 0.06),
        left("wal-14", 0.2),
        left("wal-14", -0.18),
        // The wall under it went another way.
        left("wal-16", -0.3),
        // What is turned, raised or taken away stands where no move across puts it.
        left("wal-15", 0.3),
        step("wal-15", "delete", json!({})),
        step("wal-11", "move", json!({"dx": 0.3, "dz": 0.1})),
        left("wal-12", 1e300),
        step("col-3", "move", json!({"dx": 0.3})),
    ];
    let passport = json!({"source": {"sha256": ifc}, "saved": {"at": "2026-12-24T10:00:00Z"},
        "journal": journal});
    h.put("model.edited.ifc", b"edited");
    h.put("model.edited.json", passport.to_string().as_bytes());
    let r = h.ok("edits.fetch", json!({}));
    let walls = [
        ("wal-2", 500),
        ("wal-1", 300),
        ("wal-4", -300),
        ("wal-7", -300),
        ("wal-9", 300),
        ("wal-13", -100),
    ];
    let calls =
        walls.map(|(id, mm)| json!({"op": "arch.move_wall", "args": {"id": id, "offset_mm": mm}}));
    let batch = json!({"op": "arch.edit_batch", "args": {"edits": calls}});
    assert_eq!(r["repeat"], json!([batch]));
    let all = r["changes"].as_array().unwrap();
    assert_eq!(all.len(), journal.len());
    let done = |c: &&Value| c["op"] == "arch.move_wall";
    let mut done: Vec<&str> = all
        .iter()
        .filter(done)
        .map(|c| c["id"].as_str().unwrap())
        .collect();
    done.dedup();
    assert_eq!(
        done,
        ["wal-2", "wal-17", "wal-1", "wal-4", "wal-7", "wal-9", "wal-13"]
    );
}

#[test]
fn notes_on_the_model_come_with_the_ids_of_the_house_and_are_answered() {
    let h = House::new();
    h.ok("out.publish", json!({}));
    let (col, wall) = (h.guid("col-3"), h.guid("wal-2"));
    let slope = h.guid_of(&["rof-1", "plane", "1"]);
    h.cad.note(
        "house/model.ifc",
        "n-1",
        "The column is in the way",
        &[&col],
    );
    h.cad.note(
        "house/model.ifc",
        "n-2",
        "Higher",
        &[&wall, "not one of ours", &slope],
    );
    let r = h.ok("edits.fetch", json!({}));
    let notes = r["notes"].as_array().unwrap();
    assert_eq!(notes[0]["text"], "The column is in the way");
    assert_eq!(notes[0]["ids"], json!(["col-3"]));
    assert_eq!(notes[1]["ids"], json!(["wal-2", "rof-1"]));
    assert_eq!(edits::notes(&h.root()).len(), 2);
    // They are asked for once, and told each time.
    h.cad.state().asked.clear();
    assert_eq!(h.ok("edits.fetch", json!({}))["notes"], r["notes"]);
    let asked = h.cad.state().asked.clone();
    assert!(!asked.iter().any(|a| a.ends_with(" notes")), "{asked:?}");

    let done = json!({"answers": [{"note": "n-1", "text": "It stands 0.4 m further now"},
        {"note": "gone", "text": "?"}]});
    assert_eq!(h.ok("out.publish", done)["answered"], 2);
    let note = h.cad.state().notes["house/model.ifc"][0].clone();
    assert_eq!(note["status"], "resolved");
    assert_eq!(note["comments"][0]["text"], "It stands 0.4 m further now");
    assert_eq!(note["comments"][0]["author"], "Sikkatu");
    let left = h.ok("edits.fetch", json!({}));
    assert_eq!(left["notes"].as_array().unwrap().len(), 1);
    assert_eq!(left["notes"][0]["note"], "n-2");
}
