// SPDX-License-Identifier: AGPL-3.0-or-later
//! `geology.read` with the model of the one who calls (PR 6.9): the server of a project has no
//! settings of a model, and the reports of `tests/geology/pdf/` are read by one that says of their
//! columns and their text what their answers written by hand say. A model that cannot name the
//! columns writes out the rows, in as many parts as it has room for, and the report comes out as
//! it does by columns; what is lost is told and asked for again; what no text tells of a borehole
//! is looked for in its log and in the pictures; `geology.import` puts right what the user says
//! is not so.

#[path = "common/by_heart.rs"]
mod by_heart;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use by_heart::{is_second, report, ByHeart};
use serde_json::{json, Value};
use sikkatu_model::{from_json_str, Project, Timestamp, Uuid};
use sikkatu_ops::llm::{broke_off, Answered, Failure, Lent, Transport};
use sikkatu_ops::{dispatch, Actor, Call, Channel, Env, Journal, Progress, Reply};

fn read_json(file: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(file).unwrap()).unwrap()
}

/// What goes wrong with a request, by its words; nothing when it is answered.
type Trouble = dyn Fn(&str) -> Option<Failure> + Send + Sync;

/// What it says to a request in the place of the right answer.
type Slip = dyn Fn(&str, Value) -> Value + Send + Sync;

/// The model of the one who calls.
struct Reader {
    by_heart: ByHeart,
    images: bool,
    trouble: Box<Trouble>,
    slip: Box<Slip>,
    /// The questions over which it thinks until its limit and writes nothing.
    ponders: fn(&str) -> bool,
    /// The words of each request, and whether a picture came with them.
    asked: Mutex<Vec<(String, bool)>>,
}

impl Reader {
    fn new(by_heart: ByHeart) -> Reader {
        Reader {
            by_heart,
            images: false,
            trouble: Box::new(|_| None),
            slip: Box::new(|_, right| right),
            ponders: |_| false,
            asked: Mutex::default(),
        }
    }

    fn of(name: &str) -> Reader {
        Reader::new(ByHeart::of(name))
    }

    /// Lent with so many tokens for an answer.
    fn lent(self: &Arc<Self>, max_tokens: u32) -> Lent {
        Lent {
            model: "by-heart".into(),
            images: self.images,
            max_tokens: Some(max_tokens),
            at_once: 3,
            by: Arc::clone(self) as Arc<dyn Transport>,
        }
    }

    fn requests(&self) -> Vec<(String, bool)> {
        std::mem::take(&mut *self.asked.lock().unwrap())
    }
}

impl Transport for Reader {
    fn post(
        &self,
        _: &str,
        _: &[(String, String)],
        body: &str,
        _: u64,
    ) -> Result<Answered, Failure> {
        let v: Value = serde_json::from_str(body).unwrap();
        let messages = v["messages"].as_array().unwrap();
        let text = |m: &Value| match &m["content"] {
            Value::String(s) => (s.clone(), false),
            parts => {
                let is = |kind: &'static str| move |p: &&Value| p["type"] == kind;
                let parts = parts.as_array().unwrap();
                let words = parts.iter().find(is("text")).unwrap();
                let url = parts.iter().find(is("image_url"));
                let url = url.and_then(|p| p["image_url"]["url"].as_str());
                let picture = url.is_some_and(|u| u.starts_with("data:image/jpeg;base64,/9j/"));
                (words["text"].as_str().unwrap().to_string(), picture)
            }
        };
        let (user, picture) = text(messages.last().unwrap());
        self.asked.lock().unwrap().push((user.clone(), picture));
        if let Some(why) = (self.trouble)(&user) {
            return Err(why);
        }
        let answer = match (self.ponders)(&user) {
            true => String::new(),
            false => {
                let right = self.by_heart.says(&user);
                match serde_json::from_str(&right) {
                    Ok(right) => (self.slip)(&user, right).to_string(),
                    // Broken off.
                    Err(_) => right,
                }
            }
        };
        let stop = if broke_off(&answer) { "length" } else { "stop" };
        let choice = json!({"message": {"content": answer}, "finish_reason": stop});
        Ok(Answered::new(200, json!({"choices": [choice]}).to_string()))
    }
}

fn clock() -> Timestamp {
    Timestamp::parse("2026-03-01T00:00:00Z").unwrap()
}

fn uuid() -> Result<Uuid, String> {
    Uuid::parse("00000000-0000-4000-8000-000000000001").map_err(|e| e.to_string())
}

fn env(lent: Option<Lent>) -> Env<'static> {
    let mut e = Env::new(Actor::Agent, Channel::Cli);
    e.clock = clock;
    e.uuid = uuid;
    e.lent = lent;
    e
}

fn call(op: &str, args: Value, project: &Path) -> Call {
    let mut c = Call::new(op);
    c.args = args;
    c.project = Some(project.display().to_string());
    c
}

fn run(op: &str, args: Value, project: &Path) -> Reply {
    dispatch(&call(op, args, project), &env(None))
}

/// The journal of the project gives the same model once more; that is for its user to ask.
fn repeats(p: &Path) {
    let mut user = env(None);
    user.actor = Actor::User;
    let r = dispatch(&call("ops.replay", json!({}), p), &user);
    assert!(r.ok, "{}", r.to_json());
}

