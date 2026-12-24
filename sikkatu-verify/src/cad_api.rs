// SPDX-License-Identifier: AGPL-3.0-or-later
//! The HTTP API of SikkatuCAD on this device (PR 6.10): the files of a house go into its
//! exchange folders, what the user made there comes back, and it is asked to show a house.
//! What is relied on stands in `docs/API.md` of SikkatuCAD ("HTTP", "Exchange folders").
//!
//! It is always this device: the user gives a port and a token, both from the screen "API" of
//! SikkatuCAD. The token goes into the header of a request and nowhere else: [`CadApi`] prints
//! nothing of itself, and no [`Trouble`] repeats what was asked.
//!
//! Each request has a connection of its own, as SikkatuCAD wants it. It serves four at a time
//! and turns the next one away (503): that one is made again a moment later.

use std::cell::RefCell;
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::thread::sleep;
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::Value;

/// Where SikkatuCAD listens unless its user has changed that.
pub const PORT: u16 = 8765;
/// The largest file it takes, bytes.
pub const FILE_MAX: u64 = 64 << 20;
/// The longest answer that is no file, bytes: the list of 512 files is a tenth of it.
const ANSWER_MAX: u64 = 1 << 20;
/// The longest head of an answer, bytes.
const HEAD_MAX: u64 = 16 << 10;

/// How long it may take to be found, and to be silent.
const FOUND: Duration = Duration::from_secs(2);
const SILENT: Duration = Duration::from_secs(10);
/// How often a request is made that is turned away, and how long it waits before the next time.
const TIMES: u32 = 20;
const APART: Duration = Duration::from_millis(150);

/// SikkatuCAD of this device, for who has its token.
pub struct CadApi {
    port: u16,
    token: String,
    /// What it was asked last ([`CadApi::asked_last`]).
    last: RefCell<String>,
}

/// A file in SikkatuCAD, as its list tells.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct CadFile {
    /// `FOLDER/NAME`.
    pub name: String,
    pub bytes: u64,
    pub sha256: String,
    /// When it came there, by the clock of the device.
    #[serde(default)]
    pub mtime_ms: u64,
}

/// Why SikkatuCAD did not do what it was asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// Nobody listens at the port: it is not running, or its server is switched off.
    Away,
    /// Somebody listens and does not answer.
    Silent,
    /// The token is not its token, any more.
    Token,
    /// The token is the one that only reads.
    ReadOnly,
    /// It takes no more files; in its words.
    Full(String),
    /// It is older than what it was asked.
    Old,
    /// Another refusal, or an answer that is none of SikkatuCAD: the status and its words.
    Other(u16, String),
}

/// Whether `name` can name a folder or a file there.
pub fn fits(name: &str) -> bool {
    let first = |b: &u8| b.is_ascii_alphanumeric();
    let any = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-');
    name.len() <= 100 && name.as_bytes().first().is_some_and(first) && name.bytes().all(any)
}

impl CadApi {
    pub fn new(port: u16, token: &str) -> CadApi {
        CadApi {
            port,
            token: token.to_string(),
            last: RefCell::default(),
        }
    }

    /// The method and the path of the last request, as `PUT /files/house/model.ifc`: where the
    /// trouble was.
    pub fn asked_last(&self) -> String {
        self.last.borrow().clone()
    }

    /// The version of SikkatuCAD. This alone needs no token.
    pub fn version(&self) -> Result<String, Trouble> {
        let v = json_of(&self.get_("/health", ANSWER_MAX)?)?;
        let version = v["version"].as_str().filter(|_| v["api"].is_u64());
        version.map(str::to_string).ok_or_else(strange)
    }

    /// The files of the exchange folder `folder`; none when there is no such folder.
    pub fn files(&self, folder: &str) -> Result<Vec<CadFile>, Trouble> {
        known(folder)?;
        let mut data = data_of(&self.get_(&format!("/files?folder={folder}"), ANSWER_MAX)?)?;
        serde_json::from_value(data["files"].take()).map_err(|_| strange())
    }

    /// The file `folder/name`, of at most `most` bytes.
    pub fn get(&self, folder: &str, name: &str, most: u64) -> Result<Vec<u8>, Trouble> {
        self.get_(&path_of(folder, name)?, most)
    }

