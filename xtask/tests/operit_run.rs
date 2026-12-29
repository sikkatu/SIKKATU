// SPDX-License-Identifier: AGPL-3.0-or-later
//! The package of Operit at work (PR 6.9): its scripts run in QuickJS, the engine of Operit,
//! with stand-ins for what Operit gives them (`operit/stand_in.js`), against the program. The
//! package has the program with it, puts it in its place and starts it, as on a tablet.
//!
//! That program is this test: with the variable [`AS_PROGRAM`] it is `sikkatu`. So the test
//! has a `main` of its own.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::time::Duration;

use rquickjs::{CatchResultExt, Context, Function, Promise, Runtime};
use serde_json::{json, Value};
use sikkatu_model::sha256_hex;
use xtask::operit::{archive, script, Package, PACKAGES};

#[path = "../../sikkatu-ops/tests/common/by_heart.rs"]
mod by_heart;
#[path = "../../sikkatu-verify/tests/common/cad.rs"]
mod cad;

use by_heart::{report, ByHeart};

const AS_PROGRAM: &str = "SIKKATU_TEST_AS_PROGRAM";
/// The name Android knows SikkatuCAD by.
const CAD: &str = "com.sikkatu.sikkatucad";
/// Where Android has the letters of Chinese.
const LETTERS: &str = "/system/fonts/NotoSansCJK-Regular.ttc";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if std::env::var_os(AS_PROGRAM).is_some() {
        std::process::exit(sikkatu_cli::main_with(&args));
    }
    let tests: [(&str, fn()); 12] = [
        (
            "the_package_brings_the_program",
            the_package_brings_the_program,
        ),
        (
            "a_chinese_tablet_lends_its_letters",
            a_chinese_tablet_lends_its_letters,
        ),
        (
            "a_house_is_made_with_the_tools",
            a_house_is_made_with_the_tools,
        ),
        ("a_lost_answer_is_found_again", a_lost_answer_is_found_again),
        (
            "the_model_of_the_user_reads_a_report",
            the_model_of_the_user_reads_a_report,
        ),
        (
            "a_model_without_room_gets_more",
            a_model_without_room_gets_more,
        ),
        (
            "a_document_of_a_maker_is_found_and_read",
            a_document_of_a_maker_is_found_and_read,
        ),
        (
            "the_climate_of_the_plot_is_brought",
            the_climate_of_the_plot_is_brought,
        ),
        ("another_program_gives_way", another_program_gives_way),
        ("the_screens_show_and_speak", the_screens_show_and_speak),
        (
            "sikkatucad_comes_to_the_screen",
            sikkatucad_comes_to_the_screen,
        ),
        (
            "the_file_alone_says_what_it_needs",
            the_file_alone_says_what_it_needs,
        ),
    ];
    let wanted = args.first().filter(|a| !a.starts_with('-'));
    for (name, test) in tests {
        if wanted.is_none_or(|w| name.contains(w.as_str())) {
            test();
            println!("test {name} ... ok");
        }
    }
}

// ---------------------------------------------------------------- the tablet

/// The answer to a request that is to be lost on its way.
#[derive(PartialEq)]
enum Lost {
    /// The answer comes.
    No,
    /// The request was heard, its answer does not come.
    Answer,
    /// The server is gone as well.
    Server,
}

/// A tablet: the files of the package, those of the user and the Linux of Operit.
struct Tablet {
    dir: tempfile::TempDir,
    port: u16,
    env: BTreeMap<String, String>,
    /// What its user speaks.
    language: &'static str,
    files: BTreeMap<String, Vec<u8>>,
    /// What the scripts asked for, in turn.
    asked: Vec<(String, Value)>,
    lost: Lost,
    /// SikkatuCAD, when it is at work on the tablet; the port it will have when it is opened;
    /// and what was copied last.
    cad: Option<cad::Cad>,
    closed: Option<u16>,
    copied: Option<String>,
    /// Another application is on the screen.
    hidden: bool,
    /// What is at some addresses of the internet.
    internet: BTreeMap<String, Vec<u8>>,
    /// The model the user has chosen, and what is wrong with it.
    model: Model,
}

/// The models of Operit: the one of the conversations, and one for pictures.
struct Model {
    knows: ByHeart,
    /// What it says to a question with these words, before what it knows.
    told: Vec<(String, String)>,
    /// Whether the one of the conversations sees pictures itself.
    sees: bool,
    /// The refusals to come, in turn.
    refuses: Vec<&'static str>,
    /// The limit of its answers, tokens, and what it takes to think before the first word: by
    /// itself, and with the depth its user has chosen.
    limit: u64,
    thinks: [u64; 2],
}

/// The files of a package made after [`unpacked`], with another program.
fn newer() -> BTreeMap<String, Vec<u8>> {
    let mut program = program();
    program.extend(b"# a newer one\n");
    files_of(&program)
}

/// The program of the package: this test.
fn program() -> Vec<u8> {
    let this = std::env::current_exe().unwrap();
    format!(
        "#!/bin/sh\n{AS_PROGRAM}=1 exec '{}' \"$@\"\n",
        this.display()
    )
    .into_bytes()
}

/// The files of the package, taken out of its archive.
fn unpacked() -> BTreeMap<String, Vec<u8>> {
    files_of(&program())
}

fn files_of(program: &[u8]) -> BTreeMap<String, Vec<u8>> {
    let packed = archive(Some(program), &[], "1.0.0").unwrap();
    let mut zip = zip::ZipArchive::new(Cursor::new(packed)).unwrap();
    let mut files = BTreeMap::new();
    for i in 0..zip.len() {
        let mut file = zip.by_index(i).unwrap();
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).unwrap();
        files.insert(file.name().unwrap().to_string(), bytes);
    }
    files
}

impl Tablet {
    fn new(files: BTreeMap<String, Vec<u8>>) -> Rc<RefCell<Tablet>> {
        let dir = tempfile::tempdir().unwrap();
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = port.local_addr().unwrap().port();
        std::fs::create_dir(dir.path().join("home")).unwrap();
        std::fs::create_dir_all(dir.path().join("sdcard/Download")).unwrap();
        let home = dir.path().join("home/.sikkatu").display().to_string();
        let env = BTreeMap::from([
            (
                "SIKKATU_URL".to_string(),
                format!("http://127.0.0.1:{port}"),
            ),
            ("SIKKATU_HOME".to_string(), home),
            ("SIKKATU_LLM".to_string(), "off".to_string()),
        ]);
        Rc::new(RefCell::new(Tablet {
            dir,
            port,
            env,
            language: "ru-RU",
            files,
            asked: Vec::new(),
            lost: Lost::No,
            cad: None,
            closed: None,
            copied: None,
            hidden: false,
            internet: BTreeMap::new(),
            model: Model {
                knows: ByHeart::of("en"),
                told: Vec::new(),
                sees: false,
                refuses: Vec::new(),
                limit: 4096,
                thinks: [0, 0],
            },
        }))
    }

    /// A path of the folder of Sikkatu.
    fn home(&self, path: &str) -> PathBuf {
        self.dir.path().join("home/.sikkatu").join(path)
    }

    /// The file of the user at `path` on the tablet.
    fn file(&self, path: &str) -> PathBuf {
        let path = path.strip_prefix("/sdcard/").expect("a file of the user");
        self.dir.path().join("sdcard").join(path)
    }

    /// How often the scripts asked for `name`.
    fn times(&self, name: &str) -> usize {
        self.asked.iter().filter(|(n, _)| n == name).count()
    }

    /// The lines of the journal of `project` that are of the operation `op`.
    fn lines(&self, project: &str, op: &str) -> usize {
        let path = self.home("projects").join(project).join("ops.jsonl");
        let text = std::fs::read_to_string(path).unwrap();
        let all = text
            .lines()
            .map(|l| serde_json::from_str::<Value>(l).unwrap());
        all.filter(|l| l["op"] == op).count()
    }

    fn stop(&self) {
        let file = self.home("token");
        let mut stop = Command::new(std::env::current_exe().unwrap());
        stop.env(AS_PROGRAM, "1")
            .args(["serve", "--stop", "--http"]);
        stop.arg(format!("127.0.0.1:{}", self.port));
        stop.arg("--token-file").arg(file);
        stop.stdout(Stdio::null()).stderr(Stdio::null());
        stop.status().unwrap();
    }