/// A new project with the report `name` in it.
fn project(dir: &Path, name: &str) -> PathBuf {
    let p = dir.join(name);
    assert!(run("project.new", json!({"title": "t"}), &p).ok);
    let to = p.join("inputs/geology");
    fs::create_dir_all(&to).unwrap();
    fs::copy(
        report(&format!("{name}.pdf")),
        to.join(format!("{name}.pdf")),
    )
    .unwrap();
    p
}

fn read_with(p: &Path, name: &str, lent: Option<Lent>) -> Reply {
    let file = json!({"file": format!("inputs/geology/{name}.pdf")});
    dispatch(&call("geology.read", file, p), &env(lent))
}

fn fault(r: &Reply) -> (String, Value) {
    let e = r
        .error
        .as_ref()
        .unwrap_or_else(|| panic!("{}", r.to_json()));
    let reason = e.data.get("reason").cloned().unwrap_or_default();
    (e.code.as_str().to_string(), reason)
}

fn kinds(r: &Value) -> Vec<String> {
    let all = r["discrepancies"].as_array().unwrap().iter();
    all.map(|d| d["kind"].as_str().unwrap().to_string())
        .collect()
}

/// The program reads the tables by the names of their columns. Written out row by row by a model
/// that cannot name them, however little it writes at a time, what comes of a report is the
/// same; it asks for a request once, whoever calls the operation again.
#[test]
fn a_report_by_its_rows_comes_out_as_by_its_columns() {
    let d = tempfile::tempdir().unwrap();
    for (name, tokens, rows) in [
        ("en", 16_000, None),
        ("ru", 16_000, None),
        ("en", 16_000, Some(usize::MAX)),
        ("en", 1_500, Some(usize::MAX)),
        ("ru", 1_500, Some(usize::MAX)),
        ("zh", 1_500, Some(9)),
        ("th", 1_500, Some(6)),
    ] {
        let dir = d
            .path()
            .join(format!("{name}-{tokens}-{}", rows.unwrap_or(0)));
        fs::create_dir_all(&dir).unwrap();
        let p = project(&dir, name);
        let knows = ByHeart {
            rows: rows.unwrap_or(usize::MAX),
            ..ByHeart::of(name)
        };
        let knows = if rows.is_some() {
            knows.by_rows()
        } else {
            knows
        };
        let reader = Arc::new(Reader::new(knows));
        let progress = Arc::new(Progress::default());
        let mut e = env(Some(reader.lent(tokens)));
        e.progress = Some(progress.clone());
        let file = json!({"file": format!("inputs/geology/{name}.pdf")});
        let r = dispatch(&call("geology.read", file, &p), &e);
        assert!(r.ok, "{name}: {}", r.to_json());
        let v = r.result.unwrap();
        let asked = reader.requests().len();
        let whole = read_json(&report(&format!("{name}.draft.json")));
        assert_eq!(v["requests"], json!(asked), "{name}");
        let few = whole["requests"].as_u64().unwrap() as usize;
        assert_eq!(asked > few, rows.is_some(), "{name}: {asked} and {few}");
        assert_eq!(v["draft"], whole["draft"], "{name}");
        assert_eq!(v["discrepancies"], whole["discrepancies"], "{name}");
        let (over, all) = progress.now().unwrap();
        assert_eq!((over, all), (asked as u32, asked as u32), "{name}");
        let line = Journal::new(&p).lines().unwrap().pop().unwrap();
        assert_eq!((line.op.as_str(), line.llm.len()), ("geology.read", asked));
        // Only what broke off is asked for again: a cut answer is no reading.
        let r = read_with(&p, name, Some(reader.lent(tokens)));
        assert_eq!(r.result.unwrap()["draft"], whole["draft"]);
        let again = reader.requests().len();
        assert_eq!(
            again == 0,
            rows.is_none_or(|n| n == usize::MAX),
            "{name}: {again}"
        );
        repeats(&p);
    }
}

