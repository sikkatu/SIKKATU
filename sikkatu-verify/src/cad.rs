// SPDX-License-Identifier: AGPL-3.0-or-later
//! The second channel of the release check: the core of SikkatuCAD meshes the IFC file,
//! product by product, the way the app on the tablet will draw it. A build that carries the
//! core draws pictures of the model with it as well ([`draw`], PR 6.10), and puts drawings on
//! paper ([`print`]).
//!
//! [`CadView`] is all Sikkatu takes from SikkatuCAD for a check: `mesh_report` on a file.
//! Three ways reach the core:
//!
//! * [`CadTool`] runs the external `cadtool call FILE '{"op":"mesh_report",...}'`, which
//!   prints `data` without the envelope (exit 1 and the reason on stderr when it fails),
//!   within the limits of [`crate::run`] (PR 3.11: time, memory, files, output, a clean
//!   environment, the whole process group stopped);
//! * `CadLib` (cargo feature `cad-lib`) calls `cadbridge::api_global::call` in this
//!   process and reads `{"ok":…,"data":…}`, then closes every session; the calls go one at
//!   a time: a session that one of them closes may be the one another works with;
//! * [`CadRecorded`] answers with a recorded reply (`tests/cad/<name>.json`), for tests
//!   and CI without SikkatuCAD.
//!
//! The check [`MeshCheck`] (`mesh`, scope `export`) reads `totals.failed` and whether a
//! `verdict` came: either one is `ifc-mesh-failed`, and so is a core that could not be
//! asked. Without a release it is skipped with `no-release`; without a `CadView` with
//! `no-cad-view`, and then the answer says in `not_verified` that the geometry of the
//! IFC file was not checked by the core of SikkatuCAD.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use sikkatu_model::{Code, Issue, Project};

use crate::check::{Check, CheckCtx, CheckReport, Scope};
use crate::export::{MODEL_IFC, NO_RELEASE};
use crate::run::{find_program, run_limited, runnable, Limits, CADTOOL_LIMITS};

/// The id of the check.
pub const MESH: &str = "mesh";
/// Why `mesh` did not run: neither `cadtool` nor `cad-lib` is there.
pub const NO_CAD_VIEW: &str = "no-cad-view";
/// The request every view sends: failed products only, with the totals.
pub const MESH_REQUEST: &str = r#"{"op":"mesh_report","detail":"problems"}"#;
/// At most this many failed products are named in a finding.
const NAMED: usize = 5;

/// What Sikkatu takes from SikkatuCAD to check a release.
pub trait CadView: Send + Sync {
    /// How the core is reached: `tool`, `lib` or `recorded`.
    fn kind(&self) -> &'static str;
    /// `data` of `mesh_report` on the IFC file `file`, or why the core gave none.
    fn mesh_report(&self, file: &Path) -> Result<Value, String>;
}

/// The external `cadtool` of SikkatuCAD.
pub struct CadTool {
    program: PathBuf,
    limits: Limits,
}

impl CadTool {
    /// `cadtool` at `program`, as it is: [`CadTool::find`] says whether it runs. It runs
    /// within [`CADTOOL_LIMITS`].
    pub fn new(program: PathBuf) -> CadTool {
        CadTool {
            program,
            limits: CADTOOL_LIMITS,
        }
    }

    /// The same `cadtool` within other limits.
    pub fn with_limits(mut self, limits: Limits) -> CadTool {
        self.limits = limits;
        self
    }

    /// The program `name`, if there is one ([`find_program`]).
    pub fn find(name: &str, base: &Path) -> Option<PathBuf> {
        find_program(name, base)
    }
}

impl CadView for CadTool {
    fn kind(&self) -> &'static str {
        "tool"
    }

    fn mesh_report(&self, file: &Path) -> Result<Value, String> {
        if !runnable(&self.program) {
            return Err(format!(
                "cadtool: {} is not a program this process may run",
                self.program.display()
            ));
        }
        let args = [
            std::ffi::OsStr::new("call"),
            file.as_os_str(),
            std::ffi::OsStr::new(MESH_REQUEST),
        ];
        let out =
            run_limited(&self.program, &args, &self.limits).map_err(|e| format!("cadtool: {e}"))?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr);
            let last = err
                .lines()
                .rev()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("");
            let code = out
                .status
                .code()
                .map_or_else(|| "signal".to_string(), |c| c.to_string());
            return Err(format!("cadtool exit {code}: {}", last.trim()));
        }
        serde_json::from_slice(&out.stdout).map_err(|e| format!("cadtool: reply is not JSON: {e}"))
    }
}