    /// Puts the file `folder/name` there, over the one that was.
    pub fn put(&self, folder: &str, name: &str, bytes: &[u8]) -> Result<(), Trouble> {
        self.asked("PUT", &path_of(folder, name)?, bytes, ANSWER_MAX)
            .and_then(|answer| data_of(&answer))
            .map(|_| ())
    }

    /// Takes the file `folder/name` away; one that is not there is gone already.
    pub fn delete(&self, folder: &str, name: &str) -> Result<(), Trouble> {
        let done = self.asked("DELETE", &path_of(folder, name)?, b"", ANSWER_MAX);
        match done.and_then(|answer| data_of(&answer)) {
            Ok(_) | Err(Trouble::Other(404, _)) => Ok(()),
            Err(t) => Err(t),
        }
    }

    /// Has it do the operation of `request` (`{"op": ...}`): the `data` of its reply.
    pub fn call(&self, request: &Value) -> Result<Value, Trouble> {
        let body = request.to_string();
        data_of(&self.asked("POST", "/call", body.as_bytes(), ANSWER_MAX)?)
    }

    fn get_(&self, path: &str, most: u64) -> Result<Vec<u8>, Trouble> {
        self.asked("GET", path, b"", most)
    }

    /// The body of the answer to a request that went well.
    fn asked(&self, method: &str, path: &str, body: &[u8], most: u64) -> Result<Vec<u8>, Trouble> {
        // A token with anything else in it is none of SikkatuCAD, and could add to the head.
        if self.token.is_empty() || !self.token.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(Trouble::Token);
        }
        self.last.replace(format!("{method} {path}"));
        let mut times = 0;
        loop {
            let (status, answer) = self.once(method, path, body, most).map_err(why)?;
            times += 1;
            match status {
                200 => return Ok(answer),
                503 if times < TIMES => sleep(APART),
                _ => return Err(refused(status, &answer)),
            }
        }
    }

    fn once(&self, method: &str, path: &str, body: &[u8], most: u64) -> io::Result<(u16, Vec<u8>)> {
        let at = SocketAddr::from((Ipv4Addr::LOCALHOST, self.port));
        let mut stream = TcpStream::connect_timeout(&at, FOUND)?;
        stream.set_read_timeout(Some(SILENT))?;
        stream.set_write_timeout(Some(SILENT))?;
        let head = format!(
            "{method} {path} HTTP/1.1\r\nHost: {at}\r\nAuthorization: Bearer {}\r\n\
             Content-Length: {}\r\nConnection: close\r\n\r\n",
            self.token,
            body.len()
        );
        // Who refuses a file may do so before all of it has come: the answer tells more than
        // that nobody took the rest.
        let sent = stream
            .write_all(head.as_bytes())
            .and_then(|()| stream.write_all(body));
        let answer = read(&mut stream, most);
        match (answer, sent) {
            (Ok(answer), _) => Ok(answer),
            (Err(_), Err(e)) | (Err(e), Ok(())) => Err(e),
        }
    }
}