/// Of the answers about the columns of the tables each may have a slip of its own: what most of
/// them say of a thing stands, two more are asked for when three are too few, and only what
/// five of them cannot settle is written out by its rows. The report comes out the same.
#[test]
fn slips_about_the_columns_do_not_come_out() {
    let d = tempfile::tempdir().unwrap();
    let whole = read_json(&report("en.draft.json"));
    let few = whole["requests"].as_u64().unwrap() as usize;
    // Two columns of the first table taken for each other.
    let turned = |v: &mut Value, a: usize, b: usize| {
        let first = v["kinds"].as_array_mut().unwrap().iter_mut();
        let first = first.max_by_key(|k| k["columns"].as_array().unwrap().len());
        first.unwrap()["columns"].as_array_mut().unwrap().swap(a, b);
    };
    let whose = |v: &mut Value| {
        for t in v["tables"].as_array_mut().unwrap() {
            t["borehole"] = "B-2".into();
        }
    };
    for (name, more) in [
        ("apart", 1..=1),
        ("alike", 3..=3),
        ("whose", 3..=3),
        ("all", 5..=40),
    ] {
        let mut reader = Reader::of("en");
        let again = Mutex::new(0);
        reader.slip = Box::new(move |asked, mut v| {
            if v["kinds"].is_null() {
                return v;
            }
            // A question asked again has the answers to it in its words.
            let nth = match (asked.contains("\"kinds\""), is_second(asked)) {
                (true, _) => {
                    let mut n = again.lock().unwrap();
                    *n += 1;
                    1 + *n
                }
                (false, second) => usize::from(second),
            };
            match (name, nth) {
                // Both readings are wrong about whose a table is, and the line over it is right.
                ("whose", 0 | 1) => whose(&mut v),
                ("whose", _) => {}
                (_, 0) => turned(&mut v, 4, 5),
                ("apart", 1) => turned(&mut v, 6, 7),
                ("apart", _) => whose(&mut v),
                ("alike", 1) => turned(&mut v, 4, 6),
                ("alike", 2) => turned(&mut v, 4, 7),
                ("alike", _) => {}
                (_, n) => turned(&mut v, 4, [6, 7, 2, 0][n - 1]),
            }
            v
        });
        let reader = Arc::new(reader);
        let dir = d.path().join(name);
        fs::create_dir_all(&dir).unwrap();
        let p = project(&dir, "en");
        let r = read_with(&p, "en", Some(reader.lent(16_000)));
        assert!(r.ok, "{name}: {}", r.to_json());
        let v = r.result.unwrap();
        let asked = reader.requests().len();
        assert!(more.contains(&(asked - few)), "{name}: {asked} and {few}");
        for of in ["draft", "discrepancies"] {
            assert_eq!(unquoted(&v[of]), unquoted(&whole[of]), "{name}");
        }
    }
}

/// Of a table the model wants nothing of the user hears in the answer, with its page and heading.
#[test]
fn a_table_passed_over_is_told_of() {
    let d = tempfile::tempdir().unwrap();
    let p = project(d.path(), "en");
    let mut reader = Reader::of("en");
    reader.slip = Box::new(|_, mut v| {
        for k in v["kinds"].as_array_mut().into_iter().flatten() {
            if k["columns"].as_array().unwrap().len() == 5 {
                *k = json!({"kind": k["kind"], "section": "none"});
            }
        }
        v
    });
    let v = read_with(&p, "en", Some(Arc::new(reader).lent(16_000)));
    let v = v.result.unwrap();
    let unused = v["unused"].as_array().unwrap();
    assert_eq!((unused.len(), &unused[0]["pages"]), (1, &json!("3")));
    let heading = unused[0]["heading"].as_str().unwrap();
    assert!(heading.contains(" | "), "{heading}");
    let whole = read_json(&report("en.draft.json"));
    assert_eq!(whole["unused"], Value::Null);
}

/// `v` without the words of the report: those of a sample that two tables tell of come in the
/// order in which they were read.
fn unquoted(v: &Value) -> Value {
    match v {
        Value::Object(m) => {
            let own = m.iter().filter(|(k, _)| !k.starts_with("quote"));
            own.map(|(k, v)| (k.clone(), unquoted(v))).collect()
        }
        Value::Array(all) => all.iter().map(unquoted).collect(),
        other => other.clone(),
    }
}

