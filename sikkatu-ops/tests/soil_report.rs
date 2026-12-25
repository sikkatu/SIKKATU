// SPDX-License-Identifier: AGPL-3.0-or-later
//! `geology.read` with the model of the one who calls (PR 6.9): the server of a project has no
//! settings of a model, and the reports of `tests/geology/pdf/` are read by one that answers page
//! by page what their answers written by hand say. A report goes in as many parts as the model
//! has room for, and comes out as it does in one; what is lost is told and asked for again;
//! `geology.import` puts right what the user says is not so.

#[path = "common/by_heart.rs"]
mod by_heart;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use by_heart::{report, ByHeart, SECOND};
use serde_json::{json, Value};
use sikkatu_model::{from_json_str, Project, Timestamp, Uuid};
use sikkatu_ops::llm::{broke_off, Answered, Failure, Lent, Transport};
use sikkatu_ops::{dispatch, Actor, Call, Channel, Env, Journal, Progress, Reply};

fn read_json(file: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(file).unwrap()).unwrap()
}

/// What goes wrong with a request, by its words; nothing when it is answered.
type Trouble = dyn Fn(&str) -> Option<Failure> + Send + Sync;

/// The model of the one who calls.
struct Reader {
    by_heart: ByHeart,
    images: bool,
    trouble: Box<Trouble>,
    /// The words of each request, and whether a picture came with them.
    asked: Mutex<Vec<(String, bool)>>,
}

impl Reader {
    fn new(by_heart: ByHeart) -> Reader {
        Reader {
            by_heart,
            images: false,
            trouble: Box::new(|_| None),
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
        let answer = self.by_heart.says(&user);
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

/// However little the model writes at a time, what comes of a report is the same; it asks for
/// a request once, whoever calls the operation again.
#[test]
fn a_report_in_parts_comes_out_as_in_one() {
    let d = tempfile::tempdir().unwrap();
    for (name, tokens, rows) in [
        ("en", 16_000, usize::MAX),
        ("en", 1_500, usize::MAX),
        ("ru", 1_500, usize::MAX),
        ("zh", 1_500, 9),
        ("th", 1_500, 6),
    ] {
        let dir = d.path().join(format!("{name}-{tokens}"));
        fs::create_dir_all(&dir).unwrap();
        let p = project(&dir, name);
        let reader = Arc::new(Reader::new(ByHeart {
            rows,
            ..ByHeart::of(name)
        }));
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
        assert_eq!(asked > 2, tokens < 16_000, "{name}: {asked}");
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
        assert_eq!(again == 0, rows == usize::MAX, "{name}: {again}");
        repeats(&p);
    }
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
        Reader::new(ByHeart {
            blind,
            ..ByHeart::of("en")
        })
    };
    let reader = Arc::new(blind([true, true]));
    let lent = || Some(reader.lent(16_000));
    let v = read_with(&p, "en", lent()).result.unwrap();
    assert_eq!(v["draft"], whole["draft"]);
    assert_eq!(v["discrepancies"], whole["discrepancies"]);
    let asked = reader.requests();
    assert_eq!((asked.len(), &v["requests"]), (4, &json!(4)));
    let marked = |words: &str| {
        let (_, rest) = words.split_once("[[from here]]\n")?;
        let (wanted, _) = rest.split_once("\n[[to here]]")?;
        Some(wanted.split_whitespace().collect::<Vec<_>>().join(" "))
    };
    let marked: Vec<Option<String>> = asked.iter().map(|(words, _)| marked(words)).collect();
    assert_eq!(marked, [None, None, Some(row.into()), Some(row.into())]);
    // Of the two only the one that has not seen it is asked. A model that is gone by then is no
    // reason to refuse what was read.
    for (i, gone) in [(1, false), (2, true)] {
        let d = d.path().join(i.to_string());
        fs::create_dir_all(&d).unwrap();
        let p = project(&d, "en");
        let mut once = blind([false, true]);
        if gone {
            once.trouble = Box::new(|words| {
                let again = words.contains("[[from here]]");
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
        let asked = once.requests();
        assert_eq!(asked.len(), 3);
        let words = &asked[2].0;
        assert!(words.contains(SECOND) && words.contains("[[from here]]"));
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
        let mine = words.contains(SECOND) && words.contains("id=\"p2\"");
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
    assert!(left.iter().all(|(words, _)| words.contains(SECOND)));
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

/// A PDF with these lines on its pages; one without any is a grey sheet, as a scan is.
fn pdf_of(pages: &[Vec<String>]) -> Vec<u8> {
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        String::new(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
    ];
    let mut kids = String::new();
    for lines in pages {
        let page = objects.len() + 1;
        kids.push_str(&format!("{page} 0 R "));
        objects.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents {} 0 R \
             /Resources << /Font << /F1 3 0 R >> >> >>",
            page + 1
        ));
        let mut drawn = String::new();
        for (i, line) in lines.iter().enumerate() {
            drawn.push_str(&format!(
                "BT /F1 11 Tf 60 {} Td ({line}) Tj ET\n",
                780 - 16 * i
            ));
        }
        if lines.is_empty() {
            drawn = "0.8 g 60 60 400 600 re f".into();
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
/// pages without a table on which there was nothing are not read twice.
#[test]
fn a_report_is_read_without_its_pictures() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("p");
    assert!(run("project.new", json!({"title": "t"}), &p).ok);
    let words = |n: usize| {
        vec![
            format!("Chapter {n}"),
            "Nothing is said of the soil.".into(),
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
    let twice = |n: usize| {
        let has = |w: &String| w.contains(SECOND) && w.contains(&format!("id=\"p{n}\""));
        asked.iter().any(|(w, _)| has(w))
    };
    assert!(twice(9) && twice(12) && !(1..9).any(twice));
    // Those shown at a time are enough to know that it looks at none.
    let pictures = asked.iter().filter(|(_, picture)| *picture).count();
    assert_eq!(pictures, 3);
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