/// The core of SikkatuCAD in this process (cargo feature `cad-lib`).
#[cfg(feature = "cad-lib")]
pub struct CadLib;

#[cfg(feature = "cad-lib")]
static CAD_LIB: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// `data` of the reply of the core to `request` on the model `file`.
#[cfg(feature = "cad-lib")]
fn asked(file: &Path, mut request: Value) -> Result<Value, String> {
    let path = std::path::absolute(file).map_err(|e| format!("cad-lib: {e}"))?;
    request["path"] = json!(path.to_string_lossy());
    let (_, body) = cadbridge::api_global::call(&request.to_string(), true);
    let mut v: Value =
        serde_json::from_str(&body).map_err(|e| format!("cad-lib: reply is not JSON: {e}"))?;
    if v["ok"] == Value::Bool(true) {
        Ok(v["data"].take())
    } else {
        let e = &v["error"];
        Err(format!(
            "cad-lib: {}: {}",
            e["code"].as_str().unwrap_or("?"),
            e["msg"].as_str().unwrap_or("?")
        ))
    }
}

#[cfg(feature = "cad-lib")]
impl CadView for CadLib {
    fn kind(&self) -> &'static str {
        "lib"
    }

    fn mesh_report(&self, file: &Path) -> Result<Value, String> {
        let request: Value = serde_json::from_str(MESH_REQUEST).expect("the request is JSON");
        let _one = CAD_LIB.lock().unwrap_or_else(|e| e.into_inner());
        let reply = asked(file, request);
        close_all();
        reply
    }
}