/// The rows of a page that a question wants, when they are marked, as one line.
fn marked_of(words: &str) -> Option<String> {
    let (_, rest) = words.split_once("[[from here]]\n")?;
    let (wanted, _) = rest.split_once("\n[[to here]]")?;
    Some(wanted.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// A row of a table that a reading passed over it is asked for once more, by itself. A file that
/// was sent is known by its name, whoever sent it names no folder.
#[test]
fn a_row_passed_over_is_asked_for_by_itself() {
    let d = tempfile::tempdir().unwrap();
    let p = project(d.path(), "en");
    let whole = read_json(&report("en.draft.json"));
    let row = whole["draft"]
        .pointer("/boreholes/0/samples/1/src/quote")
        .and_then(Value::as_str)
        .unwrap();
    let blind = |of: [bool; 2]| {
        let blind = of.map(|is| is.then(|| row.to_string()).into_iter().collect());
        let knows = ByHeart {
            blind,
            ..ByHeart::of("en")
        };
        Reader::new(knows.by_rows())
    };
    let reader = Arc::new(blind([true, true]));
    let lent = || Some(reader.lent(16_000));
    let v = read_with(&p, "en", lent()).result.unwrap();
    assert_eq!(v["draft"], whole["draft"]);
    assert_eq!(v["discrepancies"], whole["discrepancies"]);
    let asked = reader.requests();
    assert_eq!(v["requests"], json!(asked.len()));
    let marked: Vec<Option<String>> = asked.iter().map(|(words, _)| marked_of(words)).collect();
    let by_itself = Some(row.to_string());
    let (before, last) = marked.split_at(marked.len() - 2);
    assert!(last.iter().all(|m| *m == by_itself), "{last:?}");
    assert!(!before.contains(&by_itself));
    // Of the two only the one that has not seen it is asked. A model that is gone by then is no
    // reason to refuse what was read.
    for (i, gone) in [(1, false), (2, true)] {
        let d = d.path().join(i.to_string());
        fs::create_dir_all(&d).unwrap();
        let p = project(&d, "en");
        let mut once = blind([false, true]);
        if gone {
            let row = by_itself.clone();
            once.trouble = Box::new(move |words| {
                let again = marked_of(words) == row;
                again.then(|| Failure::broken("the tablet is out of the net"))
            });
        }
        let once = Arc::new(once);
        let r = read_with(&p, "en", Some(once.lent(16_000)));
        assert!(r.ok, "{}", r.to_json());
        let v = r.result.unwrap();
        assert_eq!(v["draft"], whole["draft"]);
        let more: Vec<String> = kinds(&v).into_iter().filter(|k| k == "page-once").collect();
        assert_eq!(kinds(&v).len() - more.len(), kinds(&whole).len());
        assert_eq!(more.len(), usize::from(gone));
        let more = once.requests();
        assert_eq!(more.len(), asked.len() - 1);
        let words = &more.last().unwrap().0;
        assert!(is_second(words) && marked_of(words) == by_itself);
    }

    let bytes = fs::read(report("en.pdf")).unwrap();
    let blob = sikkatu_model::sha256_hex(&bytes);
    let sent = json!({"file": "my report.pdf", "blob": blob});
    let r = dispatch(&call("geology.read", sent, &p), &env(lent()));
    let v = r.result.unwrap();
    assert_eq!(v["file"], "inputs/my report.pdf");
    assert_eq!(v["draft"]["boreholes"], whole["draft"]["boreholes"]);
    assert_eq!(reader.requests().len(), 0, "the same file has its answers");
    for bad in ["my/report.pdf", "..", "blobs", ""] {
        let r = dispatch(
            &call("geology.read", json!({"file": bad, "blob": blob}), &p),
            &env(lent()),
        );
        assert_eq!(fault(&r).0, "bad-args", "{bad}");
    }
    let r = dispatch(
        &call("geology.read", json!({"file": "my report.pdf"}), &p),
        &env(lent()),
    );
    assert_eq!(fault(&r).0, "bad-args", "nothing was sent");
}

/// What cannot be read is told with its pages, and the next call asks only for that. When
/// nothing comes at all the call is refused and leaves no draft.
#[test]
fn what_is_lost_is_told_and_asked_for_again() {
    let d = tempfile::tempdir().unwrap();
    let p = project(d.path(), "en");
    let dead = Arc::new(Reader {
        trouble: Box::new(|_| Some(Failure::broken("Error calling chat model: 401"))),
        ..Reader::of("en")
    });
    let r = read_with(&p, "en", Some(dead.lent(1_500)));
    let (code, why) = fault(&r);
    assert_eq!(code, "llm-unavailable");
    assert!(why.as_str().unwrap().contains("401"), "{why}");
    assert!(dead.requests().len() <= 3, "the others are not even sent");
    let draft = p.join("inputs/geology.draft.json");
    assert!(!draft.exists());

    // The second reading never gets the page with the first log.
    let reader = |trouble: Box<Trouble>| {
        let of = Reader::of("en");
        Arc::new(Reader { trouble, ..of })
    };
    let ill = reader(Box::new(move |words| {
        let mine = is_second(words) && words.contains("id=\"p2\"");
        mine.then(|| Failure::broken("status 500"))
    }));
    let r = read_with(&p, "en", Some(ill.lent(1_500)));
    assert!(r.ok, "{}", r.to_json());
    let v = r.result.unwrap();
    assert!(kinds(&v).contains(&"page-once".to_string()), "{v}");
    assert!(draft.is_file());
    let all = ill.requests().len();
    // Everything else is there already.
    let well = reader(Box::new(|_| None));
    let r = read_with(&p, "en", Some(well.lent(1_500)));
    let v = r.result.unwrap();
    let whole = read_json(&report("en.draft.json"));
    assert_eq!(
        (&v["draft"], &v["discrepancies"]),
        (&whole["draft"], &whole["discrepancies"])
    );
    let left = well.requests();
    assert!(
        !left.is_empty() && left.len() < all,
        "{} of {all}",
        left.len()
    );
    assert!(left.iter().all(|(words, _)| is_second(words)));
}

/// A model that thinks before it writes may have no room left for a word. When half of the
/// questions fare so, the call ends at once and says what limit the model needs; when one does,
/// it is asked in two.
#[test]
fn a_model_without_room_is_not_asked_on_and_on() {
    let d = tempfile::tempdir().unwrap();
    let p = project(d.path(), "en");
    let reader = |ponders: fn(&str) -> bool| {
        let of = Reader::of("en");
        Arc::new(Reader { ponders, ..of })
    };
    let always = reader(|_| true);
    let r = read_with(&p, "en", Some(always.lent(4_096)));
    let (code, why) = fault(&r);
    assert_eq!((&code[..], &why), ("op-failed", &json!("llm-no-room")));
    let data = &r.error.as_ref().unwrap().data;
    assert_eq!(
        (&data["max_tokens"], &data["wanted"]),
        (&json!(4096), &json!(32_000))
    );
    let first = always.requests().len();
    assert_eq!(first, 4, "each question once");
    assert!(!p.join("inputs/geology.draft.json").exists());

    // One of the two readings has no room for the whole text, and has for each half of it.
    let once = reader(|words| {
        !is_second(words) && words.contains("id=\"p1\"") && words.contains("id=\"p3\"")
    });
    let r = read_with(&p, "en", Some(once.lent(4_096)));
    assert!(r.ok, "{}", r.to_json());
    let v = r.result.unwrap();
    let whole = read_json(&report("en.draft.json"));
    assert_eq!(
        (&v["draft"], &v["discrepancies"]),
        (&whole["draft"], &whole["discrepancies"])
    );
    assert_eq!(once.requests().len(), first + 2);
}

/// The model of the caller answers only where nothing is said of any other, and a dry run
/// troubles nobody for his.
#[test]
fn a_project_with_settings_of_its_own_borrows_nothing() {
    let d = tempfile::tempdir().unwrap();
    let p = project(d.path(), "en");
    let reader = Arc::new(Reader::of("en"));
    let lent = || Some(reader.lent(16_000));
    let mut c = call("geology.read", json!({"file": "inputs/geology/en.pdf"}), &p);
    c.dry_run = true;
    assert_eq!(fault(&dispatch(&c, &env(lent()))).0, "llm-off");
    c.dry_run = false;
    c.llm = Some("off".into());
    assert_eq!(fault(&dispatch(&c, &env(lent()))).0, "llm-off");
    let settings = p.join("inputs/local/llm.json");
    fs::create_dir_all(settings.parent().unwrap()).unwrap();
    fs::write(&settings, r#"{"mode": "off", "profiles": {}}"#).unwrap();
    assert_eq!(fault(&read_with(&p, "en", lent())).0, "llm-off");
    fs::remove_file(&settings).unwrap();
    assert_eq!(reader.requests().len(), 0);
    assert!(read_with(&p, "en", lent()).ok);
    // An operation that asks no model has nothing to do with it.
    let r = dispatch(&call("project.status", json!({}), &p), &env(lent()));
    assert!(r.ok);
}

/// A page without text goes as a picture to a model that sees pictures, and is told of by one
/// that does not.
#[test]
fn a_scan_needs_a_model_that_sees() {
    let d = tempfile::tempdir().unwrap();
    let p = project(d.path(), "scan");
    let blind = Arc::new(Reader::of("scan"));
    let r = read_with(&p, "scan", Some(blind.lent(16_000)));
    assert_eq!(fault(&r), ("op-failed".into(), json!("pdf-pictures")));
    assert_eq!(blind.requests().len(), 0);
    let sees = Arc::new(Reader {
        images: true,
        ..Reader::of("scan")
    });
    let r = read_with(&p, "scan", Some(sees.lent(16_000)));
    let v = r.result.unwrap();
    let whole = read_json(&report("scan.draft.json"));
    assert_eq!(v["draft"], whole["draft"]);
    let asked = sees.requests();
    assert_eq!(asked.len(), 2);
    assert!(asked.iter().all(|(_, picture)| *picture));
}

/// What the first line of a page may say in [`pdf_of`]: that a picture is under its lines, or
/// that this is a scan and a program has written its lines where nobody sees them.
const PICTURE: &str = "[picture]";
const SCANNED: &str = "[scanned]";

/// A PDF with these lines on its pages, small ones, for a picture of a sheet takes a while; one
/// without any is a grey sheet, as a scan is.
fn pdf_of(pages: &[Vec<String>]) -> Vec<u8> {
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        String::new(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
        "<< /Type /XObject /Subtype /Image /Width 1 /Height 1 /ColorSpace /DeviceGray \
         /BitsPerComponent 8 /Length 1 >>\nstream\n8\nendstream"
            .to_string(),
    ];
    let mut kids = String::new();
    for lines in pages {
        let page = objects.len() + 1;
        kids.push_str(&format!("{page} 0 R "));
        objects.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 400] /Contents {} 0 R \
             /Resources << /Font << /F1 3 0 R >> /XObject << /I 4 0 R >> >> >>",
            page + 1
        ));
        let mut drawn = String::new();
        let first = lines.first().map_or("", String::as_str);
        if [PICTURE, SCANNED].contains(&first) {
            drawn.push_str("q 300 0 0 400 0 0 cm /I Do Q\n");
        }
        if first == SCANNED {
            drawn.push_str("BT 3 Tr ET\n");
        }
        let own = lines
            .iter()
            .filter(|l| ![PICTURE, SCANNED].contains(&&l[..]));
        for (i, line) in own.enumerate() {
            drawn.push_str(&format!(
                "BT /F1 8 Tf 20 {} Td ({line}) Tj ET\n",
                380 - 12 * i
            ));
        }
        if lines.is_empty() {
            drawn = "0.8 g 30 30 200 300 re f".into();
        }
        let length = drawn.len();
        objects.push(format!(
            "<< /Length {length} >>\nstream\n{drawn}\nendstream"
        ));
    }
    let count = pages.len();
    objects[1] = format!("<< /Type /Pages /Kids [{kids}] /Count {count} >>");
    let mut out = "%PDF-1.4\n".to_string();
    let mut places = String::new();
    for (i, object) in objects.iter().enumerate() {
        places.push_str(&format!("{:010} 00000 n \n", out.len()));
        out.push_str(&format!("{} 0 obj\n{object}\nendobj\n", i + 1));
    }
    let (at, size) = (out.len(), objects.len() + 1);
    out.push_str(&format!(
        "xref\n0 {size}\n0000000000 65535 f \n{places}trailer\n\
         << /Size {size} /Root 1 0 R >>\nstartxref\n{at}\n%%EOF\n"
    ));
    out.into_bytes()
}

