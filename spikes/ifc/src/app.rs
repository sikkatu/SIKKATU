// SPDX-License-Identifier: AGPL-3.0-or-later
//! `app-check`: the five house files in the running SikkatuCAD app (1.3.0 or
//! newer), through its HTTP API on `127.0.0.1` (Settings → API for agents →
//! HTTP, token in `SIKKATU_CAD_TOKEN`). The app's own code opens, meshes and
//! draws the files, so this checks what a person would see without touching
//! the screen.
//!
//! Per file: upload into the exchange folder `s-ifc`
//! (`PUT /files/s-ifc/NAME`), `open` (timed), `scene` (the drawable elements
//! per class), `mesh_report`, two pictures through `/call-bin`: level 1 from
//! the south (door and window) and the bars alone; then `close`. The pictures
//! go to `shots/app-<file>-front.png` and `shots/app-<file>-rebar.png`; the
//! report, with the decisions this run gives, goes to stdout.
//!
//! The two `full` files stay in the folder with a `folder.json`: SikkatuCAD
//! lists the folder in its Inbox and takes the files from there for its own
//! measurement (open time, memory, frame rate). The app keeps a folder 30 days
//! after its newest file. The other three files are deleted.
use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

use s_ifc_probe::{file_name, Body, Rebar, VARIANTS};

/// The exchange folder of the probe in the API directory of the app.
const FOLDER: &str = "s-ifc";

/// The longest open that still makes `full` the default (seconds).
const CUT_OFF_S: f64 = 30.0;

/// Classes the default view of SikkatuCAD hides: rooms, voids and virtual
/// elements are not what people mean by "the building".
const HIDDEN_BY_DEFAULT: [&str; 3] = ["IfcSpace", "IfcOpeningElement", "IfcVirtualElement"];

/// Classes that must be drawn in every file; the bars only when the file has them.
const MUST_DRAW: [&str; 9] = [
    "IfcWall",
    "IfcSlab",
    "IfcColumn",
    "IfcBeam",
    "IfcFooting",
    "IfcPile",
    "IfcStair",
    "IfcDoor",
    "IfcWindow",
];

/// One HTTP/1.1 exchange with the app: one request per connection, as the
/// server wants it. Returns the status and the body.
pub fn http(
    addr: &str,
    method: &str,
    path: &str,
    token: &str,
    body: &[u8],
) -> Result<(u16, Vec<u8>), String> {
    let mut s = TcpStream::connect(addr).map_err(|e| format!("connect {addr}: {e}"))?;
    s.set_read_timeout(Some(Duration::from_secs(300)))
        .map_err(|e| e.to_string())?;
    let head = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {token}\r\n\
         Content-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    s.write_all(head.as_bytes()).map_err(|e| e.to_string())?;
    s.write_all(body).map_err(|e| e.to_string())?;
    let mut raw = Vec::new();
    s.read_to_end(&mut raw)
        .map_err(|e| format!("read {path}: {e}"))?;
    parse_response(&raw)
}

/// Status and body of a raw HTTP/1.1 response (`Content-Length`, chunked, or
/// read to the end of the connection).
pub fn parse_response(raw: &[u8]) -> Result<(u16, Vec<u8>), String> {
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or("no end of the response head")?;
    let head = String::from_utf8_lossy(&raw[..split]).to_string();
    let rest = &raw[split + 4..];
    let mut lines = head.lines();
    let status: u16 = lines
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|c| c.parse().ok())
        .ok_or_else(|| format!("bad status line in {head:?}"))?;
    let mut length = None;
    let mut chunked = false;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            let (k, v) = (k.trim().to_ascii_lowercase(), v.trim());
            if k == "content-length" {
                length = v.parse::<usize>().ok();
            } else if k == "transfer-encoding" && v.to_ascii_lowercase().contains("chunked") {
                chunked = true;
            }
        }
    }
    let body = if chunked {
        dechunk(rest)?
    } else if let Some(n) = length {
        rest.get(..n)
            .ok_or("body shorter than Content-Length")?
            .to_vec()
    } else {
        rest.to_vec()
    };
    Ok((status, body))
}

