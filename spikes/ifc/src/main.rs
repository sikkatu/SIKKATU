// SPDX-License-Identifier: AGPL-3.0-or-later
//! `s-ifc-probe`: write the house variants, read them back, time
//! `mesh_report` of SikkatuCAD in process (`--features cad-lib`) or through an
//! external `cadtool`, and check the files in the running SikkatuCAD app
//! through its HTTP API.
//!
//! ```text
//! s-ifc-probe all [--out DIR]                 five variants into DIR (default out/), table on stdout
//! s-ifc-probe write --rebar R --body B --out FILE
//! s-ifc-probe check FILE                      read back, products per class
//! s-ifc-probe mesh-report FILE                in process (needs --features cad-lib)
//! s-ifc-probe tool-report FILE --cadtool PATH through `cadtool call FILE '{"op":"mesh_report",...}'`
//! s-ifc-probe app-check [--dir out] [--shots shots] [--url http://127.0.0.1:8765]
//!                                             the five files in the SikkatuCAD app; token in SIKKATU_CAD_TOKEN
//! ```
//!
//! Exit code 0 when everything matched, 1 when a check failed, 2 on bad usage.
use std::path::{Path, PathBuf};
use std::process::exit;
use std::time::Instant;

use s_ifc_probe::{build, census, file_name, read, write, Body, Rebar, VARIANTS};

mod app;

fn usage(msg: &str) -> ! {
    eprintln!("s-ifc-probe: {msg}");
    eprintln!("usage: s-ifc-probe all [--out DIR] | write --rebar full|main|none --body swept|mapped --out FILE");
    eprintln!("       | check FILE | mesh-report FILE | tool-report FILE --cadtool PATH");
    eprintln!("       | app-check [--dir out] [--shots shots] [--url http://127.0.0.1:8765]");
    exit(2);
}

fn flag(args: &[String], name: &str) -> Option<String> {
    let i = args.iter().position(|a| a == name)?;
    match args.get(i + 1) {
        Some(v) => Some(v.clone()),
        None => usage(&format!("{name} needs a value")),
    }
}

fn mib(bytes: usize) -> f64 {
    bytes as f64 / (1024.0 * 1024.0)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = match args.first().map(String::as_str) {
        Some("all") => all(&PathBuf::from(
            flag(&args, "--out").unwrap_or_else(|| "out".into()),
        )),
        Some("write") => {
            let rebar = flag(&args, "--rebar").and_then(|s| Rebar::parse(&s));
            let body = flag(&args, "--body").and_then(|s| Body::parse(&s));
            let out = flag(&args, "--out");
            match (rebar, body, out) {
                (Some(r), Some(b), Some(o)) => write_one(r, b, Path::new(&o)),
                _ => usage("write needs --rebar, --body and --out"),
            }
        }
        Some("check") => match args.get(1) {
            Some(f) => check(Path::new(f)),
            None => usage("check needs a file"),
        },
        Some("mesh-report") => match args.get(1) {
            Some(f) => mesh_report_lib(Path::new(f)),
            None => usage("mesh-report needs a file"),
        },
        Some("tool-report") => match (args.get(1), flag(&args, "--cadtool")) {
            (Some(f), Some(tool)) => mesh_report_tool(Path::new(f), &tool),
            _ => usage("tool-report needs a file and --cadtool PATH"),
        },
        Some("app-check") => {
            let dir = PathBuf::from(flag(&args, "--dir").unwrap_or_else(|| "out".into()));
            let shots = PathBuf::from(flag(&args, "--shots").unwrap_or_else(|| "shots".into()));
            let url = flag(&args, "--url").unwrap_or_else(|| "http://127.0.0.1:8765".into());
            match std::env::var("SIKKATU_CAD_TOKEN") {
                Ok(token) if !token.is_empty() => app::check(&url, &token, &dir, &shots),
                _ => usage("app-check needs the API token of SikkatuCAD in SIKKATU_CAD_TOKEN"),
            }
        }
        _ => usage("unknown command"),
    };
    exit(code);
}

fn write_one(rebar: Rebar, body: Body, out: &Path) -> i32 {
    let t = Instant::now();
    let house = build(rebar, body);
    let bytes = write(&house.model);
    let secs = t.elapsed().as_secs_f64();
    if let Err(e) = std::fs::write(out, &bytes) {
        eprintln!("s-ifc-probe: cannot write {}: {e}", out.display());
        return 1;
    }
    println!(
        "{}: {} bars, {} bar types, {:.2} MiB, built and written in {:.2} s",
        out.display(),
        house.bars,
        house.bar_types,
        mib(bytes.len()),
        secs
    );
    0
}