/// A report whose pictures the model cannot look at is one still: of them the user is told. The
/// logs of boreholes of which neither the text nor a table tells anything are written out row by
/// row, both times, and no other page is.
#[test]
fn a_report_is_read_without_its_pictures() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("p");
    assert!(run("project.new", json!({"title": "t"}), &p).ok);
    let words = |n: usize| {
        vec![
            format!("Chapter {n}"),
            format!("Nothing is said of the soil of lot {}.", 100 + n * n),
        ]
    };
    let log = |n: usize| {
        let head = format!("LOG OF BORING B-{n}, elevation 10.0 m, depth 6.00 m");
        let rows = (1..5).map(|i| format!("{i}.00 - {i}.45 CL 18.{i} 2.0{i} 5{i}"));
        [head].into_iter().chain(rows).collect::<Vec<String>>()
    };
    let mut pages: Vec<Vec<String>> = (1..9).map(words).collect();
    pages.extend([log(1), vec![], vec![], log(2), vec![], vec![]]);
    let file = p.join("inputs/geology/mixed.pdf");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, pdf_of(&pages)).unwrap();
    let logs = [(1, 9), (2, 12)].map(|(n, page)| {
        json!({"borehole": format!("B-{n}"), "ground": "10.0", "end": "6.00", "unit": "m",
            "page": page, "quote": log(n)[0]})
    });
    let hand = json!({"decimal_mark": ".", "logs": logs});
    let by_heart = ByHeart {
        knows: [hand.clone(), hand],
        ..ByHeart::of("en")
    };
    let reader = Arc::new(Reader {
        images: true,
        trouble: Box::new(|words| {
            let of_a_picture = words.contains("picture=\"1\"");
            of_a_picture.then(|| Failure::broken("400: this model reads no pictures"))
        }),
        ..Reader::new(by_heart)
    });
    let r = read_with(&p, "mixed", Some(reader.lent(16_000)));
    assert!(r.ok, "{}", r.to_json());
    let v = r.result.unwrap();
    assert_eq!(v["scans"], json!([10, 11, 13, 14]));
    let unread: Vec<&Value> = v["discrepancies"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|d| d["kind"] == "page-unread")
        .map(|d| &d["what"])
        .collect();
    assert_eq!(unread, [&json!("10, 11, 13, 14")]);
    let logs = v["draft"]["boreholes"].as_array().unwrap();
    assert_eq!(logs.len(), 2);
    let asked = reader.requests();
    // The lines of a question about the text have numbers, and what is to be written out has none.
    let by_rows = |n: usize| {
        let has = |w: &String| w.contains(&format!("id=\"p{n}\">\nLOG"));
        asked
            .iter()
            .filter(|(w, _)| has(w))
            .map(|(w, _)| is_second(w))
            .collect::<Vec<bool>>()
    };
    assert_eq!((by_rows(9).len(), by_rows(12).len()), (2, 2));
    assert!(by_rows(9).contains(&true) && by_rows(12).contains(&true));
    let words = |n: usize| {
        asked
            .iter()
            .filter(|(w, _)| w.contains(&format!("id=\"p{n}\"")))
            .count()
    };
    assert!((1..9).all(|n| words(n) == 2), "the text is read twice");
    // Those shown at a time are enough to know that it looks at none.
    let pictures = asked.iter().filter(|(_, picture)| *picture).count();
    assert_eq!(pictures, 3);
}