fn dechunk(mut rest: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    loop {
        let eol = rest
            .windows(2)
            .position(|w| w == b"\r\n")
            .ok_or("bad chunk")?;
        let size_text = String::from_utf8_lossy(&rest[..eol]);
        let size = usize::from_str_radix(size_text.split(';').next().unwrap_or("").trim(), 16)
            .map_err(|_| format!("bad chunk size {size_text:?}"))?;
        rest = &rest[eol + 2..];
        if size == 0 {
            return Ok(out);
        }
        out.extend_from_slice(rest.get(..size).ok_or("chunk shorter than its size")?);
        rest = rest.get(size + 2..).ok_or("chunk without CRLF")?;
    }
}

struct Api<'a> {
    addr: String,
    token: &'a str,
}

impl Api<'_> {
    /// `POST /call`; the `data` of a reply with `ok: true`.
    fn call(&self, request: &Value) -> Result<Value, String> {
        let (status, body) = http(
            &self.addr,
            "POST",
            "/call",
            self.token,
            request.to_string().as_bytes(),
        )?;
        let reply: Value = serde_json::from_slice(&body)
            .map_err(|e| format!("{}: no JSON ({status}): {e}", request["op"]))?;
        if reply["ok"] != true {
            return Err(format!(
                "{} failed ({status}): {}",
                request["op"], reply["error"]
            ));
        }
        Ok(reply["data"].clone())
    }

    /// `POST /call-bin?part=png`: the picture of a `view`.
    fn png(&self, request: &Value) -> Result<Vec<u8>, String> {
        let (status, body) = http(
            &self.addr,
            "POST",
            "/call-bin?part=png",
            self.token,
            request.to_string().as_bytes(),
        )?;
        if status != 200 || !body.starts_with(b"\x89PNG") {
            return Err(format!(
                "view failed ({status}): {}",
                String::from_utf8_lossy(&body)
            ));
        }
        Ok(body)
    }
}

/// What the app did with one file.
struct Checked {
    name: String,
    rebar: Rebar,
    body: Body,
    bytes: usize,
    open_s: f64,
    drawable: usize,
    hidden: usize,
    bars: usize,
    failed: Option<u64>,
    missing: Vec<&'static str>,
    ok: bool,
}

impl Checked {
    fn row(&self) -> String {
        format!(
            "| `{}` | {:.2} | {:.2} | {} | {} | {} | {} | {} | {} |",
            self.name,
            mib(self.bytes),
            self.open_s,
            self.drawable,
            self.drawable - self.hidden,
            self.bars,
            self.failed.map_or("?".to_string(), |n| n.to_string()),
            if self.missing.is_empty() {
                "all".to_string()
            } else {
                format!("missing: {}", self.missing.join(", "))
            },
            if self.ok { "yes" } else { "NO" }
        )
    }
}

fn mib(bytes: usize) -> f64 {
    bytes as f64 / (1024.0 * 1024.0)
}

