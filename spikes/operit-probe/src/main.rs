// SPDX-License-Identifier: AGPL-3.0-or-later
//! `probe`: the S-OPERIT probe. See `RESULT.md` for the run on the tablet.
use std::io::{BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use serde_json::{json, Value};

use s_operit_probe::journal::{call_entry, cli_actor, event, Journal};
use s_operit_probe::ops::{self, Channel};
use s_operit_probe::{cad, http, lock, mcp, report, texts, util};

const USAGE: &str = "\
probe [--log FILE] COMMAND
  call OP [--args JSON] [--project NAME] [--as-agent] [--via TEXT]
  mcp
  serve [--port 8790] [--token-file FILE]
  token new FILE
  lock DIR [--place NAME] [--fs TYPE]
  cad [--url http://127.0.0.1:8765] [--token-file FILE] [--folder sikkatu-probe]
      [--file PATH] [--health-only] [--minutes-after-close N]
  note JSON
  answer KEY VALUE...
  report [--arch NAME]
  version
probe.log: --log, else SIKKATU_PROBE_LOG, else $HOME/sikkatu-probe/probe.log";

/// Takes `--name value` out of `args`.
fn take(args: &mut Vec<String>, name: &str) -> Option<String> {
    let i = args.iter().position(|a| a == name)?;
    if i + 1 >= args.len() {
        args.remove(i);
        return None;
    }
    let v = args.remove(i + 1);
    args.remove(i);
    Some(v)
}

/// Takes a bare `--flag` out of `args`.
fn flag(args: &mut Vec<String>, name: &str) -> bool {
    match args.iter().position(|a| a == name) {
        Some(i) => {
            args.remove(i);
            true
        }
        None => false,
    }
}

fn usage() -> ExitCode {
    eprintln!("{USAGE}");
    ExitCode::from(2)
}

fn code(c: i32) -> ExitCode {
    ExitCode::from(u8::try_from(c).unwrap_or(70))
}

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let journal =
        Journal::new(take(&mut args, "--log").map_or_else(Journal::default_path, PathBuf::from));
    if args.is_empty() {
        return usage();
    }
    let cmd = args.remove(0);
    match cmd.as_str() {
        "call" => cmd_call(args, &journal),
        "mcp" => {
            let out = mcp::Out::new(Box::new(std::io::stdout()));
            code(mcp::serve(BufReader::new(std::io::stdin()), out, journal))
        }
        "serve" => cmd_serve(args, journal),
        "token" => match (args.first().map(String::as_str), args.get(1)) {
            (Some("new"), Some(path)) => match util::write_token(Path::new(path)) {
                Ok(_) => {
                    println!("token written to {path} (mode 0600)");
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("{e}");
                    ExitCode::from(1)
                }
            },
            _ => usage(),
        },
        "lock" => {
            let place = take(&mut args, "--place").unwrap_or_else(|| "?".into());
            let fs = take(&mut args, "--fs").unwrap_or_else(|| "?".into());
            let Some(dir) = args.first() else {
                return usage();
            };
            let mut r = lock::run(Path::new(dir));
            r["place"] = json!(place);
            r["fs"] = json!(fs);
            let _ = journal.append(event("lock", "cli", r.clone()));
            println!("{}", serde_json::to_string_pretty(&r).unwrap_or_default());
            if r["ok"] == true {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            }
        }
        "lock-worker" => {
            if args.len() != 3 {
                return usage();
            }
            let n = args[2].parse().unwrap_or(1);
            code(lock::worker(Path::new(&args[0]), &args[1], n))
        }
        "cad" => cmd_cad(args, &journal),
        "note" => {
            let text = args.join(" ");
            let note: Value = serde_json::from_str(&text).unwrap_or_else(|_| json!({"text": text}));
            match journal.append(event("note", "cli", json!({"note": note}))) {
                Ok(seq) => {
                    println!("{seq}");
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("{e}");
                    ExitCode::from(1)
                }
            }
        }
        "answer" => {
            if args.is_empty() {
                return usage();
            }
            let key = args.remove(0);
            let value = args.join(" ");
            let note = json!({"answer": key, "value": value});
            match journal.append(event("note", "cli", json!({"note": note}))) {
                Ok(_) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("{e}");
                    ExitCode::from(1)
                }
            }
        }
        "report" => {
            let arch = take(&mut args, "--arch").unwrap_or_else(|| std::env::consts::ARCH.into());
            print!("{}", report::render(&journal.read_all(), &arch));
            ExitCode::SUCCESS
        }
        "version" | "--version" | "-v" => {
            println!("probe {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        _ => usage(),
    }
}

fn cmd_call(mut args: Vec<String>, journal: &Journal) -> ExitCode {
    let t0 = Instant::now();
    let as_agent = flag(&mut args, "--as-agent");
    let via = take(&mut args, "--via");
    let project = take(&mut args, "--project");
    let raw_args = take(&mut args, "--args");
    let Some(op) = args.first().cloned() else {
        return usage();
    };
    let mut call = json!({"op": op});
    if let Some(p) = project {
        call["project"] = json!(p);
    }
    let reply = match raw_args.as_deref().map(serde_json::from_str::<Value>) {
        Some(Err(e)) => ops::err(
            &op,
            "bad-args",
            &texts::fill("/errors/args-json", &[("e", &e.to_string())]),
            json!({"path": "/args"}),
        ),
        other => {
            if let Some(Ok(a)) = other {
                call["args"] = a;
            }
            let never = AtomicBool::new(false);
            let mut progress = |done: u64, total: u64| {
                eprintln!(
                    "{}",
                    texts::fill(
                        "/progress",
                        &[("done", &done.to_string()), ("total", &total.to_string())]
                    )
                )
            };
            ops::run(&call, Channel::Cli, &never, &mut progress)
        }
    };
    let mut stdout = std::io::stdout().lock();
    if op == "big" && reply["ok"] == true {
        let bytes = reply["result"]["bytes"].as_u64().unwrap_or(0);
        let _ = stdout.write_all(ops::big_text(bytes).as_bytes());
    }
    let _ = writeln!(
        stdout,
        "{}",
        serde_json::to_string(&reply).unwrap_or_default()
    );
    let _ = stdout.flush();
    let exit = ops::exit_code(&reply);
    let (actor, mut facts) = cli_actor(as_agent);
    facts["exit"] = json!(exit);
    facts["via"] = json!(via);
    if let Some(a) = call.get("args") {
        facts["args"] = a.clone();
    }
    let _ = journal.append(call_entry(
        "cli",
        actor,
        &reply,
        t0.elapsed().as_millis(),
        facts,
    ));
    code(exit)
}

fn cmd_serve(mut args: Vec<String>, journal: Journal) -> ExitCode {
    let port: u16 = take(&mut args, "--port")
        .and_then(|p| p.parse().ok())
        .unwrap_or(8790);
    let token_file = take(&mut args, "--token-file")
        .map_or_else(|| journal.path.with_file_name("token"), PathBuf::from);
    let token = match util::read_token(&token_file) {
        Ok(t) => t,
        Err(e) => {
            eprintln!(
                "{e} (make one with: probe token new {})",
                token_file.display()
            );
            return ExitCode::from(1);
        }
    };
    let (listener, port) = match http::bind(port) {
        Ok(x) => x,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(1);
        }
    };
    eprintln!(
        "probe serve: http://127.0.0.1:{port}, log {}",
        journal.path.display()
    );
    http::serve(listener, http::Server::new(port, token, journal));
    ExitCode::from(1)
}

fn cmd_cad(mut args: Vec<String>, journal: &Journal) -> ExitCode {
    let url = take(&mut args, "--url").unwrap_or_else(|| "http://127.0.0.1:8765".into());
    let folder = take(&mut args, "--folder").unwrap_or_else(|| "sikkatu-probe".into());
    let file = take(&mut args, "--file").unwrap_or_else(|| "../dxf/out/probe.dxf".into());
    let minutes = take(&mut args, "--minutes-after-close");
    let health_only = flag(&mut args, "--health-only");
    // The app's own token: whatever the file holds, trimmed (the app makes it, not the probe).
    let token = match take(&mut args, "--token-file") {
        Some(f) => std::fs::read_to_string(&f)
            .ok()
            .map(|t| t.trim().to_string()),
        None => std::env::var("SIKKATU_CAD_TOKEN").ok(),
    }
    .filter(|t| !t.is_empty());
    let mut r = cad::run(&cad::Cad {
        url: &url,
        token: token.as_deref(),
        folder: &folder,
        file: Path::new(&file),
        health_only,
    });
    r["health_only"] = json!(health_only);
    if let Some(m) = minutes {
        r["minutes_after_close"] = json!(m.parse::<f64>().unwrap_or(0.0));
    }
    let _ = journal.append(event("cad", "cli", r.clone()));
    println!("{}", serde_json::to_string_pretty(&r).unwrap_or_default());
    if r["ok"] == true {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}