    fn answer(&mut self, name: &str, given: &Value) -> Result<Value, String> {
        self.asked.push((name.to_string(), given.clone()));
        let first = &given[0];
        let text = |v: &Value| v.as_str().unwrap_or("").to_string();
        match name {
            "env" => Ok(json!(self.env.get(&text(first)))),
            "language" => Ok(json!(self.language)),
            "width" => Ok(json!(840)),
            "hidden" => Ok(json!(self.hidden)),
            "clipboard" => Ok(json!(self.copied)),
            "installed" => {
                let there = self.cad.is_some() || self.closed.is_some();
                Ok(json!(there && first == CAD))
            }
            "start" => {
                if let Some(port) = self.closed.take() {
                    self.cad = Some(cad::Cad::at(port));
                }
                if let Some(cad) = self.cad.as_ref().filter(|_| first == CAD) {
                    cad.state().seen = true;
                }
                Ok(json!({}))
            }
            "file" => match self.files.get(&text(first)) {
                Some(bytes) => Ok(json!(String::from_utf8_lossy(bytes))),
                None => Err(format!("no file {first}")),
            },
            "http" if !is_here(first) => {
                assert!(first["headers"]["Authorization"].is_null(), "{first}");
                let page = self.page(first)?;
                Ok(json!({"statusCode": 200, "content": String::from_utf8(page).unwrap()}))
            }
            // A browser finds what a plain request does not get.
            "visit" => {
                let link = |to: &str, words: &str| json!({"url": to, "text": words});
                self.page(&json!({"url": format!("browser {}", text(&first["url"]))}))?;
                Ok(json!({"links": [
                    link("https://duckduckgo.com/feedback.html", "Feedback"),
                    link(&format!("https://www.bing.com/ck/a?!&&p=1&u=a1{}&ntb=1", "aHR0cHM6Ly9ub3JkdmlrLmV4YW1wbGUvaHItdA"), "HR-T series"),
                ]}))
            }
            "http" => self.http(first),
            "shell" => self.shell(&text(first)),
            "resource" => {
                assert_eq!(first, "program");
                let path = self.dir.path().join(text(&given[1]));
                std::fs::write(&path, &self.files["program.gz"]).unwrap();
                Ok(json!(path))
            }
            "exists" if first == LETTERS => Ok(json!({"exists": true, "size": 7})),
            "exists" => {
                let path = match given[1] == "linux" {
                    true => PathBuf::from(text(first)),
                    false => self.file(&text(first)),
                };
                let size = path.metadata().map_or(0, |m| m.len());
                Ok(json!({"exists": path.exists(), "isDirectory": path.is_dir(), "size": size}))
            }
            "copy" => {
                assert_eq!((first, &given[3]), (&json!(LETTERS), &json!("android")));
                assert_eq!(given[4], "linux");
                let to = PathBuf::from(text(&given[1]));
                std::fs::create_dir_all(to.parent().unwrap()).unwrap();
                std::fs::write(to, "letters").unwrap();
                Ok(json!({}))
            }
            "download" => {
                let to = self.file(&text(&first["destination"]));
                std::fs::create_dir_all(to.parent().unwrap()).unwrap();
                let (status, body) = match is_here(first) {
                    true => request("GET", first, None)?,
                    false => (200, self.page(first)?),
                };
                if status != 200 {
                    return Err(format!("HTTP {status}"));
                }
                std::fs::write(to, body).unwrap();
                Ok(json!({"successful": true}))
            }
            "upload" => {
                let given = &first["files"][0];
                let sent = self.file(&text(&given["file_path"]));
                let (field, name) = (text(&given["field_name"]), text(&given["file_name"]));
                let head = format!("form-data; name=\"{field}\"; filename=\"{name}\"");
                let head = format!("--b\r\nContent-Disposition: {head}\r\n\r\n");
                let mut body = head.into_bytes();
                body.extend(std::fs::read(sent).unwrap());
                body.extend(b"\r\n--b--\r\n");
                let (status, body) = request("POST", first, Some(("b", &body)))?;
                Ok(json!({"statusCode": status, "content": String::from_utf8_lossy(&body)}))
            }
            "list" => {
                let all = std::fs::read_dir(self.file(&text(first))).map_err(|e| e.to_string())?;
                let mut names: Vec<String> = all
                    .map(|f| f.unwrap().file_name().into_string().unwrap())
                    .collect();
                names.sort();
                // The time of a file is told by its name here.
                let entry = |name: &String| {
                    let minute = name.chars().rfind(char::is_ascii_digit).unwrap_or('0');
                    let time = format!("Dec 25 10:0{minute}");
                    json!({"name": name, "isDirectory": false, "lastModified": time})
                };
                let entries: Vec<Value> = names.iter().map(entry).collect();
                Ok(json!({"entries": entries}))
            }
            "find" => {
                let path = format!("{}/{}", text(first), text(&given[1]).replace('?', "["));
                let there = self.file(&path).is_file();
                Ok(json!({"files": if there { vec![path] } else { vec![] }}))
            }
            "write" => {
                // A picture comes as base64: what a JPEG begins with.
                assert!(text(&given[1]).starts_with("/9j/"));
                std::fs::write(self.file(&text(first)), "a picture").unwrap();
                Ok(json!({}))
            }
            "read" => {
                assert!(self.file(&text(&first["path"])).is_file());
                assert_eq!(first["direct_image"], "true");
                Ok(json!({"content": "<link type=\"image\" id=\"p1\"></link>"}))
            }
            "delete" => {
                std::fs::remove_file(self.file(&text(first))).unwrap();
                Ok(json!({}))
            }
            "chosen" => {
                let eyes = first == "IMAGE_RECOGNITION";
                Ok(json!({
                    "configId": if eyes { "for-eyes" } else { "for-talks" },
                    "selectedModel": if eyes { "eyes-7b" } else { "talk-1" },
                    "config": {
                        "modelName": "talk-1, talk-2",
                        "apiProviderType": "OPENAI_GENERIC",
                        "apiKeyPreview": "sk-...1234",
                        "enableDirectImageProcessing": eyes || self.model.sees,
                        "maxTokensEnabled": !eyes,
                        "maxTokens": self.model.limit,
                        "maxConcurrentRequests": 3,
                    },
                }))
            }
            "model" => {
                if !self.model.refuses.is_empty() {
                    let why = self.model.refuses.remove(0);
                    return Err(format!("Error calling chat model: {why}"));
                }
                let turns = first["turns"].as_array().unwrap();
                let words = text(&turns.last().unwrap()["content"]);
                assert_eq!(turns[0]["kind"], "SYSTEM");
                // One that has thought until its limit gives nothing back, and nobody says why.
                let as_chosen = first["enableThinking"] == true;
                let thinks = self.model.thinks[usize::from(as_chosen)];
                let told = self
                    .model
                    .told
                    .iter()
                    .find(|(of, _)| words.contains(&of[..]));
                let says = match (thinks < self.model.limit, told) {
                    (true, Some((_, says))) => says.clone(),
                    (true, None) => self.model.knows.says(&words),
                    (false, _) => String::new(),
                };
                Ok(json!({"text": says, "finishReason": "stop"}))
            }
            "set" => {
                assert_eq!(first, "for-talks");
                assert_eq!(given[1]["max_tokens_enabled"], true);
                self.model.limit = given[1]["max_tokens"].as_u64().unwrap();
                Ok(json!({}))
            }
            // What only the hands of the user would show.
            _ => Ok(json!({})),
        }
    }

    /// What is at an address of the internet.
    fn page(&self, asked: &Value) -> Result<Vec<u8>, String> {
        let page = self.internet.get(asked["url"].as_str().unwrap());
        page.cloned()
            .ok_or_else(|| "Unable to resolve host".to_string())
    }

    fn http(&mut self, asked: &Value) -> Result<Value, String> {
        // It is not waited here as long as on a tablet: what takes longer is a job. Plans are
        // one on any machine: a fast one makes those of a small house in less than a second.
        let mut asked = asked.clone();
        let url = asked["url"].as_str().unwrap();
        let wait = if url.contains("/tools/plan_generate?") {
            "wait=0"
        } else {
            "wait=1"
        };
        asked["url"] = url.replace("wait=50", wait).into();
        let method = asked["method"].as_str().unwrap().to_string();
        let body = asked["body"].as_str().map(|b| b.as_bytes().to_vec());
        // The client of Operit makes no such request without a body.
        assert_eq!(
            method == "POST",
            body.as_ref().is_some_and(|b| !b.is_empty())
        );
        let (status, body) = request(&method, &asked, body.as_deref().map(|b| ("", b)))?;
        match std::mem::replace(&mut self.lost, Lost::No) {
            Lost::No => {
                let content = String::from_utf8(body).unwrap();
                return Ok(json!({"statusCode": status, "content": content}));
            }
            Lost::Answer => {}
            Lost::Server => self.stop(),
        }
        Err("Error executing HTTP request: timeout".to_string())
    }