/// Every model the core has open takes memory.
#[cfg(feature = "cad-lib")]
fn close_all() {
    let _ = cadbridge::api_global::call(r#"{"op":"close_all"}"#, true);
}

/// A picture by the core of SikkatuCAD.
pub struct Drawn {
    pub png: Vec<u8>,
    /// What the core says of it: the camera, the legend, the elements.
    pub said: Value,
}

/// Has the core in this process draw the model `file` as `request` says, the operation `view`
/// of `docs/API.md` of SikkatuCAD. It keeps the model open: the next picture of the same file
/// takes a fraction of the time. A build without the core has none (`cad-lib`).
#[cfg(feature = "cad-lib")]
pub fn draw(file: &Path, mut request: Value) -> Result<Drawn, String> {
    request["op"] = "view".into();
    request["want"] = json!(["png"]);
    let path = std::path::absolute(file).map_err(|e| format!("cad-lib: {e}"))?;
    request["path"] = json!(path.to_string_lossy());
    let _one = CAD_LIB.lock().unwrap_or_else(|e| e.into_inner());
    // `[length, little endian][bytes]` for each part: the reply, then the picture.
    let mut left = cadbridge::api_global::call_bytes(&request.to_string(), true);
    let mut part = || -> Option<Vec<u8>> {
        let n = u32::from_le_bytes(left.get(..4)?.try_into().ok()?) as usize;
        let one = left.get(4..4 + n)?.to_vec();
        left.drain(..4 + n);
        Some(one)
    };
    match (part(), part()) {
        (Some(said), Some(png)) => Ok(Drawn {
            png,
            said: serde_json::from_slice(&said).unwrap_or_default(),
        }),
        // Why there is no picture is what the core answers in words to the same request.
        _ => Err(asked(file, request)
            .err()
            .unwrap_or_else(|| "cad-lib: no picture".to_string())),
    }
}

/// What the core in this process answers to `request` on the model `file` ([`draw`]).
#[cfg(feature = "cad-lib")]
pub fn ask(file: &Path, request: Value) -> Result<Value, String> {
    let _one = CAD_LIB.lock().unwrap_or_else(|e| e.into_inner());
    asked(file, request)
}

/// Has the core in this process write the drawing `file` as the PDF `to`, a page of the size
/// `paper` in millimetres on which everything is `scale` times as small as it is, black on white.
#[cfg(feature = "cad-lib")]
pub fn print(
    file: &Path,
    to: &Path,
    title: &str,
    paper: [f64; 2],
    scale: f64,
) -> Result<(), String> {
    let _one = CAD_LIB.lock().unwrap_or_else(|e| e.into_inner());
    let session = asked(file, json!({"op": "open"}))?["session"].take();
    let done = asked(
        to,
        json!({
            "op": "save_as_pdf",
            "session": session,
            "paper": paper,
            "scale": scale,
            // A sheet has a frame and a title block of its own. The core takes no margin of 0.
            "margin": 0.001,
            "strip": false,
            "colors": "black",
            "title": title,
        }),
    );
    let _ = asked(file, json!({"op": "close", "session": session}));
    done.map(|_| ())
}

/// Whether the core in this process has a font with the letter `letter`: it prints a `?` for one
/// it has not. Those of most alphabets are in it, those of Chinese are the device's
/// (`SIKKATU_FONT_DIRS` names more folders of fonts).
#[cfg(feature = "cad-lib")]
pub fn has_letter(letter: char) -> bool {
    cadbridge::font::has_letter(letter)
}

/// Lets go of the models that the core in this process keeps open ([`draw`]): their files are
/// gone.
pub fn let_go() {
    #[cfg(feature = "cad-lib")]
    {
        let _one = CAD_LIB.lock().unwrap_or_else(|e| e.into_inner());
        close_all();
    }
}

#[cfg(not(feature = "cad-lib"))]
pub fn draw(_: &Path, _: Value) -> Result<Drawn, String> {
    Err("this build has no cad-lib".to_string())
}

#[cfg(not(feature = "cad-lib"))]
pub fn ask(_: &Path, _: Value) -> Result<Value, String> {
    Err("this build has no cad-lib".to_string())
}

#[cfg(not(feature = "cad-lib"))]
pub fn print(_: &Path, _: &Path, _: &str, _: [f64; 2], _: f64) -> Result<(), String> {
    Err("this build has no cad-lib".to_string())
}

#[cfg(not(feature = "cad-lib"))]
pub fn has_letter(_: char) -> bool {
    false
}

/// Whether this build carries the core of SikkatuCAD (cargo feature `cad-lib`).
pub const LIB_BUILT: bool = cfg!(feature = "cad-lib");

/// The core in this process, when this build carries it.
pub fn cad_lib() -> Option<Box<dyn CadView>> {
    #[cfg(feature = "cad-lib")]
    {
        Some(Box::new(CadLib))
    }
    #[cfg(not(feature = "cad-lib"))]
    {
        None
    }
}

/// A recorded reply of `mesh_report`: what `cadtool call` printed, with the keys
/// `recorded` (`true` for a live record, `false` for one edited by hand) and `source`
/// beside it. The same reply answers every file.
pub struct CadRecorded {
    data: Value,
}

impl CadRecorded {
    pub fn new(data: Value) -> CadRecorded {
        CadRecorded { data }
    }

    /// The record in `path` (`tests/cad/<name>.json`).
    pub fn load(path: &Path) -> Result<CadRecorded, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let data: Value =
            serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        if !data["recorded"].is_boolean() || !data["totals"].is_object() {
            return Err(format!(
                "{}: a record has recorded and totals",
                path.display()
            ));
        }
        Ok(CadRecorded { data })
    }
}

impl CadView for CadRecorded {
    fn kind(&self) -> &'static str {
        "recorded"
    }

    fn mesh_report(&self, _file: &Path) -> Result<Value, String> {
        Ok(self.data.clone())
    }
}

/// The id of the element behind a failed product: its `GlobalId` in the model, else
/// its name in the file (the writer names every product by its id).
fn element_id(item: &Value, ids: &BTreeMap<String, String>) -> Option<String> {
    let guid = item["guid"].as_str().unwrap_or("");
    ids.get(guid)
        .cloned()
        .or_else(|| item["name"].as_str().map(str::to_string))
}