/// Write the five variants, read each back and compare with the model that
/// was written; print one Markdown table row per file.
fn all(dir: &Path) -> i32 {
    if let Err(e) = std::fs::create_dir_all(dir) {
        eprintln!("s-ifc-probe: cannot create {}: {e}", dir.display());
        return 1;
    }
    let mut failed = false;
    println!("| file | bars | bar types | size, MiB | build + write, s | read, s | products | read back equals written |");
    println!("| --- | --- | --- | --- | --- | --- | --- | --- |");
    for (rebar, body) in VARIANTS {
        let name = file_name(rebar, body);
        let t = Instant::now();
        let house = build(rebar, body);
        let bytes = write(&house.model);
        let write_s = t.elapsed().as_secs_f64();
        let path = dir.join(&name);
        if let Err(e) = std::fs::write(&path, &bytes) {
            eprintln!("s-ifc-probe: cannot write {}: {e}", path.display());
            return 1;
        }
        let t = Instant::now();
        let back = match read(&bytes) {
            Ok(m) => m,
            Err(e) => {
                eprintln!("s-ifc-probe: {name}: read back failed: {e}");
                failed = true;
                continue;
            }
        };
        let read_s = t.elapsed().as_secs_f64();
        let written = census(&house.model);
        let got = census(&back);
        let same = written == got && got.roots == got.guids.len();
        failed |= !same;
        let products: usize = got.products.values().sum();
        println!(
            "| `{name}` | {} | {} | {:.2} | {:.2} | {:.2} | {products} | {} |",
            house.bars,
            house.bar_types,
            mib(bytes.len()),
            write_s,
            read_s,
            if same { "yes" } else { "NO" }
        );
    }
    i32::from(failed)
}

fn check(path: &Path) -> i32 {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("s-ifc-probe: cannot read {}: {e}", path.display());
            return 1;
        }
    };
    let t = Instant::now();
    let model = match read(&bytes) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("s-ifc-probe: {}: {e}", path.display());
            return 1;
        }
    };
    let c = census(&model);
    println!(
        "{}: read in {:.2} s, {} entities",
        path.display(),
        t.elapsed().as_secs_f64(),
        model.len()
    );
    for (class, n) in &c.products {
        println!("  {class}: {n}");
    }
    let unique = c.roots == c.guids.len();
    println!("  GlobalId: {} roots, {} distinct", c.roots, c.guids.len());
    i32::from(!unique)
}

/// The `mesh_report` request both paths send.
const MESH_REPORT: &str = r#"{"op":"mesh_report","detail":"problems"}"#;

/// Print the totals of a `mesh_report` reply; `true` when nothing failed.
fn report_totals(label: &str, path: &Path, secs: f64, reply: &serde_json::Value) -> bool {
    let data = reply.get("data").unwrap_or(reply);
    let totals = &data["totals"];
    let failed = totals["failed"].as_u64();
    println!(
        "{label}: {}: {:.2} s, products {}, ok {}, empty {}, failed {}, triangles {}, mesh_ms {}, verdict {}",
        path.display(),
        secs,
        totals["products"],
        totals["ok"],
        totals["empty"],
        totals["failed"],
        totals["triangles"],
        data["mesh_ms"],
        data.get("verdict").map_or("none".to_string(), |v| v.to_string())
    );
    if let Some(reasons) = data.get("failures_by_reason").and_then(|r| r.as_object()) {
        for (reason, n) in reasons {
            println!("  failed: {reason}: {n}");
        }
    }
    failed == Some(0) && data.get("verdict").is_none()
}

/// `CadLib`: the library entry of SikkatuCAD, `cadbridge::api_global::call`, with
/// `"path"`; the reply is the envelope `{"ok":…,"data":…}`. The library keeps the
/// file in its session table, so `close_all` follows.
#[cfg(feature = "cad-lib")]
fn mesh_report_lib(path: &Path) -> i32 {
    let abs = match std::fs::canonicalize(path) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("s-ifc-probe: cannot read {}: {e}", path.display());
            return 1;
        }
    };
    let request =
        serde_json::json!({"op": "mesh_report", "path": abs, "detail": "problems"}).to_string();
    let t = Instant::now();
    let (status, body) = cadbridge::api_global::call(&request, true);
    let secs = t.elapsed().as_secs_f64();
    let _ = cadbridge::api_global::call(r#"{"op":"close_all"}"#, true);
    let reply: serde_json::Value = match serde_json::from_str(&body) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("s-ifc-probe: cadbridge answered no JSON ({status}): {e}");
            return 1;
        }
    };
    if status != 200 || reply["ok"] != true {
        eprintln!(
            "s-ifc-probe: mesh_report failed ({status}): {}",
            reply["error"]
        );
        return 1;
    }
    let ok = report_totals("cad-lib", path, secs, &reply);
    i32::from(!ok)
}

#[cfg(not(feature = "cad-lib"))]
fn mesh_report_lib(_path: &Path) -> i32 {
    eprintln!("s-ifc-probe: built without cadbridge; rebuild with --features cad-lib");
    2
}

fn mesh_report_tool(path: &Path, tool: &str) -> i32 {
    let t = Instant::now();
    let out = match std::process::Command::new(tool)
        .arg("call")
        .arg(path)
        .arg(MESH_REPORT)
        .output()
    {
        Ok(o) => o,
        Err(e) => {
            eprintln!("s-ifc-probe: cannot run {tool}: {e}");
            return 1;
        }
    };
    let secs = t.elapsed().as_secs_f64();
    if !out.status.success() {
        eprintln!(
            "s-ifc-probe: {tool} exited with {}: {}",
            out.status,
            String::from_utf8_lossy(&out.stderr)
        );
        return 1;
    }
    let reply: serde_json::Value = match serde_json::from_slice(&out.stdout) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("s-ifc-probe: {tool} did not print JSON: {e}");
            return 1;
        }
    };
    let ok = report_totals("cadtool", path, secs, &reply);
    i32::from(!ok)
}