    fn shell(&self, script: &str) -> Result<Value, String> {
        let file = self.dir.path().join("script");
        std::fs::write(&file, script).unwrap();
        let mut bash = Command::new("/bin/bash");
        bash.args(["--noprofile", "--norc"]).arg(file).env_clear();
        bash.env("HOME", self.dir.path().join("home"));
        bash.env("PATH", "/usr/bin:/bin");
        let done = bash.stdin(Stdio::null()).output().unwrap();
        let output = [done.stdout, done.stderr].concat();
        Ok(json!({
            "output": String::from_utf8_lossy(&output),
            "exitCode": done.status.code(),
            "timedOut": false,
        }))
    }
}

impl Drop for Tablet {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Whether a request is for the server of this device.
fn is_here(asked: &Value) -> bool {
    asked["url"]
        .as_str()
        .unwrap()
        .starts_with("http://127.0.0.1:")
}

/// One request over the network; `body` with the boundary of its parts, if it has any.
fn request(
    method: &str,
    asked: &Value,
    body: Option<(&str, &[u8])>,
) -> Result<(u16, Vec<u8>), String> {
    let agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .proxy(None)
        .timeout_global(Some(Duration::from_secs(100)))
        .build()
        .new_agent();
    let mut request = ureq::http::Request::builder()
        .method(method)
        .uri(asked["url"].as_str().unwrap());
    for (name, value) in asked["headers"].as_object().into_iter().flatten() {
        request = request.header(name, value.as_str().unwrap());
    }
    if let Some((parts, _)) = body.filter(|(parts, _)| !parts.is_empty()) {
        let kind = format!("multipart/form-data; boundary={parts}");
        request = request.header("Content-Type", kind);
    }
    let done = match body {
        Some((_, bytes)) => agent.run(request.body(bytes).unwrap()),
        None => agent.run(request.body(()).unwrap()),
    };
    let mut answer = done.map_err(|e| match e {
        ureq::Error::ConnectionFailed | ureq::Error::Io(_) => {
            "Error executing HTTP request: Failed to connect to /127.0.0.1".to_string()
        }
        e => format!("Error executing HTTP request: {e}"),
    })?;
    let body = answer.body_mut().with_config().limit(1 << 30).read_to_vec();
    Ok((answer.status().as_u16(), body.unwrap()))
}

// ---------------------------------------------------------------- its engine

/// An engine of Operit: what a script keeps in memory lasts as long.
struct Engine(Context);

impl Engine {
    fn new(tablet: &Rc<RefCell<Tablet>>) -> Engine {
        let runtime = Runtime::new().unwrap();
        let context = Context::full(&runtime).unwrap();
        let tablet = Rc::clone(tablet);
        let native = move |name: String, given: String| {
            let given = serde_json::from_str(&given).unwrap();
            match tablet.borrow_mut().answer(&name, &given) {
                Ok(is) => json!({"is": is}).to_string(),
                Err(e) => json!({"error": e}).to_string(),
            }
        };
        context.with(|js| {
            let native = Function::new(js.clone(), native).unwrap();
            js.globals().set("native", native).unwrap();
            let done = js.eval::<(), _>(include_str!("operit/stand_in.js"));
            done.catch(&js).unwrap();
        });
        Engine(context)
    }

    /// What `script`, the inside of an `async` function, gives back.
    fn run(&self, script: &str) -> Value {
        let script = format!("(async () => {{\n{script}\n}})().then((v) => JSON.stringify(v))");
        let text = self.0.with(|js| {
            let promise: Promise = js.eval(script).catch(&js).unwrap();
            let text = promise.finish::<Option<String>>().catch(&js);
            let text = text.unwrap_or_else(|e| panic!("{e}"));
            // What was not waited for goes on, as it does there.
            js.drain_jobs().unwrap();
            text
        });
        text.map_or(Value::Null, |t| serde_json::from_str(&t).unwrap())
    }

    /// The tool `name` called the way Operit does it, of the package that has it.
    fn tool(&self, name: &str, given: Value) -> Value {
        let own = |p: &&Package| script(p, true, "1.0.0").contains(&format!("exports.{name} = "));
        let package = PACKAGES
            .iter()
            .find(own)
            .unwrap_or_else(|| panic!("no {name}"));
        self.run(&format!(
            "return load('{}.js').{name}({given});",
            package.name
        ))
    }

    /// The answer to a call that is refused: what the model reads of it.
    fn refused(&self, name: &str, given: Value) -> String {
        let v = self.tool(name, given);
        assert_eq!(v["success"], false, "{v}");
        v["message"].as_str().unwrap().to_string()
    }

    fn done(&self, name: &str, given: Value) -> Value {
        let v = self.tool(name, given);
        assert_eq!(v["ok"], true, "{name}: {v}");
        v
    }
}

/// The words `name` of the package in Russian.
fn say(name: &str) -> &'static str {
    let words = sikkatu_model::lang::with(sikkatu_model::lang::Lang::Ru, || {
        sikkatu_model::lang::TextFile::Messages.value()["operit"]["say"][name].as_str()
    });
    words.unwrap()
}

/// A file of the recorded briefs.
fn brief(name: &str) -> String {
    let path = xtask::workspace_root().join("tests/briefs").join(name);
    std::fs::read_to_string(path).unwrap()
}

// ---------------------------------------------------------------- the tests

/// A tablet that has nothing gets the program, a token and a server; the next call finds them.
fn the_package_brings_the_program() {
    let tablet = Tablet::new(unpacked());
    let engine = Engine::new(&tablet);
    let v = engine.done("project_list", json!({}));
    assert_eq!(v["result"]["projects"], json!([]));
    {
        let t = tablet.borrow();
        assert_eq!(std::fs::read(t.home("bin/sikkatu")).unwrap(), program());
        let sum = std::fs::read_to_string(t.home("bin/sikkatu.sha256")).unwrap();
        assert_eq!(sum.trim(), sha256_hex(&program()).as_str());
        let left = std::fs::read_dir(t.home("bin")).unwrap().count();
        assert_eq!(left, 2, "nothing of the way there is left");
        // Looked for, put there, started.
        assert_eq!((t.times("shell"), t.times("resource")), (3, 1));
    }
    engine.done("project_new", json!({"project": "house", "title": "t"}));
    assert_eq!(tablet.borrow().times("shell"), 3);
    // Another engine of Operit finds the server; the token it reads from its file.
    let other = Engine::new(&tablet);
    let v = other.done("project_list", json!({}));
    assert_eq!(v["result"]["projects"][0]["name"], "house");
    assert_eq!(tablet.borrow().times("resource"), 1);
    // Operit has ended, and the server with it.
    tablet.borrow().stop();
    engine.done("project_status", json!({"project": "house"}));
    assert_eq!(tablet.borrow().times("resource"), 1);
}

/// Drawings in Chinese are printed with a font of the tablet, which its Linux does not see: it is
/// put there once, and the server is told where.
fn a_chinese_tablet_lends_its_letters() {
    let tablet = Tablet::new(unpacked());
    let engine = Engine::new(&tablet);
    engine.done("project_list", json!({}));
    assert_eq!(tablet.borrow().times("copy"), 0, "nobody here reads them");
    tablet.borrow_mut().language = "zh-Hans-CN";
    for _ in 0..2 {
        tablet.borrow().stop();
        Engine::new(&tablet).done("project_list", json!({}));
    }
    let t = tablet.borrow();
    assert_eq!(t.times("copy"), 1);
    assert!(t.home("fonts/NotoSansCJK-Regular.ttc").is_file());
    let (_, start) = t.asked.iter().rfind(|(n, _)| n == "shell").unwrap();
    let start = start[0].as_str().unwrap();
    assert!(start.contains("export SIKKATU_FONT_DIRS=\"$H/fonts\""));
}

