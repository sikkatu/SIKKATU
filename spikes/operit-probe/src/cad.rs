// SPDX-License-Identifier: AGPL-3.0-or-later
//! `probe cad`: SikkatuCAD seen from Linux in Operit, through the HTTP-API of the app on
//! `127.0.0.1:8765` (the app's own token, `docs/API.md` of SikkatuCAD).
//!
//! `GET /health` without a token; then, unless `--health-only`, the file into the exchange
//! folder (`PUT /files/<folder>/<name>`), a `folder.json` so the Inbox lists the folder with a
//! title, and `GET /files?folder=<folder>`: the app must list the file with the same SHA-256.
use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::client::http;
use crate::texts;
use crate::util::{sha256_hex, utc_now};

pub struct Cad<'a> {
    pub url: &'a str,
    pub token: Option<&'a str>,
    pub folder: &'a str,
    pub file: &'a Path,
    pub health_only: bool,
}

/// `http://host:port` without the scheme and the path.
fn addr_of(url: &str) -> Result<String, String> {
    let rest = url
        .strip_prefix("http://")
        .ok_or_else(|| format!("{url}: only http:// is served on 127.0.0.1"))?;
    Ok(rest.split('/').next().unwrap_or(rest).to_string())
}

fn body_json(body: &[u8]) -> Value {
    serde_json::from_slice(body).unwrap_or_else(|_| json!(String::from_utf8_lossy(body)))
}

pub fn run(c: &Cad) -> Value {
    let started = Instant::now();
    let addr = match addr_of(c.url) {
        Ok(a) => a,
        Err(e) => return json!({"ok": false, "error": e}),
    };
    // SikkatuCAD accepts the bare host; the port stays in the address.
    let host = addr.split(':').next().unwrap_or("127.0.0.1").to_string();
    let t = Duration::from_secs(60);
    let mut out = json!({"url": c.url, "at": utc_now()});
    let health = http(&addr, &host, "GET", "/health", None, b"", t);
    let health_ok = match &health {
        Ok((200, b)) => {
            out["health"] = body_json(b);
            body_json(b).get("ok") == Some(&json!(true))
        }
        Ok((s, b)) => {
            out["health"] = json!({"status": s, "body": body_json(b)});
            false
        }
        Err(e) => {
            out["health"] = json!({"error": e});
            false
        }
    };
    if c.health_only || !health_ok {
        out["ok"] = json!(health_ok);
        out["ms"] = json!(started.elapsed().as_millis() as u64);
        return out;
    }
    let Some(token) = c.token else {
        out["ok"] = json!(false);
        out["error"] = json!("no token: --token-file or SIKKATU_CAD_TOKEN");
        return out;
    };
    let data = match std::fs::read(c.file) {
        Ok(d) => d,
        Err(e) => {
            out["ok"] = json!(false);
            out["error"] = json!(format!("{}: {e}", c.file.display()));
            return out;
        }
    };
    let name = c
        .file
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("probe.dxf");
    let sha = sha256_hex(&data);
    let put = http(
        &addr,
        &host,
        "PUT",
        &format!("/files/{}/{name}", c.folder),
        Some(token),
        &data,
        t,
    );
    out["put"] = match &put {
        Ok((s, b)) => json!({"status": s, "body": body_json(b)}),
        Err(e) => json!({"error": e}),
    };
    let meta = json!({"title": texts::t("/cad_title"), "source": "sikkatu",
                      "project": "s-operit", "published_at": utc_now()});
    let folder_json = http(
        &addr,
        &host,
        "PUT",
        &format!("/files/{}/folder.json", c.folder),
        Some(token),
        meta.to_string().as_bytes(),
        t,
    );
    out["folder_json"] = match &folder_json {
        Ok((s, _)) => json!({"status": s}),
        Err(e) => json!({"error": e}),
    };
    let list = http(
        &addr,
        &host,
        "GET",
        &format!("/files?folder={}", c.folder),
        Some(token),
        b"",
        t,
    );
    let want = format!("{}/{name}", c.folder);
    let mut listed_sha = Value::Null;
    match &list {
        Ok((200, b)) => {
            let v = body_json(b);
            // {"ok":true,"data":{"dir":…,"files":[{"name":"folder/file","bytes":…,"sha256":…}]}}
            if let Some(files) = v.pointer("/data/files").and_then(Value::as_array) {
                for f in files {
                    if f.get("name").and_then(Value::as_str) == Some(want.as_str()) {
                        listed_sha = f.get("sha256").cloned().unwrap_or(Value::Null);
                    }
                }
            }
            out["list_files"] = json!(v
                .pointer("/data/files")
                .and_then(Value::as_array)
                .map_or(0, Vec::len));
        }
        Ok((s, b)) => out["list"] = json!({"status": s, "body": body_json(b)}),
        Err(e) => out["list"] = json!({"error": e}),
    }
    let same = listed_sha.as_str() == Some(sha.as_str());
    out["file"] = json!({"name": want, "bytes": data.len(), "sha256": sha,
                         "sha256_in_app": listed_sha, "same": same});
    let put_ok = matches!(put, Ok((200..=299, _)));
    out["ok"] = json!(health_ok && put_ok && same);
    out["ms"] = json!(started.elapsed().as_millis() as u64);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn address_from_url() {
        assert_eq!(addr_of("http://127.0.0.1:8765").unwrap(), "127.0.0.1:8765");
        assert_eq!(
            addr_of("http://127.0.0.1:8765/x").unwrap(),
            "127.0.0.1:8765"
        );
        assert!(addr_of("https://127.0.0.1:8765").is_err());
    }
}