/// One file in the app.
fn check_file(
    api: &Api,
    dir: &Path,
    shots: &Path,
    rebar: Rebar,
    body: Body,
) -> Result<Checked, String> {
    let name = file_name(rebar, body);
    let file = format!("{FOLDER}/{name}");
    let bytes = std::fs::read(dir.join(&name))
        .map_err(|e| format!("{name}: {e} (run `s-ifc-probe all` first)"))?;
    let (status, reply) = http(
        &api.addr,
        "PUT",
        &format!("/files/{file}"),
        api.token,
        &bytes,
    )?;
    if status != 200 {
        return Err(format!(
            "upload {file} ({status}): {}",
            String::from_utf8_lossy(&reply)
        ));
    }
    let t = Instant::now();
    let session = api.call(&json!({"op": "open", "file": file}))?["session"].clone();
    let scene = api.call(&json!({"op": "scene", "session": session}))?;
    let open_s = t.elapsed().as_secs_f64();

    let mut per_class: BTreeMap<String, usize> = BTreeMap::new();
    for e in scene["elements"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
    {
        *per_class
            .entry(e["class"].as_str().unwrap_or("?").to_string())
            .or_default() += 1;
    }
    let drawable: usize = per_class.values().sum();
    let hidden: usize = HIDDEN_BY_DEFAULT
        .iter()
        .filter_map(|c| per_class.get(*c))
        .sum();
    let mut missing: Vec<&'static str> = MUST_DRAW
        .iter()
        .copied()
        .filter(|c| !per_class.contains_key(*c))
        .collect();
    let bars = per_class.get("IfcReinforcingBar").copied().unwrap_or(0);
    if rebar != Rebar::None && bars == 0 {
        missing.push("IfcReinforcingBar");
    }

    let report =
        api.call(&json!({"op": "mesh_report", "session": session, "detail": "problems"}))?;
    let failed = report["totals"]["failed"].as_u64();

    std::fs::create_dir_all(shots).map_err(|e| e.to_string())?;
    let stem = name.trim_end_matches(".ifc");
    let front = api.png(&json!({
        "op": "view", "session": session, "size": [1200, 800], "camera": {"preset": "front"},
        "filter": {"storey": "Level 1"}
    }))?;
    std::fs::write(shots.join(format!("app-{stem}-front.png")), front)
        .map_err(|e| e.to_string())?;
    if bars > 0 {
        let rebar_png = api.png(&json!({
            "op": "view", "session": session, "size": [1200, 900], "camera": {"preset": "iso_se"},
            "filter": {"classes": ["IfcReinforcingBar"]}
        }))?;
        std::fs::write(shots.join(format!("app-{stem}-rebar.png")), rebar_png)
            .map_err(|e| e.to_string())?;
    }
    let _ = api.call(&json!({"op": "close", "session": session}));
    if rebar != Rebar::Full {
        let _ = http(
            &api.addr,
            "DELETE",
            &format!("/files/{file}"),
            api.token,
            b"",
        );
    }

    let ok = missing.is_empty() && failed == Some(0) && report.get("verdict").is_none();
    Ok(Checked {
        name,
        rebar,
        body,
        bytes: bytes.len(),
        open_s,
        drawable,
        hidden,
        bars,
        failed,
        missing,
        ok,
    })
}

/// The three decisions of the spike that this run can make, as lines.
fn decisions(done: &[Checked]) -> Vec<String> {
    let find = |rebar: Rebar, body: Body| done.iter().find(|c| c.rebar == rebar && c.body == body);
    let pair = |rebar: Rebar| (find(rebar, Body::Swept), find(rebar, Body::Mapped));
    let opens_in_time = |c: Option<&Checked>| c.is_some_and(|c| c.ok && c.open_s <= CUT_OFF_S);

    let (fs, fm) = pair(Rebar::Full);
    let (ms, mm) = pair(Rebar::Main);
    let rebar = if opens_in_time(fs) && opens_in_time(fm) {
        format!(
            "`full`: both full files open in {:.2} and {:.2} s; the cut-off is {CUT_OFF_S:.0} s",
            fs.map_or(0.0, |c| c.open_s),
            fm.map_or(0.0, |c| c.open_s)
        )
    } else if opens_in_time(ms) && opens_in_time(mm) {
        "`main`: a full file failed or took longer than the cut-off".to_string()
    } else {
        "none: neither the full nor the main files passed".to_string()
    };

    let body = match (fs, fm) {
        (Some(s), Some(m)) if s.ok && m.ok && s.bars == m.bars && m.bars > 0 => format!(
            "`IfcMappedItem`: the app draws every bar from both bodies ({}); the file is {:.2} MiB against {:.2} MiB",
            m.bars,
            mib(m.bytes),
            mib(s.bytes)
        ),
        _ => "`IfcSweptDiskSolid`: the mapped body did not draw as the swept one".to_string(),
    };

    let missing: BTreeSet<&str> = done
        .iter()
        .flat_map(|c| c.missing.iter().copied())
        .collect();
    let classes = if missing.is_empty() && done.len() == VARIANTS.len() {
        "none: every class is drawn in every file".to_string()
    } else if missing.is_empty() {
        "unknown: not every file was checked".to_string()
    } else {
        missing.into_iter().collect::<Vec<_>>().join(", ")
    };

    vec![
        format!("- rebar default for the tablet: {rebar}"),
        format!("- bar body: {body}"),
        format!("- classes to rewrite: {classes}"),
    ]
}

/// The app's list of the folder against the local files: name, bytes, sha256
/// in the app and whether it is the same file.
fn handed_over(api: &Api, dir: &Path, kept: &[String]) -> Result<(Vec<String>, bool), String> {
    let (status, reply) = http(
        &api.addr,
        "GET",
        &format!("/files?folder={FOLDER}"),
        api.token,
        b"",
    )?;
    let list: Value =
        serde_json::from_slice(&reply).map_err(|e| format!("list of {FOLDER} ({status}): {e}"))?;
    let files = list["data"]["files"].as_array().ok_or_else(|| {
        format!(
            "list of {FOLDER} ({status}): {}",
            String::from_utf8_lossy(&reply)
        )
    })?;
    let mut rows = Vec::new();
    let mut all_same = true;
    for name in kept {
        let here = std::fs::read(dir.join(name)).map_err(|e| format!("{name}: {e}"))?;
        let here = sha256_hex(&here);
        let there = files
            .iter()
            .find(|f| f["name"] == format!("{FOLDER}/{name}"))
            .and_then(|f| f["sha256"].as_str())
            .unwrap_or("missing");
        let same = there == here;
        all_same &= same;
        rows.push(format!(
            "| `{FOLDER}/{name}` | `{there}` | {} |",
            if same { "yes" } else { "NO" }
        ));
    }
    Ok((rows, all_same))
}

/// `"1.3.1"` → `[1, 3, 1]`; a suffix such as `-rc1` is ignored.
fn version_parts(v: &str) -> Vec<u32> {
    v.split('.')
        .map(|p| {
            p.chars()
                .take_while(char::is_ascii_digit)
                .collect::<String>()
                .parse()
                .unwrap_or(0)
        })
        .collect()
}

/// `s-ifc-probe app-check`: exit code 0 when every file passed and the two
/// full files are in the app as they are here.
pub fn check(url: &str, token: &str, dir: &Path, shots: &Path) -> i32 {
    let addr = url
        .trim_start_matches("http://")
        .trim_end_matches('/')
        .to_string();
    let api = Api { addr, token };
    let health = match http(&api.addr, "GET", "/health", token, b"") {
        Ok((200, body)) => String::from_utf8_lossy(&body).trim().to_string(),
        Ok((status, body)) => {
            eprintln!(
                "s-ifc-probe: /health answered {status}: {}",
                String::from_utf8_lossy(&body)
            );
            return 1;
        }
        Err(e) => {
            eprintln!("s-ifc-probe: {e}; is the HTTP switch of the app on?");
            return 1;
        }
    };
    println!("SikkatuCAD API: {health}");
    let version = serde_json::from_str::<Value>(&health)
        .ok()
        .and_then(|h| h["version"].as_str().map(str::to_string))
        .unwrap_or_default();
    if version_parts(&version) < vec![1, 3, 0] {
        eprintln!(
            "s-ifc-probe: SikkatuCAD {version:?} has no exchange folders; app-check needs 1.3.0 or newer"
        );
        return 1;
    }
    println!();
    println!("| file | size, MiB | open + scene, s | drawable | shown by default | bars drawn | mesh failed | classes drawn | ok |");
    println!("| --- | --- | --- | --- | --- | --- | --- | --- | --- |");
    let mut all_ok = true;
    let mut done = Vec::new();
    for (rebar, body) in VARIANTS {
        match check_file(&api, dir, shots, rebar, body) {
            Ok(c) => {
                println!("{}", c.row());
                all_ok &= c.ok;
                done.push(c);
            }
            Err(e) => {
                println!(
                    "| `{}` | | error: {e} | | | | | | NO |",
                    file_name(rebar, body)
                );
                all_ok = false;
            }
        }
    }
    println!();
    println!("## Decisions from this run");
    println!();
    for line in decisions(&done) {
        println!("{line}");
    }

    let kept: Vec<String> = VARIANTS
        .iter()
        .filter(|(rebar, _)| *rebar == Rebar::Full)
        .map(|&(rebar, body)| file_name(rebar, body))
        .collect();
    let folder_json = json!({
        "title": "Sikkatu S-IFC probe: house with 5227 bars",
        "source": "sikkatu",
        "project": "spikes/ifc",
        "published_at": utc_now(),
        "files": kept,
    });
    let put = http(
        &api.addr,
        "PUT",
        &format!("/files/{FOLDER}/folder.json"),
        token,
        folder_json.to_string().as_bytes(),
    );
    println!();
    println!("## Handed to SikkatuCAD");
    println!();
    println!(
        "Folder `{FOLDER}` of the API directory (Inbox), kept 30 days after its newest file; `folder.json`: {}.",
        match put {
            Ok((200, _)) => "written".to_string(),
            Ok((status, body)) => {
                all_ok = false;
                format!("refused ({status}: {})", String::from_utf8_lossy(&body))
            }
            Err(e) => {
                all_ok = false;
                format!("not written ({e})")
            }
        }
    );
    println!();
    match handed_over(&api, dir, &kept) {
        Ok((rows, same)) => {
            println!("| file | sha256 in the app | same as here |");
            println!("| --- | --- | --- |");
            for row in rows {
                println!("{row}");
            }
            all_ok &= same;
        }
        Err(e) => {
            println!("The list of the folder failed: {e}");
            all_ok = false;
        }
    }
    i32::from(!all_ok)
}

/// The time now as `YYYY-MM-DDThh:mm:ssZ`.
fn utc_now() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    utc(secs)
}