/// From the words of the user to files he finds: what Operit adds to a call goes nowhere, a
/// long operation is waited for, a refusal is one for Operit too, and says all of itself.
fn a_house_is_made_with_the_tools() {
    let tablet = Tablet::new(unpacked());
    let engine = Engine::new(&tablet);
    let house = |mut more: Value| {
        more["project"] = "dom".into();
        more["__operit_package_lang"] = "ru".into();
        more
    };
    let v = engine.done("project_new", house(json!({"title": "t", "dry_run": null})));
    assert!(v.get("note").is_none());
    let e = engine.refused("project_status", json!({"project": "none"}));
    let e: Value = serde_json::from_str(&e).unwrap();
    assert_eq!(e["error"]["code"], "project-not-found");

    let read: Value = serde_json::from_str(&brief("b09.hand.json")).unwrap();
    let facts = read[0].to_string();
    let words = json!({"text": brief("b09.txt"), "facts": facts, "reason": "the brief"});
    engine.done("brief_parse", house(words));
    let v = engine.done("brief_summary", house(json!({})));
    let hash = v["result"]["summary_hash"].clone();
    let confirmed = json!({"summary_hash": hash, "owner_reply": "yes"});
    engine.done("brief_confirm", house(confirmed));

    // Numbers and lists come as texts, and `null` for what is left out.
    let wish = json!({"variants": "1", "seed": "null"});
    let v = engine.done("plan_generate", house(wish));
    let tag = r#"<sikkatu project="dom"></sikkatu>"#;
    assert!(v["note"].as_str().unwrap().contains(tag), "{v}");
    let (run, id) = (&v["result"]["run"], &v["result"]["candidates"][0]["id"]);
    let t = tablet.borrow();
    let jobs = t.asked.iter().filter(|(n, v)| n == "http" && is_job(&v[0]));
    assert!(jobs.count() > 0, "it was a job for the server");
    drop(t);
    engine.done("plan_apply", house(json!({"run": run, "candidate": id})));

    // What the program says of a roof goes to the user as it is.
    let roof = json!([{"op": "arch.fit_roof", "args": {}}]).to_string();
    let edit = json!({"edits": roof, "reason": "the roof"});
    let v = engine.done("arch_edit_batch", house(edit));
    assert!(v["result"]["roof"].is_string(), "{v}");
    let whole = say("as_it_is").replace("{name}", "roof");
    assert!(v["note"].as_str().unwrap().starts_with(&whole));
    // The rafters are shown in the house, and their sheets are there before the release.
    engine.done("struct_derive", house(json!({"country": "th"})));
    let v = engine.done("roof_run", house(json!({})));
    let tag = r#"<sikkatu project="dom" look="roof"></sikkatu>"#;
    assert!(v["note"].as_str().unwrap().contains(tag), "{v}");
    let sheets = v["result"]["sheets"].as_array().unwrap().len();
    let sheet = v["result"]["sheets"][2].as_str().unwrap().to_string();
    let v = engine.done("save", house(json!({"path": sheet})));
    let saved = "/sdcard/Download/Sikkatu/dom/drawings/R-03_plates.dxf";
    assert_eq!(v["saved"], json!([saved]));
    // On paper they say of which house they are. The core that prints is not in this program: what
    // is in the way the server says, not the number Operit has of it.
    let e = engine.refused("save", house(json!({"path": "print/drawings.pdf"})));
    assert!(e.contains("/files/dom/print/drawings.pdf"), "{e}");
    let t = tablet.borrow();
    let paper = t.asked.iter().rfind(|(n, _)| n == "download").unwrap();
    let to = "/sdcard/Download/Sikkatu/dom/dom-drawings.pdf";
    assert_eq!(paper.1[0]["destination"], to);
    let from = paper.1[0]["url"].as_str().unwrap();
    assert!(from.ends_with("/files/dom/print/drawings.pdf"), "{from}");
    drop(t);

    let e = engine.refused("save", house(json!({})));
    assert!(e.contains("export_all") && e.contains("dom"), "{e}");
    let made = engine.done("export_all", house(json!({})));
    let files = made["result"]["files"].as_array().unwrap().len();
    let v = engine.done("save", house(json!({})));
    let saved = "/sdcard/Download/Sikkatu/dom/model.ifc";
    let all = v["saved"].as_array().unwrap();
    assert_eq!(all.len(), files, "{v}");
    assert_eq!(all[0], saved);
    // The model, the points it is set out by, the sheets of the house and of its roof, the schedule
    // of the rafters and what else the house takes.
    let papers = |of: &str| {
        let at = format!("/sdcard/Download/Sikkatu/dom/{of}");
        let own = all.iter().filter(|f| f.as_str().unwrap().starts_with(&at));
        own.count()
    };
    assert_eq!(papers("drawings/R-"), sheets);
    assert!(papers("drawings/A-") > 7, "{v}");
    assert_eq!(papers("setout.csv"), 1);
    assert_eq!(papers("schedules/"), files - papers("drawings/") - 2);
    for name in ["rafters.csv", "quantities.xlsx"] {
        let name = format!("/sdcard/Download/Sikkatu/dom/schedules/{name}");
        assert!(all.contains(&json!(name)), "{v}");
    }
    // The screen tells how many they are and where.
    let v = engine.run(
        "const s = screen('house.ui.js');
         await s.shown();
         s.find('WebView');
         return (await s.page('save', 'dom', '')).told;",
    );
    let folder = "/sdcard/Download/Sikkatu/dom";
    let told = say("saved_all").replace("{n}", &files.to_string());
    assert_eq!(v, told.replace("{folder}", folder));
    let ifc = std::fs::read(tablet.borrow().file(saved)).unwrap();
    assert!(ifc.starts_with(b"ISO-10303-21;"));

    // A file of the user, by the name he gave it.
    let map = xtask::workspace_root().join("tests/site/g01.kml");
    let at = "/sdcard/Download/my plot.kml";
    std::fs::copy(&map, tablet.borrow().file(at)).unwrap();
    let v = engine.tool("upload", json!({"path": at}));
    let sum = sha256_hex(&std::fs::read(map).unwrap());
    assert_eq!(v["blob"], sum.as_str(), "{v}");
    engine.done("project_new", json!({"project": "plot", "title": "t"}));
    let given = json!({"project": "plot", "file": v["name"], "blob": v["blob"]});
    let v = engine.done("site_import", given);
    assert_eq!(v["result"]["file"], "inputs/my plot.kml");
    let e = engine.refused("upload", json!({"path": "/sdcard/none.dxf"}));
    assert_eq!(e, say("no_file").replace("{path}", "/sdcard/none.dxf"));
    let e = engine.refused("save", house(json!({"path": "../project.json"})));
    assert_eq!(e, say("no_file").replace("{path}", "../project.json"));

    let v = engine.done("skill", json!({"name": "call-protocol"}));
    assert!(v["skill"].as_str().unwrap().contains("project.status"));
    for (tool, given) in [
        ("skill", json!({"name": "x"})),
        ("job", json!({"job": "x"})),
    ] {
        let e: Value = serde_json::from_str(&engine.refused(tool, given)).unwrap();
        assert_eq!(e["ok"], false);
    }
    assert!(!tablet.borrow().env.contains_key("SIKKATU_TOKEN"));
}

fn is_job(asked: &Value) -> bool {
    asked["url"].as_str().unwrap().contains("/jobs/")
}

/// An answer that does not come is asked for again by its key, and the operation is made once.
/// When the server was started anew meanwhile, nobody knows, and the model is told where to
/// look.
fn a_lost_answer_is_found_again() {
    let tablet = Tablet::new(unpacked());
    let engine = Engine::new(&tablet);
    let house = json!({"project": "dom", "title": "t"});
    engine.done("project_new", house);
    let words = |text: &str| json!({"project": "dom", "text": text, "facts": "{}"});
    engine.done("project_status", json!({"project": "dom"}));

    tablet.borrow_mut().lost = Lost::Answer;
    engine.tool("brief_parse", words("one"));
    assert_eq!(tablet.borrow().lines("dom", "brief.parse"), 1);

    tablet.borrow_mut().lost = Lost::Server;
    let e = engine.refused("brief_parse", words("two"));
    assert_eq!(e, say("lost"));
    assert_eq!(tablet.borrow().lines("dom", "brief.parse"), 2);
    // What only reads is asked again whatever happened.
    tablet.borrow_mut().lost = Lost::Server;
    engine.done("project_status", json!({"project": "dom"}));
}