/// The finding of a reply of `mesh_report`: `ifc-mesh-failed` when a product failed or a
/// verdict came, `None` when the core built every product. `model` names the elements.
pub fn mesh_issue(report: &Value, view: &str, model: Option<&Project>) -> Option<Issue> {
    let totals = &report["totals"];
    let failed = totals["failed"].as_u64();
    let verdict = report["verdict"].as_str().filter(|v| !v.is_empty());
    let Some(failed) = failed else {
        return Some(cad_error_issue(view, "mesh_report without totals.failed"));
    };
    if failed == 0 && verdict.is_none() {
        return None;
    }
    let ids_of: BTreeMap<String, String> = model
        .map(|p| {
            sikkatu_ifc::planned(p)
                .into_iter()
                .filter_map(|x| x.id.map(|id| (x.guid, id)))
                .collect()
        })
        .unwrap_or_default();
    let items: Vec<&Value> = report["products"]
        .as_array()
        .map(|a| a.iter().filter(|x| x["status"] == "failed").collect())
        .unwrap_or_default();
    let mut ids: Vec<String> = items
        .iter()
        .filter_map(|x| element_id(x, &ids_of))
        .collect();
    ids.dedup();
    let mut parts = Vec::new();
    if failed > 0 {
        let products = totals["products"].as_u64().unwrap_or(0);
        let named: Vec<String> = items
            .iter()
            .take(NAMED)
            .map(|x| {
                let who = element_id(x, &ids_of)
                    .or_else(|| x["guid"].as_str().map(str::to_string))
                    .unwrap_or_default();
                format!("{who} ({})", x["reason"].as_str().unwrap_or("?"))
            })
            .collect();
        let more = items.len().saturating_sub(NAMED);
        let mut part = format!("failed {failed}/{products}");
        if !named.is_empty() {
            part.push_str(": ");
            part.push_str(&named.join(", "));
        }
        if more > 0 {
            part.push_str(&format!(", +{more}"));
        }
        parts.push(part);
    }
    if let Some(v) = verdict {
        parts.push(format!("verdict {v}"));
    }
    let failed_list: Vec<Value> = items
        .iter()
        .map(|x| {
            json!({
                "id": element_id(x, &ids_of),
                "guid": x["guid"],
                "class": x["class"],
                "reason": x["reason"],
            })
        })
        .collect();
    Some(
        Issue::new(Code::IfcMeshFailed, ids, &[("detail", parts.join("; "))])
            .with_data("view", json!(view))
            .with_data("reason", json!(if failed > 0 { "mesh" } else { "verdict" }))
            .with_data("totals", totals.clone())
            .with_data("verdict", json!(verdict))
            .with_data("failed", json!(failed_list)),
    )
}

/// The finding when the core could not be asked or gave no usable reply.
pub fn cad_error_issue(view: &str, message: &str) -> Issue {
    Issue::new(
        Code::IfcMeshFailed,
        Vec::new(),
        &[("detail", message.to_string())],
    )
    .with_data("view", json!(view))
    .with_data("reason", json!("cad-error"))
}

/// The findings of `view` on the IFC file `file`: none when the core built every
/// product. `model` names the elements in the findings.
pub fn mesh_findings(
    view: &dyn CadView,
    file: &Path,
    model: Option<&Project>,
) -> (Vec<Issue>, Option<Value>) {
    match view.mesh_report(file) {
        Ok(report) => (
            mesh_issue(&report, view.kind(), model)
                .into_iter()
                .collect(),
            Some(report),
        ),
        Err(e) => (vec![cad_error_issue(view.kind(), &e)], None),
    }
}

/// The check `mesh`: `mesh_report` of SikkatuCAD on `out/model.ifc`.
pub struct MeshCheck;

impl Check for MeshCheck {
    fn id(&self) -> &'static str {
        MESH
    }

    fn scope(&self) -> Scope {
        Scope::Export
    }

    fn codes(&self) -> Vec<Code> {
        vec![Code::IfcMeshFailed]
    }

    fn skip(&self, ctx: &CheckCtx) -> Option<&'static str> {
        if !ctx.release.is_some_and(|d| d.join(MODEL_IFC).is_file()) {
            return Some(NO_RELEASE);
        }
        if ctx.cad.is_none() {
            return Some(NO_CAD_VIEW);
        }
        None
    }

    fn run(&self, ctx: &CheckCtx) -> CheckReport {
        let dir = ctx.release.expect("skip() leaves no release out");
        let view = ctx.cad.expect("skip() leaves no view out");
        let (issues, report) = mesh_findings(view, &dir.join(MODEL_IFC), Some(ctx.model));
        let mut stats = BTreeMap::new();
        if let Some(r) = report {
            for key in ["products", "failed", "triangles"] {
                if let Some(n) = r["totals"][key].as_u64() {
                    stats.insert(format!("mesh_{key}"), n as f64);
                }
            }
        }
        CheckReport {
            check: MESH,
            scope: Scope::Export,
            model_hash: ctx.model.model_hash().ok(),
            issues,
            stats,
        }
    }
}