/// A new project with a report of these pages in it, `made.pdf`.
fn project_of(dir: &Path, pages: &[Vec<String>]) -> PathBuf {
    let p = dir.join("p");
    assert!(run("project.new", json!({"title": "t"}), &p).ok);
    let file = p.join("inputs/geology/made.pdf");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, pdf_of(pages)).unwrap();
    p
}

fn lines(of: &[&str]) -> Vec<String> {
    of.iter().map(|l| l.to_string()).collect()
}

/// The pages of which the pictures were shown, in turn, and by which reading.
fn shown(asked: &[(String, bool)]) -> Vec<(u32, bool)> {
    let of = |(words, picture): &(String, bool)| {
        let (_, rest) = words.split_once("id=\"p").filter(|_| *picture)?;
        let page = rest.split_once('"')?.0.parse().ok()?;
        Some((page, is_second(words)))
    };
    asked.iter().filter_map(of).collect()
}

/// A log that was put into the report as a picture is looked at when nothing else tells what
/// that borehole went through, and only by a model that sees; else the user is told of it.
#[test]
fn a_picture_is_looked_at_when_nothing_else_tells() {
    let text = [
        "Boring B-1, elevation 10.0 m, depth 6.00 m",
        "Boring B-2, elevation 11.0 m, depth 6.00 m",
    ];
    let mut told = vec![
        lines(&text),
        lines(&["Boring B-1", "Layer 1 from 0.00 to 6.00 m: sand"]),
        lines(&[PICTURE, "Boring B-2"]),
        lines(&[PICTURE, "The site in March"]),
    ];
    let log = |i: usize, borehole: &str, ground: &str| {
        json!({"borehole": borehole,
        "ground": ground, "end": "6.00", "unit": "m", "page": 1, "quote": text[i]})
    };
    let layer = |borehole: &str, page: u32, quote: &str| {
        json!({"borehole": borehole, "layer": "1",
        "top": "0.00", "bottom": "6.00", "unit": "m", "page": page, "quote": quote})
    };
    let first = "Layer 1 from 0.00 to 6.00 m: sand";
    let mut hand = json!({
        "decimal_mark": ".",
        "logs": [log(0, "B-1", "10.0"), log(1, "B-2", "11.0")],
        "layers": [{"layer": "1", "name": "sand", "page": 2, "quote": first}],
        "log_layers": [layer("B-1", 2, first), layer("B-2", 3, "1 | 0.00 | 6.00 | sand")],
    });
    let reader = |hand: &Value, images: bool| {
        let knows = ByHeart {
            knows: [hand.clone(), hand.clone()],
            ..ByHeart::of("en")
        };
        Arc::new(Reader {
            images,
            ..Reader::new(knows)
        })
    };
    let borders = |v: &Value| -> Vec<usize> {
        let of = v["draft"]["boreholes"].as_array().unwrap().iter();
        of.map(|b| b["layers"].as_array().map_or(0, Vec::len))
            .collect()
    };
    let aside = |v: &Value| -> Vec<String> {
        let all = v["discrepancies"].as_array().unwrap().iter();
        let of = all.filter(|d| d["kind"] == "page-aside");
        of.map(|d| d["what"].as_str().unwrap().to_string())
            .collect()
    };
    let d = tempfile::tempdir().unwrap();
    let p = project_of(d.path(), &told);
    let sees = reader(&hand, true);
    let r = read_with(&p, "made", Some(sees.lent(16_000)));
    assert!(r.ok, "{}", r.to_json());
    let v = r.result.unwrap();
    // Both pictures are shown once, and the one with something in it once more.
    assert_eq!(shown(&sees.requests()), [(3, false), (4, false), (3, true)]);
    assert_eq!((borders(&v), aside(&v)), (vec![1, 1], vec![]));
    // For a model that sees none they are left, and that is said.
    let d = tempfile::tempdir().unwrap();
    let p = project_of(d.path(), &told);
    let blind = reader(&hand, false);
    let v = read_with(&p, "made", Some(blind.lent(16_000)))
        .result
        .unwrap();
    assert_eq!(shown(&blind.requests()), []);
    assert_eq!(
        (borders(&v), aside(&v)),
        (vec![1, 0], vec!["3, 4".to_string()])
    );
    // When the text tells it all nobody waits for the pictures.
    let second = "Layer 1 from 0.00 to 6.00 m: silty sand";
    told[1].extend(lines(&["Boring B-2", second]));
    hand["log_layers"][1] = layer("B-2", 2, second);
    let d = tempfile::tempdir().unwrap();
    let p = project_of(d.path(), &told);
    let sees = reader(&hand, true);
    let v = read_with(&p, "made", Some(sees.lent(16_000)))
        .result
        .unwrap();
    assert_eq!(shown(&sees.requests()), []);
    assert_eq!(
        (borders(&v), aside(&v)),
        (vec![1, 1], vec!["3, 4".to_string()])
    );
}