/// Nobody has told Sikkatu of a language model. A report in PDF is read all the same: by the one
/// the user has chosen in Operit, which gets no more at a time than it takes. The file is found
/// though the model knows only the name it had.
fn the_model_of_the_user_reads_a_report() {
    let tablet = Tablet::new(unpacked());
    tablet.borrow_mut().env.remove("SIKKATU_LLM");
    let engine = Engine::new(&tablet);
    engine.done("project_new", json!({"project": "dom", "title": "t"}));
    let attached = tablet.borrow().file("/sdcard/Download/Operit/cleanOnExit");
    std::fs::create_dir_all(&attached).unwrap();
    let put = |name: &str, to: PathBuf| std::fs::copy(report(name), to).unwrap();
    put("th.pdf", attached.join("attachment_1.pdf"));
    put("en.pdf", attached.join("attachment_2.pdf"));
    std::fs::write(attached.join("attachment_3.jpg"), "a photo").unwrap();
    std::fs::write(attached.join("page_4.pdf"), "not attached").unwrap();
    let path = "/sdcard/Download/Operit/cleanOnExit/attachment_2.pdf";
    let v = engine.tool("upload", json!({"path": "Soil report.pdf"}));
    let sum = sha256_hex(&std::fs::read(report("en.pdf")).unwrap());
    assert_eq!(v["blob"], sum.as_str(), "{v}");
    assert_eq!(v["note"], say("took").replace("{path}", path));
    // One of the user is taken by its name, and by its whole path without a word.
    put("en.pdf", tablet.borrow().file("/sdcard/Download/en.pdf"));
    for name in ["en.pdf", "file:///sdcard/Download/en.pdf"] {
        let v = engine.tool("upload", json!({"path": name}));
        assert!(v["note"]
            .as_str()
            .unwrap()
            .contains("/sdcard/Download/en.pdf"));
    }
    let v = engine.tool("upload", json!({"path": path}));
    assert!(v.get("note").is_none(), "{v}");

    // Its model is too busy at first: it is asked again after a while, and less at a time.
    let blob = json!({"project": "dom", "blob": v["blob"]});
    let refuses = vec!["HTTP 429: too many requests", "timeout"];
    tablet.borrow_mut().model.refuses = refuses;
    let v = engine.done("geology_read", blob.clone());
    let whole = std::fs::read_to_string(report("en.draft.json")).unwrap();
    let whole: Value = serde_json::from_str(&whole).unwrap();
    for part in ["summary", "discrepancies"] {
        assert_eq!(v["result"][part], whole[part], "{part}");
    }
    let of = |t: &Tablet, name: &str| -> Vec<Value> {
        let all = t.asked.iter().filter(|(n, _)| n == name);
        all.map(|(_, given)| given.clone()).collect()
    };
    {
        let t = tablet.borrow();
        let asked = of(&t, "model");
        assert_eq!(
            asked.len(),
            2 + v["result"]["requests"].as_u64().unwrap() as usize
        );
        let talks =
            json!({"functionType": "CHAT", "enableThinking": false, "recordTokenUsage": true});
        for call in &asked {
            for (name, is) in talks.as_object().unwrap() {
                assert_eq!(&call[0][name], is);
            }
        }
        // Between two of its answers it is waited as long as it needs, and the questions go out
        // one after another: some models are asked no more than once a second.
        let sleeps = of(&t, "sleep");
        let sleeps = sleeps.iter().map(|p| p[0].as_i64().unwrap());
        let (pauses, turns): (Vec<i64>, Vec<i64>) = sleeps.partition(|ms| *ms >= 10_000);
        // The two refusals are for one question, or for two that came at the same time.
        let either = [[10_000, 40_000], [10_000, 10_000]];
        assert!(either.iter().any(|p| pauses == p), "{pauses:?}");
        assert!(!turns.is_empty() && turns.iter().all(|ms| (1..=9_600).contains(ms)));
        let urls: Vec<String> = of(&t, "http")
            .iter()
            .map(|h| h[0]["url"].as_str().unwrap().to_string())
            .collect();
        let lends = "geology_read?wait=50&lends=talk-1%20%2B%20eyes-7b&take=3&sees=1&tokens=4096";
        assert!(urls.iter().any(|u| u.ends_with(lends)), "{urls:#?}");
        // Fewer at a time than the three it began with: one, or two once another is answered.
        let fewer = |u: &String| u.contains("&take=1&have=") || u.contains("&take=2&have=");
        assert!(urls.iter().any(fewer), "{urls:#?}");
        // Nothing of its settings but what is needed goes anywhere.
        let log = std::fs::read_to_string(t.home("projects/dom/llm.jsonl")).unwrap();
        assert!(log.contains("talk-1 + eyes-7b") && !log.contains("sk-"));
    }
    // A second time it is there already.
    let before = tablet.borrow().times("model");
    engine.done("geology_read", blob);
    assert_eq!(tablet.borrow().times("model"), before);

    // A page without text is looked at by the model chosen for pictures.
    tablet.borrow_mut().model.knows = ByHeart::of("scan");
    let v = engine.tool("upload", {
        put(
            "scan.pdf",
            tablet.borrow().file("/sdcard/Download/scan.pdf"),
        );
        json!({"path": "/sdcard/Download/scan.pdf"})
    });
    let scan = json!({"project": "dom", "blob": v["blob"]});
    let v = engine.done("geology_read", scan);
    assert_eq!(v["result"]["scans"], json!([1]));
    {
        let t = tablet.borrow();
        let last = of(&t, "model").pop().unwrap();
        assert_eq!(last[0]["functionType"], "IMAGE_RECOGNITION");
        let words = last[0]["turns"][1]["content"].as_str().unwrap().to_string();
        assert!(
            words.ends_with("<link type=\"image\" id=\"p1\"></link>"),
            "{words}"
        );
        assert_eq!((t.times("write"), t.times("delete")), (2, 2));
    }

    // One that does not answer at all is soon left alone, and the user hears why.
    engine.done("project_new", json!({"project": "two", "title": "t"}));
    tablet.borrow_mut().model.refuses = vec!["HTTP 401: no such key"; 20];
    let before = tablet.borrow().times("model");
    let v = engine.tool("upload", json!({"path": "/sdcard/Download/en.pdf"}));
    let e = engine.refused("geology_read", json!({"project": "two", "blob": v["blob"]}));
    assert!(
        e.contains("llm-unavailable") && e.contains("no such key"),
        "{e}"
    );
    assert!(tablet.borrow().times("model") - before <= 3);
}

/// A model that thinks before it writes may think until its limit. With the depth its user has
/// chosen it may think less, so it is asked that way from then on; when that is no help either,
/// the user hears what limit it needs, and with his consent the package sets it.
fn a_model_without_room_gets_more() {
    let tablet = Tablet::new(unpacked());
    tablet.borrow_mut().env.remove("SIKKATU_LLM");
    let engine = Engine::new(&tablet);
    let asked = |from: usize| -> Vec<bool> {
        let t = tablet.borrow();
        let all = t.asked[from..].iter().filter(|(n, _)| n == "model");
        all.map(|(_, given)| given[0]["enableThinking"] == true)
            .collect()
    };
    let so_far = || tablet.borrow().asked.len();
    let read = |project: &str| {
        engine.done("project_new", json!({"project": project, "title": "t"}));
        std::fs::copy(
            report("en.pdf"),
            tablet.borrow().file("/sdcard/Download/en.pdf"),
        )
        .unwrap();
        let v = engine.tool("upload", json!({"path": "/sdcard/Download/en.pdf"}));
        json!({"project": project, "blob": v["blob"]})
    };

    // Left to itself it thinks too long, and as its user has it, it does not.
    tablet.borrow_mut().model.thinks = [9000, 500];
    let given = read("as-chosen");
    let from = so_far();
    let v = engine.done("geology_read", given);
    let whole = std::fs::read_to_string(report("en.draft.json")).unwrap();
    let whole: Value = serde_json::from_str(&whole).unwrap();
    assert_eq!(v["result"]["discrepancies"], whole["discrepancies"]);
    let ways = asked(from);
    assert_eq!(ways[ways.len() - 1..], [true]);
    // No question is asked more than twice, and once it is known none is.
    let needed = v["result"]["requests"].as_u64().unwrap() as usize;
    assert_eq!(ways.iter().filter(|w| **w).count(), needed);
    assert!(ways.len() < 2 * needed, "{ways:?}");

    // It thinks too long either way.
    tablet.borrow_mut().model.thinks = [9000, 9000];
    let given = read("without-room");
    let from = so_far();
    let e = engine.refused("geology_read", given.clone());
    let e: Value = serde_json::from_str(&e).unwrap();
    assert_eq!(e["error"]["data"]["reason"], "llm-no-room", "{e}");
    assert_eq!(e["note"], say("no_room").replace("{tokens}", "32000"));
    let words = e["error"]["message"].as_str().unwrap();
    assert!(words.contains("4096") && words.contains("32000"), "{words}");
    // Nobody waits for the rest: each question has been asked once, both ways.
    assert_eq!(asked(from).len(), 2 * needed);
    // The user agrees.
    let v = engine.done("more_room", json!({}));
    let limit = |was: u64, now: u64| json!([{"model": "talk-1", "was": was, "now": now}]);
    assert_eq!(v["limits"], limit(4096, 32_000));
    let v = engine.done("geology_read", given);
    assert_eq!(v["result"]["discrepancies"], whole["discrepancies"]);
    // What has room enough is left as it is; the old limit comes back when it is asked for.
    assert_eq!(engine.done("more_room", json!({}))["limits"], json!([]));
    let v = engine.done("more_room", json!({"tokens": "4096"}));
    assert_eq!(v["limits"], limit(32_000, 4096));
    assert_eq!(tablet.borrow().times("set"), 2);
}