/// The status and the body of an answer, of at most `most` bytes.
fn read(stream: &mut TcpStream, most: u64) -> io::Result<(u16, Vec<u8>)> {
    let odd = |what: &str| io::Error::new(io::ErrorKind::InvalidData, what.to_string());
    // Every piece comes in time, and so does all of it.
    let end = Instant::now() + SILENT + Duration::from_secs(most >> 20);
    let mut answer = Vec::new();
    let mut piece = [0u8; 64 << 10];
    loop {
        let n = match stream.read(&mut piece) {
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            n => n?,
        };
        answer.extend_from_slice(&piece[..n]);
        if n == 0 {
            break;
        }
        if answer.len() as u64 > most + HEAD_MAX {
            return Err(odd("too long"));
        }
        if Instant::now() > end {
            return Err(io::ErrorKind::TimedOut.into());
        }
    }
    let mut headers = [httparse::EMPTY_HEADER; 32];
    let mut head = httparse::Response::new(&mut headers);
    let Ok(httparse::Status::Complete(length)) = head.parse(&answer) else {
        return Err(odd("not HTTP"));
    };
    let status = head.code.ok_or_else(|| odd("no status"))?;
    let told = head
        .headers
        .iter()
        .find(|h| h.name.eq_ignore_ascii_case("content-length"))
        .and_then(|h| std::str::from_utf8(h.value).ok()?.trim().parse().ok());
    let body = answer.split_off(length);
    if told.is_some_and(|told: usize| told != body.len()) {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok((status, body))
}

/// Why no answer came.
fn why(e: io::Error) -> Trouble {
    use io::ErrorKind::{ConnectionAborted, ConnectionRefused, ConnectionReset, InvalidData};
    use io::ErrorKind::{TimedOut, WouldBlock};
    match e.kind() {
        ConnectionRefused | ConnectionReset | ConnectionAborted => Trouble::Away,
        TimedOut | WouldBlock => Trouble::Silent,
        InvalidData => strange(),
        // It broke off, as when its server is switched off in the middle.
        _ => Trouble::Away,
    }
}

/// An answer that SikkatuCAD would not give.
fn strange() -> Trouble {
    Trouble::Other(200, String::new())
}

fn refused(status: u16, answer: &[u8]) -> Trouble {
    let reply: Value = serde_json::from_slice(answer).unwrap_or_default();
    let error = &reply["error"];
    let words = error["msg"].as_str().unwrap_or("").to_string();
    // A file of the house is of a version it does not know yet.
    let newer = matches!(
        error["reason"].as_str(),
        Some("loads_newer" | "results_newer")
    );
    match status {
        401 => Trouble::Token,
        403 if error["code"] == "forbidden" && words.contains("only reads") => Trouble::ReadOnly,
        409 | 413 => Trouble::Full(words),
        400 if newer || words.starts_with("unknown op") => Trouble::Old,
        _ => Trouble::Other(status, words),
    }
}

fn json_of(answer: &[u8]) -> Result<Value, Trouble> {
    serde_json::from_slice(answer).map_err(|_| strange())
}

/// `data` of a reply `{"ok": true, "data": {...}}`.
fn data_of(answer: &[u8]) -> Result<Value, Trouble> {
    let mut reply = json_of(answer)?;
    if reply["ok"] == true {
        Ok(reply["data"].take())
    } else {
        Err(refused(200, answer))
    }
}

fn known(name: &str) -> Result<(), Trouble> {
    // Nobody has asked SikkatuCAD: the name is none it would take.
    fits(name)
        .then_some(())
        .ok_or_else(|| Trouble::Other(400, name.to_string()))
}

fn path_of(folder: &str, name: &str) -> Result<String, Trouble> {
    known(folder)?;
    known(name)?;
    Ok(format!("/files/{folder}/{name}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cad_api_names_are_those_sikkatucad_takes() {
        for good in ["house", "model.ifc", "7.dxf", "a_b-c.answer.json"] {
            assert!(fits(good), "{good}");
        }
        let long = "a".repeat(101);
        for bad in [
            "",
            ".hidden",
            "-x",
            "a/b",
            "a b",
            "\u{434}\u{43e}\u{43c}",
            "a%2f",
            &long,
        ] {
            assert!(!fits(bad), "{bad}");
        }
        assert!(fits(&long[1..]));
    }

    #[test]
    fn cad_api_refusals_say_what_is_in_the_way() {
        let of = |status, code: &str, msg: &str| {
            let reply = serde_json::json!({"ok": false, "error": {"code": code, "msg": msg}});
            refused(status, reply.to_string().as_bytes())
        };
        assert_eq!(of(401, "unauthorized", "missing"), Trouble::Token);
        let only = "this token only reads: it cannot upload or delete files";
        assert_eq!(of(403, "forbidden", only), Trouble::ReadOnly);
        assert_eq!(of(409, "io", "512"), Trouble::Full("512".into()));
        assert_eq!(of(400, "bad_args", "unknown op: x"), Trouble::Old);
        for reason in ["loads_newer", "results_newer"] {
            let error = serde_json::json!({"code": "bad_args", "msg": "", "reason": reason});
            let reply = serde_json::json!({"ok": false, "error": error});
            assert_eq!(refused(400, reply.to_string().as_bytes()), Trouble::Old);
        }
        let other = Trouble::Other(404, "no such file: a".into());
        assert_eq!(of(404, "not_found", "no such file: a"), other);
        assert_eq!(refused(500, b"<html>"), Trouble::Other(500, String::new()));
    }
}