/// The text of a scan is another program's guess: a model that sees looks at the sheet itself, and
/// for one that does not the guess is taken, and the user is told.
#[test]
fn a_recognized_scan_is_looked_at() {
    let log = lines(&[
        SCANNED,
        "LOG OF BORING B-1, elevation 10.0 m, depth 6.00 m",
        "Depth, m      N      MC, %",
        "1.50           9     18.2",
        "3.00          16     21.0",
        "4.50          27     15.4",
    ]);
    let row = |from: &str, n: &str, w: &str| {
        json!({"borehole": "B-1", "from": from, "unit": "m",
        "n": n, "w": w, "page": 1, "quote": format!("{from} {n} {w}")})
    };
    let hand = json!({
        "decimal_mark": ".",
        "logs": [{"borehole": "B-1", "ground": "10.0", "end": "6.00", "unit": "m", "page": 1,
            "quote": log[1]}],
        "samples": [row("1.50", "9", "18.2"), row("3.00", "16", "21.0"), row("4.50", "27", "15.4")],
    });
    let columns = json!({"kinds": [{"kind": "1.1", "section": "samples",
        "columns": ["from", "n", "w"], "all": ["unit: m"]}], "tables": [{"tables": ["1.1"],
        "borehole": "B-1"}]});
    for images in [true, false] {
        let d = tempfile::tempdir().unwrap();
        let p = project_of(d.path(), std::slice::from_ref(&log));
        let reader = Arc::new(Reader {
            images,
            ..Reader::new(ByHeart {
                knows: [hand.clone(), hand.clone()],
                names: [columns.clone(), columns.clone()],
                ..ByHeart::of("en")
            })
        });
        let r = read_with(&p, "made", Some(reader.lent(16_000)));
        assert!(r.ok, "{}", r.to_json());
        let v = r.result.unwrap();
        let samples = v["draft"]["boreholes"][0]["samples"].as_array().unwrap();
        let n: Vec<&Value> = samples.iter().map(|s| &s["n"]).collect();
        assert_eq!(n, [9, 16, 27], "{v:#}");
        let pictures = shown(&reader.requests());
        let looked = [(1, false), (1, true)];
        assert_eq!(pictures, looked[..if images { 2 } else { 0 }]);
        assert_eq!(v["scans"], if images { json!([1]) } else { json!([]) });
        assert_eq!(kinds(&v).contains(&"page-recognized".to_string()), !images);
    }
    // A locked file is refused with what to do about it, and nobody is asked.
    let d = tempfile::tempdir().unwrap();
    let p = project_of(d.path(), &[log]);
    fs::copy(report("locked.pdf"), p.join("inputs/geology/made.pdf")).unwrap();
    let nobody = Arc::new(Reader::of("en"));
    let r = read_with(&p, "made", Some(nobody.lent(16_000)));
    assert_eq!(fault(&r), ("op-failed".into(), json!("pdf-locked")));
    assert_eq!(nobody.requests().len(), 0);
}