/// The user wants equipment, and nobody here has its data: the package finds the document of the
/// maker on the internet, brings it to the server, and the model of the user reads it. What it has
/// read waits for the user on the screen.
fn a_document_of_a_maker_is_found_and_read() {
    let tablet = Tablet::new(unpacked());
    tablet.borrow_mut().env.remove("SIKKATU_LLM");
    let engine = Engine::new(&tablet);
    engine.done("project_new", json!({"project": "dom", "title": "t"}));
    let own = xtask::workspace_root().join("tests/vendor/vi01");
    let pdf = "https://nordvik.example/docs/HR-T%20data%20book.pdf";
    let results = "<html><a class=\"logo\" href=\"/html/\"><img></a>\
        <h2><a rel=\"nofollow\" href=\"//duckduckgo.com/l/?uddg=https%3A%2F%2Fnordvik.example%2Fhr%2Dt&amp;rut=1\">HR-T <b>series</b></a></h2>\
        <h2><a href=\"//duckduckgo.com/l/?uddg=https%3A%2F%2Fnordvik.example%2Fdocs%2FHR%2DT%2520data%2520book.pdf&amp;rut=2\">HR-T &amp; HM\n data book</a></h2>\
        <a href=\"//duckduckgo.com/l/?uddg=https%3A%2F%2Fnordvik.example%2Fdocs%2FHR%2DT%2520data%2520book.pdf&amp;rut=2\">nordvik.example/docs/HR-T data book.pdf</a>\
        <a href=\"//duckduckgo.com/l/?uddg=https%3A%2F%2Fnordvik.example%2Fdocs%2FHR%2DT%2520data%2520book.pdf&amp;rut=2\">Capacities, sizes and pipes of the outdoor units of the series HR-T</a></html>";
    {
        let mut t = tablet.borrow_mut();
        let page = |words: &str| format!("https://html.duckduckgo.com/html/?q={words}");
        t.internet = BTreeMap::from([
            (page("NORDVIK%20HR-T%20%26%20HM"), results.into()),
            (page("odd"), "<html>Are you a robot?</html>".into()),
            (format!("browser {}", page("odd")), Vec::new()),
            (pdf.to_string(), std::fs::read(own.join("doc.pdf")).unwrap()),
            (
                "https://nordvik.example/hr-t".to_string(),
                "<html>Our series</html>".into(),
            ),
        ]);
        let recorded = std::fs::read_to_string(own.join("ingest.replay.json")).unwrap();
        let recorded: Vec<Value> = serde_json::from_str(&recorded).unwrap();
        let one = |r: &Value| {
            let of = |v: &Value| v.as_str().unwrap().to_string();
            (
                of(&r["request"]["messages"][0]["content"]),
                of(&r["response"]["text"]),
            )
        };
        t.model.told = recorded.iter().map(one).collect();
    }
    // A file comes before a page, whatever their order, and each once.
    let v = engine.done("search", json!({"query": "NORDVIK HR-T & HM"}));
    assert_eq!(v["note"], say("found"));
    let about = "Capacities, sizes and pipes of the outdoor units of the series HR-T";
    let links = json!([
        {"url": pdf, "title": "HR-T & HM data book", "pdf": true, "about": about},
        {"url": "https://nordvik.example/hr-t", "title": "HR-T series", "pdf": false},
    ]);
    assert_eq!(v["links"], links);
    // Where a plain request gets nothing a browser looks, and without any answer it is said why.
    let v = engine.done("search", json!({"query": "odd"}));
    assert_eq!(v["links"][0]["url"], "https://nordvik.example/hr-t", "{v}");
    assert_eq!(v["links"].as_array().unwrap().len(), 1);
    let e = engine.refused("search", json!({"query": "nothing"}));
    assert_eq!(
        e,
        say("no_search").replace("{why}", "Unable to resolve host")
    );

    for (url, word) in [
        ("https://nordvik.example/hr-t", "no_pdf"),
        ("https://nordvik.example/gone.pdf", "no_download"),
        ("http://192.168.1.1/a.pdf", "no_page"),
        ("http://localhost:8790/a.pdf", "no_page"),
        ("file:///sdcard/a.pdf", "no_page"),
    ] {
        let e = engine.refused("fetch", json!({"url": url}));
        let words = say(word)
            .replace("{url}", url)
            .replace("{why}", "Unable to resolve host");
        assert_eq!(e, words);
    }
    let v = engine.done("fetch", json!({"url": pdf}));
    assert_eq!(v["file"], "HR-T_data_book.pdf");
    let kept = std::fs::read_dir(tablet.borrow().file("/sdcard/Download/Operit/cleanOnExit"));
    assert_eq!(kept.unwrap().count(), 0, "nothing is left on the tablet");

    let given =
        json!({"project": "dom", "blob": v["blob"], "file": v["file"], "kind": "vrf-outdoor"});
    let v = engine.done("vendor_ingest", given);
    assert_eq!(v["result"]["pack"], "nordvik-hr-t-vrf-outdoor", "{v}");
    assert_eq!(
        (&v["result"]["status"], &v["result"]["review"]["open"]),
        (&json!("draft"), &json!(0))
    );
    let expected = std::fs::read_to_string(own.join("expected.pack.json")).unwrap();
    let expected: Value = serde_json::from_str(&expected).unwrap();
    let pack = tablet
        .borrow()
        .home("projects/dom/inputs/vendor/nordvik-hr-t-vrf-outdoor/pack.json");
    let pack: Value = serde_json::from_str(&std::fs::read_to_string(pack).unwrap()).unwrap();
    for part in ["items", "combinations", "length", "space"] {
        assert_eq!(pack[part], expected[part], "{part}");
    }
    // The model has read it and cannot say that it is right: no tool does that.
    let all: Vec<String> = PACKAGES.iter().map(|p| script(p, true, "1.0.0")).collect();
    assert!(all
        .iter()
        .all(|s| !s.contains("exports.vendor_confirm") && !s.contains("exports.vendor_set")));
}