fn utc(secs: u64) -> String {
    // Days to a civil date (H. Hinnant, "chrono-Compatible Low-Level Date Algorithms").
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3_600,
        rem % 3_600 / 60,
        rem % 60
    )
}

/// SHA-256 of `data`, lower-case hex: the app lists its files with it.
fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&((data.len() as u64).wrapping_mul(8)).to_be_bytes());
    for block in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for (wi, word) in w.iter_mut().zip(block.chunks_exact(4)) {
            *wi = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let mut v = h;
        for (k, wi) in K.iter().zip(w.iter()) {
            let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
            let ch = (v[4] & v[5]) ^ (!v[4] & v[6]);
            let t1 = v[7]
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(*k)
                .wrapping_add(*wi);
            let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
            let maj = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]);
            let t2 = s0.wrapping_add(maj);
            v = [
                t1.wrapping_add(t2),
                v[0],
                v[1],
                v[2],
                v[3].wrapping_add(t1),
                v[4],
                v[5],
                v[6],
            ];
        }
        for (a, b) in h.iter_mut().zip(v) {
            *a = a.wrapping_add(b);
        }
    }
    h.iter().map(|x| format!("{x:08x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_content_length_and_chunked_bodies() {
        let raw = b"HTTP/1.1 200 OK\r\nContent-Length: 11\r\n\r\n{\"ok\":true}trailing";
        assert_eq!(
            parse_response(raw).unwrap(),
            (200, b"{\"ok\":true}".to_vec())
        );
        let raw = b"HTTP/1.1 401 Unauthorized\r\nTransfer-Encoding: chunked\r\n\r\n4\r\n{\"ok\r\n7\r\n\":false\r\n1\r\n}\r\n0\r\n\r\n";
        assert_eq!(
            parse_response(raw).unwrap(),
            (401, b"{\"ok\":false}".to_vec())
        );
        let raw = b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\nto the end";
        assert_eq!(parse_response(raw).unwrap(), (200, b"to the end".to_vec()));
    }

    #[test]
    fn sha256_matches_the_standard_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(&[b'a'; 1_000_000]),
            "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
        );
    }

    #[test]
    fn utc_dates_and_versions() {
        assert_eq!(utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(utc(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(utc(1_765_100_000), "2025-12-07T09:33:20Z");
        assert_eq!(utc(4_107_542_399), "2100-02-28T23:59:59Z");
        assert!(version_parts("1.3.1") >= vec![1, 3, 0]);
        assert!(version_parts("1.3.0-rc1") >= vec![1, 3, 0]);
        assert!(version_parts("1.2.0") < vec![1, 3, 0]);
        assert!(version_parts("") < vec![1, 3, 0]);
    }

    #[test]
    fn sends_the_token_and_the_body_to_a_local_server() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        let server = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut buf = vec![0u8; 4096];
            let mut got = Vec::new();
            while !got.windows(4).any(|w| w == b"\r\n\r\n")
                || !got.ends_with(b"{\"op\":\"health\"}")
            {
                let n = s.read(&mut buf).unwrap();
                if n == 0 {
                    break;
                }
                got.extend_from_slice(&buf[..n]);
            }
            let text = String::from_utf8_lossy(&got).to_string();
            s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")
                .unwrap();
            text
        });
        let (status, body) =
            http(&addr, "POST", "/call", "secret", b"{\"op\":\"health\"}").unwrap();
        let request = server.join().unwrap();
        assert_eq!((status, body), (200, b"ok".to_vec()));
        assert!(request.starts_with("POST /call HTTP/1.1\r\n"));
        assert!(request.contains("Host: 127.0.0.1\r\n"));
        assert!(request.contains("Authorization: Bearer secret\r\n"));
        assert!(request.contains("Content-Length: 15\r\n"));
    }
}