/// The answers of the user go into the draft by the places its discrepancies name.
#[test]
fn an_import_puts_right_what_the_user_says() {
    let d = tempfile::tempdir().unwrap();
    let p = project(d.path(), "en");
    let reader = Arc::new(Reader::of("en"));
    let v = read_with(&p, "en", Some(reader.lent(16_000)))
        .result
        .unwrap();
    // PI is printed as 21 where LL - PL is 19: the liquid limit is a misprint.
    let asked = &v["discrepancies"][0];
    assert_eq!(asked["kind"], "pi-mismatch");
    let sample = asked["at"].as_str().unwrap().to_string();
    let was = v["draft"].pointer(&sample).unwrap()["ll_pct"]
        .as_f64()
        .unwrap();
    let mut fix = vec![
        // A number as models write it.
        json!({"at": format!("{sample}/ll_pct"), "value": format!("{:.1}", was + 2.0).replace('.', ",")}),
        // One that is not there, and one that is none: the places of the others stay.
        json!({"at": "/boreholes/0/samples/0", "remove": true}),
        json!({"at": "/boreholes/1/samples/0/w_pct", "remove": true}),
        json!({"at": "/boreholes/1/label", "value": "2"}),
        // Said twice it is done once.
        json!({"at": "/boreholes/0/samples/0", "remove": true}),
    ];
    for b in 0..2 {
        let place = [("x_mm", 5000 + 10_000 * b), ("y_mm", 5000)];
        let place = place.map(|(f, v)| json!({"at": format!("/boreholes/{b}/{f}"), "value": v}));
        fix.extend(place);
    }
    let import = |fix: Vec<Value>| {
        let args = json!({"file": "inputs/geology.draft.json", "fix": fix});
        run("geology.import", args, &p)
    };
    for wrong in [
        json!({"at": "/boreholes/7/label", "value": "B-9"}),
        json!({"at": "/boreholes/0/samples/99", "remove": true}),
        json!({"at": "boreholes", "value": 1}),
    ] {
        let r = import(vec![wrong.clone()]);
        let no = ("op-failed".into(), json!("geology-fix"));
        assert_eq!(fault(&r), no, "{wrong}");
    }
    for unclear in [
        json!({"at": "/boreholes/0/label"}),
        json!({"at": "/boreholes/0/label", "value": "B", "remove": true}),
    ] {
        let r = import(vec![unclear.clone()]);
        assert_eq!(fault(&r).0, "bad-args", "{unclear}");
    }
    let r = import(vec![json!({"at": "/boreholes/0/end", "value": 1})]);
    assert_eq!(fault(&r).1, "geology-file-invalid");
    let draft = p.join("inputs/geology.draft.json");
    let before = fs::read(&draft).unwrap();
    let r = import(fix.clone());
    assert!(r.ok, "{}", r.to_json());
    assert_eq!(r.result.unwrap()["samples"], 7);
    let m: Project = from_json_str(&fs::read_to_string(p.join("project.json")).unwrap()).unwrap();
    let of = &m.geology.boreholes;
    // The sample put right was the second, and is the first now.
    assert_eq!(of[0].samples[0].ll_pct.map(|v| v.0), Some(was + 2.0));
    assert_eq!(of[1].samples[0].w_pct, None);
    assert_eq!(of[1].label.as_deref(), Some("2"));
    assert_eq!((of[1].x_mm.0, of[1].y_mm.0), (15_000, 5000));
    // The line names the draft as it was and the answers, and repeats from them.
    let line = Journal::new(&p).lines().unwrap().pop().unwrap();
    assert_eq!(line.args["fix"].as_array().map(Vec::len), Some(fix.len()));
    let blob = p
        .join("inputs/blobs")
        .join(line.args["blob"].as_str().unwrap());
    assert_eq!(fs::read(blob).unwrap(), before);
    assert!(!draft.exists());
    repeats(&p);
}