/// The climate comes in one call: the list of the stations of that part of the world, the next one
/// where the first has none near, the file of the nearest station. Then the house has its loads,
/// told in the words of the user.
fn the_climate_of_the_plot_is_brought() {
    let tablet = Tablet::new(unpacked());
    let engine = Engine::new(&tablet);
    engine.done("project_new", json!({"project": "dom", "title": "t"}));
    let own = xtask::workspace_root().join("tests/mep/loads");
    let site = "https://climate.onebuilding.org";
    let station = |name: &str, lat: f64, lon: f64, of: &str| {
        format!(
            "<Placemark><name>{name}</name><description><![CDATA[Design conditions {of}<br>\
             URL {site}/W/{name}_TMYx.zip<br>]]></description>\
             <Point><coordinates>{lon},{lat},5</coordinates></Point></Placemark>"
        )
    };
    let list = |all: &[String]| format!("<kml>{}</kml>", all.concat()).into_bytes();
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let plain = zip::write::SimpleFileOptions::default();
    zip.start_file("Coast_TMYx.ddy", plain).unwrap();
    let ddy = std::fs::read(own.join("coast.ddy")).unwrap();
    std::io::Write::write_all(&mut zip, &ddy).unwrap();
    let zip = zip.finish().unwrap().into_inner();
    let at = |region: &str| format!("{site}/sources/{region}_TMYx_EPW_Processing_locations.kml");
    let books = "from ASHRAE";
    // The nearest of all has days of design of its one year only: it is passed by.
    let asia = [
        station("FAR_Hill", 9.8, 98.6, books),
        station("OWN_Year", 8.0, 98.31, "from weather file"),
    ];
    let islands = [
        station("ISL_Coast", 8.1, 98.3, books),
        station("ISL_Other", 7.6, 98.9, books),
    ];
    tablet.borrow_mut().internet = BTreeMap::from([
        (at("Region2_Asia"), list(&asia)),
        (at("Region5_Southwest_Pacific"), list(&islands)),
        (format!("{site}/W/ISL_Coast_TMYx.zip"), zip.clone()),
        (format!("{site}/W/ISL_Other_TMYx.zip"), zip),
        (format!("{site}/W/FAR_Hill_TMYx.zip"), b"<html>".to_vec()),
    ]);

    // Nobody knows where the plot is, and nothing is fetched.
    let e = engine.refused("climate", json!({"project": "dom"}));
    let e: Value = serde_json::from_str(&e).unwrap();
    assert_eq!(e["error"]["data"]["reason"], "climate-no-plot");

    let given = json!({"project": "dom", "lat": "8.0", "lon": 98.3});
    let v = engine.done("climate", given.clone());
    assert_eq!(
        (&v["ok"], &v["result"]["station"]),
        (&json!(true), &json!("Coast")),
        "{v}"
    );
    assert_eq!(v["result"]["km"], 11.1);
    let names: Vec<&str> = v["stations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["ISL_Coast", "ISL_Other", "FAR_Hill"]);
    let kept = std::fs::read_dir(tablet.borrow().file("/sdcard/Download/Operit/cleanOnExit"));
    assert_eq!(kept.unwrap().count(), 0, "nothing is left on the tablet");
    // The file of the station stays with the house, the lists do not.
    let blobs = tablet.borrow().home("projects/dom/inputs/blobs");
    assert_eq!(std::fs::read_dir(blobs).unwrap().count(), 1);
    let file = tablet
        .borrow()
        .home("projects/dom/inputs/local/climate.json");
    assert!(std::fs::read_to_string(&file)
        .unwrap()
        .contains("ISL_Coast_TMYx.zip"));

    // Another station by its address, one that is none, and one of the network of the house.
    let mut other = given.clone();
    other["url"] = v["stations"][1]["url"].clone();
    engine.done("climate", other.clone());
    assert!(std::fs::read_to_string(&file)
        .unwrap()
        .contains("ISL_Other_TMYx.zip"));
    other["url"] = v["stations"][2]["url"].clone();
    let e: Value = serde_json::from_str(&engine.refused("climate", other.clone())).unwrap();
    assert_eq!(e["error"]["data"]["reason"], "climate-not-one");
    other["url"] = json!("http://192.168.1.1/a.zip");
    assert_eq!(
        engine.refused("climate", other),
        say("no_page").replace("{url}", "http://192.168.1.1/a.zip")
    );

    // A house that somebody has put there has its loads, and what is told of them is his.
    let home = tablet.borrow().home("projects/dom/project.json");
    std::fs::copy(own.join("ld02/project.json"), home).unwrap();
    let v = engine.done("mep_loads", json!({"project": "dom"}));
    let whole = say("as_it_is").replace("{name}", "told");
    assert_eq!(v["note"], whole.as_str());
    assert!(
        v["result"]["told"].as_str().unwrap().lines().count() > 5,
        "{v}"
    );
    let expected = std::fs::read_to_string(own.join("ld02/loads.json")).unwrap();
    let expected: Value = serde_json::from_str(&expected).unwrap();
    assert_eq!(
        v["result"]["house"]["total_w"],
        expected["house"]["total_w"]
    );
    // Its air conditioners are chosen in a house that stands, and this one is a box (PR 8.5).
    let e = engine.refused("vrf_select", json!({"project": "dom"}));
    let e: Value = serde_json::from_str(&e).unwrap();
    assert_eq!(e["error"]["code"], "checks-blocked", "{e}");
    // That is how to do it: the skill is a tool of the other package.
    let v = engine.done("skill", json!({"name": "design-vrf"}));
    assert!(v.to_string().contains("vrf.select"), "{v}");
}

/// A package with a newer program ends the server of the old one and starts its own.
fn another_program_gives_way() {
    let tablet = Tablet::new(unpacked());
    let run = |engine: &Engine| {
        engine.done("project_list", json!({}));
        let t = tablet.borrow();
        let url = format!("{}/health", t.env["SIKKATU_URL"]);
        let (_, body) = request("GET", &json!({"url": url}), None).unwrap();
        serde_json::from_slice::<Value>(&body).unwrap()["run"].clone()
    };
    let one = run(&Engine::new(&tablet));
    assert_eq!(run(&Engine::new(&tablet)), one);
    // A newer package with the same tools: its program takes the place of the old one.
    tablet.borrow_mut().files = newer();
    let two = run(&Engine::new(&tablet));
    assert_ne!(two, one);
    assert_eq!(run(&Engine::new(&tablet)), two);
    let bytes = std::fs::read(tablet.borrow().home("bin/sikkatu")).unwrap();
    assert!(bytes.ends_with(b"# a newer one\n"));
}

/// The screen starts the server and shows its page beside the conversation; what the page asks
/// for is done. A house in an answer is the same page, of the house in the tag.
fn the_screens_show_and_speak() {
    let tablet = Tablet::new(unpacked());
    let engine = Engine::new(&tablet);
    let v = engine.run(
        "const s = globalThis.house = screen('house.ui.js');
         const before = s.find('Text').text;
         await s.shown();
         return {
           before,
           chat: Boolean(s.find('AiChat')),
           open: s.find('AdaptiveSidePanel').open,
           url: s.find('WebView').url,
           ways: s.ways(),
         };",
    );
    assert_eq!(v["before"], say("starting"));
    assert_eq!((&v["chat"], &v["open"]), (&json!(true), &json!(true)));
    let url = v["url"].as_str().unwrap().to_string();
    let base = tablet.borrow().env["SIKKATU_URL"].clone();
    let (page, given) = url.split_once('#').unwrap();
    assert_eq!(page, format!("{base}/view"));
    let key = given
        .strip_prefix("k=")
        .unwrap()
        .strip_suffix("&l=ru")
        .unwrap();
    let ways = json!(["cad", "close", "open", "paste", "renew", "save", "say", "share"]);
    assert_eq!(v["ways"], ways);
    let headers = json!({"Authorization": format!("Bearer {key}")});
    let asked = json!({"url": format!("{base}/view/house"), "headers": headers});
    assert_eq!(request("GET", &asked, None).unwrap().0, 200);

    engine.run("return house.page('say', 'Dalshe');");
    let said = tablet
        .borrow()
        .asked
        .iter()
        .rfind(|(n, _)| n == "chat")
        .cloned();
    let (_, said) = said.unwrap();
    assert_eq!(
        (&said[0], &said[4]["runtime"]),
        (&json!("Dalshe"), &json!("main"))
    );
    let v = engine.run("return house.page('renew');");
    assert_eq!(v, json!({"key": key}));
    // The server was started again: the page gets its new key.
    tablet.borrow().stop();
    let v = engine.run("return house.page('renew');");
    let new = v["key"].as_str().unwrap();
    assert!(new.len() == key.len() && new != key);
    let e = engine.run("return house.page('save', 'dom', '').catch((e) => e.message);");
    assert_eq!(e, say("no_files").replace("{project}", "dom"));
    let v = engine.run("house.page('close'); return house.find('AdaptiveSidePanel').open;");
    assert_eq!(v, false);
    let v = engine
        .run("await house.find('Button').onClick(); return house.find('AdaptiveSidePanel').open;");
    assert_eq!(v, true);

    // The page did not come: the screen says why, and a button tries again. What only the page
    // missed is its own matter.
    let v = engine.run(
        "const gone = {errorCode: -6, description: 'refused', url: ''};
         house.find('WebView').onReceivedError({...gone, isMainFrame: false});
         const still = Boolean(house.find('WebView'));
         house.find('WebView').onReceivedError(gone);
         const said = house.find('Text').text;
         await house.find('Button').onClick();
         return [still, said, house.find('WebView').url];",
    );
    assert_eq!(v[0], true);
    assert_eq!(v[1], say("no_answer").replace("{why}", "refused"));
    assert!(v[2].as_str().unwrap().starts_with(page), "{v}");

    // The window was made anew: the screen begins from nothing, and nobody tells it to.
    let v = Engine::new(&tablet).run(
        "const s = screen('house.ui.js', {back: true});
         await s.shown();
         return s.find('WebView').url;",
    );
    assert!(v.as_str().unwrap().starts_with(page), "{v}");

    // What Operit is told of when it takes the package up, and the tag in an answer.
    engine.run("load('main.js').registerToolPkg();");
    let registered = |name: &str| {
        let t = tablet.borrow();
        let one = t.asked.iter().find(|(n, _)| n == name).unwrap();
        one.1[0].clone()
    };
    // Operit ends the scripts of a plugin that is replaced or switched off, and leaves them to a
    // screen it keeps: that would hear nothing any more, as often as it is opened.
    assert_eq!(registered("route")["keepAlive"], false);
    let route = registered("route")["route"].clone();
    assert_eq!(registered("entry")["route"], route);
    assert_eq!(registered("tag")["tag"], "sikkatu");
    let hook = |text: &str| {
        engine.run(&format!(
            "return load('main.js').onHouse({{eventPayload: {{xmlContent: {}}}}});",
            json!(text)
        ))
    };
    assert_eq!(hook("<sikkatu project=\"d"), json!({"handled": false}));
    let v = hook("<sikkatu project=\"d &amp; &quot;m&quot;\"></sikkatu>");
    let state = v["composeDsl"]["state"].clone();
    assert_eq!(state, json!({"project": "d & \"m\"", "look": ""}));
    let v = hook("<sikkatu project=\"dom\" look=\"used\"></sikkatu>");
    let looked = json!({"project": "dom", "look": "used"});
    assert_eq!(v["composeDsl"]["state"], looked);
    let v = hook("<sikkatu project=\"dom\" look=\"R-03\"></sikkatu>");
    assert_eq!(v["composeDsl"]["state"]["look"], "R-03");
    let v = Engine::new(&tablet).run(&format!(
        "const s = screen('card.ui.js', {{state: {looked}, card: true}});
         await s.shown();
         return s.find('WebView').url;"
    ));
    let url = v.as_str().unwrap();
    assert!(url.ends_with("&p=dom&c=1&h=console&look=used"), "{url}");
    // The rest of the answer comes while the card still looks for the server.
    tablet.borrow().stop();
    let card = Engine::new(&tablet);
    let v = card.run(&format!(
        "const first = screen('card.ui.js', {{state: {state}, card: true}});
         const began = first.shown();
         const s = globalThis.card = first.written();
         await Promise.all([began, s.shown()]);
         return [s.find('WebView').url, s.ways()];"
    ));
    let url = v[0].as_str().unwrap();
    assert!(url.ends_with("&p=d%20%26%20%22m%22&c=1&h=console"), "{url}");
    // Its page has no other way than its console.
    assert_eq!(v[1], json!([]));
    let line = |what: Value| json!(format!("sikkatu:{what}"));
    let (words, open) = (line(json!(["say", "Beru \"2\""])), line(json!(["show"])));
    card.run(&format!(
        "for (const line of ['sikkatu', {words}, {open}]) await card.console(line);"
    ));
    let t = tablet.borrow();
    let said = t.asked.iter().rfind(|(n, _)| n == "chat").unwrap();
    assert_eq!(said.1[0], "Beru \"2\"");
    drop(t);
    assert_eq!(registered("navigate"), route);
    // A server that was started again has another key, and the page gets it with its address.
    tablet.borrow().stop();
    let renew = line(json!(["renew"]));
    let v = card.run(&format!(
        "await card.console({renew}); return card.find('WebView').url;"
    ));
    let new = v.as_str().unwrap();
    assert!(new.starts_with(page) && new != url, "{new}");
}

/// A page that wants SikkatuCAD has it brought to the screen, or is told where to get it, and
/// gets what the user has copied there; a tool that shows a house waits until it is seen.
fn sikkatucad_comes_to_the_screen() {
    let tablet = Tablet::new(unpacked());
    let engine = Engine::new(&tablet);
    engine.run(
        "globalThis.house = screen('house.ui.js');
         await house.shown();
         return house.find('WebView').url;",
    );
    let started = || {
        let t = tablet.borrow();
        let last = t.asked.iter().rfind(|(n, _)| n == "start");
        last.map(|(_, given)| given.clone()).unwrap()
    };
    let v = engine.run("return house.page('cad');");
    assert_eq!(v["told"], say("no_cad"));
    assert!(started()[0]
        .as_str()
        .unwrap()
        .contains("github.com/sikkatu/SikkatuCAD"));
    tablet.borrow_mut().cad = Some(cad::Cad::start());
    assert_eq!(engine.run("return house.page('cad');"), json!({}));
    // In a task of its own, beside this one: the tablet is wide.
    assert_eq!(started(), json!([CAD, 0x1000_1000]));

    assert_eq!(
        engine.run("return house.page('paste');"),
        json!({"text": ""})
    );
    tablet.borrow_mut().copied = Some(cad::TOKEN.to_string());
    let v = engine.run("return house.page('paste');");
    assert_eq!(v["text"], cad::TOKEN);

    // The page links it, as `solid.js` does.
    let (base, port, home) = {
        let t = tablet.borrow();
        let port = t.cad.as_ref().unwrap().port;
        (t.env["SIKKATU_URL"].clone(), port, t.home("projects/dom"))
    };
    let url = engine.run("return house.find('WebView').url;");
    let key = url.as_str().unwrap().split_once("#k=").unwrap().1;
    let key = key.split('&').next().unwrap();
    let headers = json!({"Authorization": format!("Bearer {key}")});
    let asked = json!({"url": format!("{base}/cad"), "headers": headers});
    let body = json!({"token": v["text"], "port": port}).to_string();
    let (status, state) = request("PUT", &asked, Some(("", body.as_bytes()))).unwrap();
    let state: Value = serde_json::from_slice(&state).unwrap();
    assert_eq!((status, &state["ok"]), (200, &json!(true)), "{state}");

    std::fs::create_dir_all(&home).unwrap();
    let model = xtask::workspace_root().join("tests/fixtures/house-a/project.json");
    std::fs::copy(model, home.join("project.json")).unwrap();
    tablet.borrow().cad.as_ref().unwrap().state().seen = false;
    // Nothing is put over what the user looks at while the model works.
    tablet.borrow_mut().hidden = true;
    let v = engine.done("out_publish", json!({"project": "dom", "show": "house"}));
    assert_eq!(v["result"]["shown"], false, "{v}");
    assert!(!v["result"]["how"].as_str().unwrap().is_empty());
    tablet.borrow_mut().hidden = false;
    let v = engine.done("out_publish", json!({"project": "dom", "show": "house"}));
    assert_eq!(v["result"]["shown"], true, "{v}");
    assert!(v["result"].get("how").is_none(), "{v}");
    let shown = |t: &Tablet| t.cad.as_ref().unwrap().state().shown.clone();
    assert_eq!(
        shown(&tablet.borrow()).last().unwrap()["file"],
        "dom/model.ifc"
    );

    // It was closed: it is opened, and gets the house then.
    drop(tablet.borrow_mut().cad.take());
    tablet.borrow_mut().closed = Some(port);
    // Lists come as texts.
    let column = json!({"project": "dom", "show": "house", "ids": "[\"col-3\"]"});
    let v = engine.done("out_publish", column);
    assert_eq!(
        (&v["result"]["shown"], &v["result"]["findings"]),
        (&json!(true), &json!([]))
    );
    let shown = shown(&tablet.borrow());
    assert_eq!(shown.len(), 1);
    assert!(shown[0]["select"].is_string(), "{shown:?}");
}

/// The one file has no program with it: it says where it looked for it. The token goes to no
/// other machine.
fn the_file_alone_says_what_it_needs() {
    let alone = script(&PACKAGES[0], false, "1.0.0").into_bytes();
    let tablet = Tablet::new(BTreeMap::from([("sikkatu.js".to_string(), alone)]));
    let e = Engine::new(&tablet).refused("project_list", json!({}));
    let at = tablet.borrow().home("bin/sikkatu").display().to_string();
    assert_eq!(e, say("no_program").replace("{path}", &at));

    // Where it is said, it is taken from there.
    let own = tablet.borrow().dir.path().join("own");
    std::fs::write(&own, program()).unwrap();
    make_runnable(&own);
    let own = own.display().to_string();
    tablet.borrow_mut().env.insert("SIKKATU_BIN".into(), own);
    let engine = Engine::new(&tablet);
    engine.done("project_new", json!({"project": "dom", "title": "t"}));
    let asks = json!({"project": "dom", "variants": "3"});
    let e: Value = serde_json::from_str(&engine.refused("plan_generate", asks)).unwrap();
    assert_eq!(e["error"]["code"], "checks-blocked", "{e}");

    let asked = tablet.borrow().times("http");
    let far = "http://192.0.2.1:8790".to_string();
    tablet
        .borrow_mut()
        .env
        .insert("SIKKATU_URL".into(), far.clone());
    let e = Engine::new(&tablet).refused("project_list", json!({}));
    assert_eq!(e, say("address").replace("{url}", &far));
    assert_eq!(tablet.borrow().times("http"), asked);
}

fn make_runnable(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}
