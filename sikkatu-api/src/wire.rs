// SPDX-License-Identifier: AGPL-3.0-or-later
//! One request and its answer over one connection: as much of HTTP/1.1 as a server for the
//! programs of this device needs (PR 6.7).
//!
//! * The head of a request comes whole in its time and is no longer than [`HEAD_MAX`]; a
//!   header the server reads is given once.
//! * A body comes by `Content-Length`. One sent in chunks (`Transfer-Encoding`) is refused,
//!   never taken for an empty body.
//! * An answer ends the connection. When the client may still be sending (its request was
//!   refused before the body was read), what it sends is thrown away for a moment first:
//!   closed at once, the connection would be reset, and the answer lost with it.
//! * A client of MCP may be told of its call before the answer ([`Conn::event`], PR 6.8):
//!   then all of it is a stream of events, and the answer is the last of them.

use std::io::{self, ErrorKind, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::time::{Duration, Instant};

use sikkatu_ops::{CallCode, CallError, Reply};

/// The longest head of a request, in bytes.
pub const HEAD_MAX: usize = 16 * 1024;

/// The most headers of a request.
const HEADERS_MAX: usize = 100;

/// The most that is read or written at once.
const PIECE: usize = 64 * 1024;

/// How long a client that is still sending is heard out after its answer.
const LINGER: Duration = Duration::from_secs(2);

const JSON: &str = "application/json; charset=utf-8";

/// How an answer that comes in events begins; it ends with the connection.
const EVENTS: &str = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\
    Cache-Control: no-store\r\nX-Accel-Buffering: no\r\nConnection: close\r\n\r\n";

// ---------------------------------------------------------------- texts

/// `text` with everything but letters, digits and `-._~` as `%XX`, as a part of an address.
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// `text` with its `%XX` read; none when they do not make a text.
pub fn unescape(text: &str) -> Option<String> {
    let mut out = Vec::with_capacity(text.len());
    let mut bytes = text.bytes();
    while let Some(b) = bytes.next() {
        if b != b'%' {
            out.push(b);
            continue;
        }
        let mut digit = || (bytes.next()? as char).to_digit(16);
        out.push((digit()? * 16 + digit()?) as u8);
    }
    String::from_utf8(out).ok()
}

/// `text` as a log shows it: whatever a client wrote stays on one line and is not long.
pub fn word(text: &str) -> String {
    let shown = text.chars().take(200);
    let shown: String = shown
        .map(|c| if c.is_control() { '?' } else { c })
        .collect();
    if shown.is_empty() {
        "-".to_string()
    } else {
        shown
    }
}

/// The JSON of the object `object` with one more field: `json`, which keeps its own bytes.
pub fn with_field(mut object: String, name: &str, json: &str) -> String {
    object.pop();
    let sep = if object.ends_with('{') { "" } else { "," };
    format!("{object}{sep}\"{name}\":{json}}}")
}

fn event(data: &str) -> String {
    format!("event: message\ndata: {data}\n\n")
}

// ---------------------------------------------------------------- the answer

/// An answer, or the refusal of a request: both are an answer of the server.
#[derive(Debug)]
pub struct Answer {
    pub status: u16,
    kind: &'static str,
    more: Vec<(&'static str, String)>,
    body: Vec<u8>,
}

impl Answer {
    pub fn new(status: u16, kind: &'static str, body: impl Into<Vec<u8>>) -> Answer {
        Answer {
            status,
            kind,
            more: Vec::new(),
            body: body.into(),
        }
    }

    pub fn json(status: u16, body: impl Into<Vec<u8>>) -> Answer {
        Answer::new(status, JSON, body)
    }

    /// A refusal is a [`Reply`] that names no operation, whatever the path: a client reads
    /// every one of them alike.
    pub fn error(status: u16, e: CallError) -> Answer {
        Answer::json(status, Reply::failure("", e).to_json())
    }

    /// `bad-request` for `reason` with a status that says more than its own does.
    pub fn refuse(status: u16, reason: &str, params: &[(&str, String)]) -> Answer {
        let e = CallError::with_reason(CallCode::BadRequest, reason, params);
        Answer::error(status, e)
    }

    /// How long its body is, in bytes.
    pub fn len(&self) -> u64 {
        self.body.len() as u64
    }

    /// The JSON object it is, with one more field: `json`.
    pub fn and(mut self, name: &str, json: &str) -> Answer {
        let object = String::from_utf8(self.body).unwrap_or_default();
        self.body = with_field(object, name, json).into_bytes();
        self
    }

    /// One more header.
    pub fn with(mut self, name: &'static str, value: impl Into<String>) -> Answer {
        self.more.push((name, value.into()));
        self
    }

    /// What goes over the wire; `HEAD` gets everything but the body.
    fn bytes(&self, body: bool) -> Vec<u8> {
        let mut out = format!("HTTP/1.1 {} {}\r\n", self.status, phrase(self.status));
        // An answer without a body of its own says nothing of one.
        if self.status != 304 {
            if !self.kind.is_empty() {
                out.push_str(&format!("Content-Type: {}\r\n", self.kind));
            }
            out.push_str(&format!("Content-Length: {}\r\n", self.body.len()));
        }
        for (name, value) in &self.more {
            out.push_str(&format!("{name}: {value}\r\n"));
        }
        out.push_str("Cache-Control: no-store\r\nConnection: close\r\n\r\n");
        let mut out = out.into_bytes();
        if body && self.status != 304 {
            out.extend_from_slice(&self.body);
        }
        out
    }
}

impl From<CallError> for Answer {
    fn from(e: CallError) -> Answer {
        Answer::error(e.code.http_status(), e)
    }
}

fn phrase(status: u16) -> &'static str {
    match status {
        200 => "OK",
        202 => "Accepted",
        304 => "Not Modified",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        413 => "Content Too Large",
        422 => "Unprocessable Content",
        429 => "Too Many Requests",
        431 => "Request Header Fields Too Large",
        502 => "Bad Gateway",
        _ if status < 400 => "OK",
        _ if status < 500 => "Bad Request",
        _ => "Internal Server Error",
    }
}

// ---------------------------------------------------------------- the head

/// What a request says before its body.
#[derive(Debug)]
pub struct Head {
    pub method: String,
    /// The path and the query, as they came.
    pub target: String,
    headers: Vec<(String, Vec<u8>)>,
}

impl Head {
    /// Whether the request has the header `name` (in lower case).
    pub fn has(&self, name: &str) -> bool {
        self.headers.iter().any(|(n, _)| n == name)
    }

    /// Whether a header `name` (in lower case) has `word` in it.
    pub fn mentions(&self, name: &str, word: &str) -> bool {
        let values = self.headers.iter().filter(|(n, _)| n == name);
        values.into_iter().any(|(_, v)| {
            v.windows(word.len())
                .any(|w| w.eq_ignore_ascii_case(word.as_bytes()))
        })
    }

    /// The one value of the header `name` (in lower case); given twice, it is refused: two
    /// readers would not agree which of them counts.
    pub fn one(&self, name: &str) -> Result<Option<&str>, Answer> {
        let mut given = self.headers.iter().filter(|(n, _)| n == name);
        let Some((_, value)) = given.next() else {
            return Ok(None);
        };
        if given.next().is_some() {
            return Err(Answer::refuse(
                400,
                "http-twice",
                &[("name", name.to_string())],
            ));
        }
        std::str::from_utf8(value)
            .map(|v| Some(v.trim()))
            .map_err(|_| Answer::refuse(400, "http-not", &[]))
    }

    /// How long the body is, by `Content-Length`; none when the request does not say.
    pub fn length(&self) -> Result<Option<u64>, Answer> {
        if self.has("transfer-encoding") {
            return Err(Answer::refuse(400, "http-chunked", &[]));
        }
        let Some(text) = self.one("content-length")? else {
            return Ok(None);
        };
        // Digits alone: `parse` would also take a plus.
        Some(text)
            .filter(|t| t.bytes().all(|b| b.is_ascii_digit()))
            .and_then(|t| t.parse().ok())
            .map(Some)
            .ok_or_else(|| Answer::refuse(400, "http-length", &[]))
    }

    /// Whether anything comes after the head.
    fn has_body(&self) -> bool {
        !matches!(self.length(), Ok(None | Some(0)))
    }
}

/// The head at the beginning of `bytes` and its length; none while it is not whole.
fn parse(bytes: &[u8]) -> Result<Option<(Head, usize)>, Answer> {
    let long = || {
        let n = (HEAD_MAX / 1024).to_string();
        Answer::refuse(431, "http-head-long", &[("n", n)])
    };
    let mut headers = [httparse::EMPTY_HEADER; HEADERS_MAX];
    let mut request = httparse::Request::new(&mut headers);
    let used = match request.parse(bytes) {
        Ok(httparse::Status::Complete(n)) if n <= HEAD_MAX => n,
        Ok(httparse::Status::Partial) if bytes.len() < HEAD_MAX => return Ok(None),
        Ok(_) | Err(httparse::Error::TooManyHeaders) => return Err(long()),
        Err(_) => return Err(Answer::refuse(400, "http-not", &[])),
    };
    let head = Head {
        method: request.method.unwrap_or("").to_string(),
        target: request.path.unwrap_or("").to_string(),
        headers: request
            .headers
            .iter()
            .map(|h| (h.name.to_ascii_lowercase(), h.value.to_vec()))
            .collect(),
    };
    Ok(Some((head, used)))
}

// ---------------------------------------------------------------- the connection

enum Came {
    Bytes,
    /// The client closed the connection.
    End,
    /// The time is over.
    Late,
}

/// A connection with one request on it.
pub struct Conn {
    stream: TcpStream,
    /// What has come and is not used yet.
    rest: Vec<u8>,
    /// Whether the client may still be sending its request.
    sending: bool,
    /// Whether the answer has begun to come in events.
    events: bool,
}

impl Conn {
    pub fn new(stream: TcpStream) -> Conn {
        Conn {
            stream,
            rest: Vec::new(),
            sending: true,
            events: false,
        }
    }

    /// Waits until `until` for more, at most `most` bytes of it.
    fn more(&mut self, most: usize, until: Instant) -> Came {
        let left = until.saturating_duration_since(Instant::now());
        // A time of zero would be no limit at all.
        if left < Duration::from_millis(1) || self.stream.set_read_timeout(Some(left)).is_err() {
            return Came::Late;
        }
        let had = self.rest.len();
        self.rest.resize(had + most, 0);
        let got = self.stream.read(&mut self.rest[had..]);
        self.rest.truncate(had + got.as_ref().copied().unwrap_or(0));
        match got {
            Ok(0) => Came::End,
            Ok(_) => Came::Bytes,
            Err(e) => match e.kind() {
                ErrorKind::Interrupted => Came::Bytes,
                ErrorKind::WouldBlock | ErrorKind::TimedOut => Came::Late,
                _ => Came::End,
            },
        }
    }

    /// The head of the request, which has to come `within` this time; none when the client
    /// left or waited without a word.
    pub fn head(&mut self, within: Duration) -> Result<Option<Head>, Answer> {
        let until = Instant::now() + within;
        loop {
            if let Some((head, used)) = parse(&self.rest)? {
                self.rest.drain(..used);
                self.sending = head.has_body();
                return Ok(Some(head));
            }
            match self.more(4096, until) {
                Came::Bytes => {}
                _ if self.rest.is_empty() => return Ok(None),
                came => return Err(cut_off(came, within)),
            }
        }
    }

    /// The body of `length` bytes, which has to come `within` this time.
    pub fn body(
        &mut self,
        head: &Head,
        length: usize,
        within: Duration,
    ) -> Result<Vec<u8>, Answer> {
        // A client with a long body may first ask whether it is wanted.
        let asks = head
            .one("expect")?
            .is_some_and(|v| v.eq_ignore_ascii_case("100-continue"));
        if asks && self.rest.len() < length {
            let _ = self.stream.set_write_timeout(Some(within));
            let _ = self.stream.write_all(b"HTTP/1.1 100 Continue\r\n\r\n");
        }
        let until = Instant::now() + within;
        self.rest
            .reserve_exact(length.saturating_sub(self.rest.len()));
        while self.rest.len() < length {
            let most = (length - self.rest.len()).min(PIECE);
            match self.more(most, until) {
                Came::Bytes => {}
                came => return Err(cut_off(came, within)),
            }
        }
        self.sending = false;
        self.rest.truncate(length);
        Ok(std::mem::take(&mut self.rest))
    }

    /// Whether the client has closed the connection: there is nobody to answer.
    pub fn is_left(&self) -> bool {
        if self.stream.set_nonblocking(true).is_err() {
            return true;
        }
        let seen = self.stream.peek(&mut [0]);
        let _ = self.stream.set_nonblocking(false);
        match seen {
            Ok(n) => n == 0,
            Err(e) => e.kind() != ErrorKind::WouldBlock,
        }
    }

    /// Sends `data`, a line of JSON, ahead of the answer.
    pub fn event(&mut self, data: &str, within: Duration) -> io::Result<()> {
        let mut text = event(data);
        if !self.events {
            self.events = true;
            text.insert_str(0, EVENTS);
        }
        self.stream.set_write_timeout(Some(within))?;
        self.stream.write_all(text.as_bytes())
    }

    /// Sends the answer (without its body to a request of `HEAD`), which has to go `within`
    /// this time, and ends the connection.
    pub fn send(mut self, answer: &Answer, body: bool, within: Duration) -> io::Result<()> {
        let until = Instant::now() + within;
        let bytes = match (self.events, answer.body.is_empty()) {
            (false, _) => answer.bytes(body),
            (true, false) => event(&String::from_utf8_lossy(&answer.body)).into_bytes(),
            // Nothing to say is no event.
            (true, true) => Vec::new(),
        };
        for piece in bytes.chunks(PIECE) {
            let left = until.saturating_duration_since(Instant::now());
            self.stream
                .set_write_timeout(Some(left.max(Duration::from_millis(1))))?;
            self.stream.write_all(piece)?;
        }
        self.stream.shutdown(Shutdown::Write)?;
        if self.sending {
            let until = Instant::now() + LINGER;
            while matches!(self.more(PIECE, until), Came::Bytes) {
                self.rest.clear();
            }
        }
        Ok(())
    }
}

fn cut_off(came: Came, within: Duration) -> Answer {
    match came {
        Came::Late => {
            let n = within.as_secs().to_string();
            Answer::refuse(400, "http-slow", &[("n", n)])
        }
        _ => Answer::refuse(400, "http-cut", &[]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::thread;

    fn status(a: &Answer) -> (u16, String) {
        let v: serde_json::Value = serde_json::from_slice(&a.body).unwrap();
        assert_eq!((&v["ok"], &v["op"]), (&false.into(), &"".into()));
        assert_eq!(v["error"]["code"], "bad-request");
        let reason = v["error"]["data"]["reason"].as_str().unwrap();
        (a.status, reason.to_string())
    }

    /// The head of a request whose bytes are `text`, with `|` where a line ends.
    fn head(text: &str) -> Result<Option<Head>, (u16, String)> {
        let bytes = text.replace('|', "\r\n");
        parse(bytes.as_bytes())
            .map(|p| p.map(|(h, _)| h))
            .map_err(|a| status(&a))
    }

    #[test]
    fn a_head_is_read_whole_and_once() {
        let h = head("POST /call?wait=5 HTTP/1.1|Host: 127.0.0.1:1|X:  a b |Content-Length: 3||{}")
            .unwrap()
            .unwrap();
        assert_eq!(
            (h.method.as_str(), h.target.as_str()),
            ("POST", "/call?wait=5")
        );
        assert_eq!(h.one("x").unwrap(), Some("a b"));
        assert_eq!(h.one("y").unwrap(), None);
        assert_eq!(h.length().unwrap(), Some(3));
        assert!(h.has_body());
        assert!(head("POST /call HTTP/1.1|Host: 127").unwrap().is_none());

        let bad = |code: u16, reason: &str| Some((code, reason.to_string()));
        for text in [
            "PRI * HTTP/2.0||",
            "\u{16}\u{3}\u{1}\u{2}",
            "GET /a b HTTP/1.1||",
        ] {
            assert_eq!(head(text).err(), bad(400, "http-not"), "{text:?}");
        }
        let long = format!("GET / HTTP/1.1|X: {}", "a".repeat(HEAD_MAX));
        assert_eq!(head(&long).err(), bad(431, "http-head-long"));
        let many = format!("GET / HTTP/1.1|{}|", "X: a|".repeat(HEADERS_MAX + 1));
        assert_eq!(head(&many).err(), bad(431, "http-head-long"));

        let h = head("GET / HTTP/1.1|Host: a|host: a||").unwrap().unwrap();
        assert_eq!(
            status(&h.one("host").unwrap_err()),
            (400, "http-twice".into())
        );
        for (given, reason) in [
            ("Transfer-Encoding: chunked", "http-chunked"),
            (
                "Content-Length: 5|Transfer-Encoding: chunked",
                "http-chunked",
            ),
            ("Content-Length: 5|Content-Length: 5", "http-twice"),
            ("Content-Length: +5", "http-length"),
            ("Content-Length: -1", "http-length"),
            ("Content-Length: 5, 5", "http-length"),
            ("Content-Length: 99999999999999999999999", "http-length"),
        ] {
            let h = head(&format!("POST / HTTP/1.1|{given}||"))
                .unwrap()
                .unwrap();
            assert_eq!(
                status(&h.length().unwrap_err()),
                (400, reason.into()),
                "{given}"
            );
            assert!(h.has_body());
        }
    }

    /// Runs `server` on the one connection `client` makes, and gives back what each saw.
    fn pair<A: Send, B: Send>(
        client: impl FnOnce(TcpStream) -> A + Send,
        server: impl FnOnce(Conn) -> B + Send,
    ) -> (A, B) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = l.local_addr().unwrap();
        thread::scope(|s| {
            let client = s.spawn(move || client(TcpStream::connect(at).unwrap()));
            let made = server(Conn::new(l.accept().unwrap().0));
            (client.join().unwrap(), made)
        })
    }

    /// For what does not come.
    const SOON: Duration = Duration::from_millis(300);

    /// For what is sure to come, however busy the machine is.
    const LONG: Duration = Duration::from_secs(30);

    #[test]
    fn a_request_comes_in_pieces_and_in_its_time() {
        let ((), got) = pair(
            |mut c| {
                for piece in [
                    "POST /call HT",
                    "TP/1.1\r\nContent-Length: 6\r\n\r\nab",
                    "cd",
                    "ef",
                ] {
                    c.write_all(piece.as_bytes()).unwrap();
                    thread::sleep(Duration::from_millis(20));
                }
            },
            |mut c| {
                let h = c.head(LONG).unwrap().unwrap();
                c.body(&h, 6, LONG).unwrap()
            },
        );
        assert_eq!(got, b"abcdef");

        // One that stops in the middle is late, one that leaves is cut off, and to one that
        // says nothing there is nothing to answer.
        for (sent, stays, want) in [
            ("GET / HTTP", true, Some("http-slow")),
            ("GET / HTTP", false, Some("http-cut")),
            ("", true, None),
            ("", false, None),
            (
                "POST / HTTP/1.1\r\nContent-Length: 3\r\n\r\nab",
                true,
                Some("http-slow"),
            ),
            (
                "POST / HTTP/1.1\r\nContent-Length: 3\r\n\r\nab",
                false,
                Some("http-cut"),
            ),
        ] {
            let ((), got) = pair(
                |mut c| {
                    c.write_all(sent.as_bytes()).unwrap();
                    if stays {
                        // Until the server gives it up.
                        let _ = c.read(&mut [0]);
                    }
                },
                |mut c| {
                    if !sent.is_empty() {
                        c.stream.peek(&mut [0]).unwrap();
                    }
                    let within = if stays { SOON } else { LONG };
                    match c.head(within) {
                        Ok(None) => None,
                        Ok(Some(h)) => c.body(&h, 3, within).err(),
                        Err(a) => Some(a),
                    }
                },
            );
            assert_eq!(
                got.map(|a| status(&a).1).as_deref(),
                want,
                "{sent:?} {stays}"
            );
        }
    }

    #[test]
    fn a_client_that_asks_first_is_told_to_go_on() {
        let (told, body) = pair(
            |mut c| {
                c.write_all(
                    b"POST / HTTP/1.1\r\nExpect: 100-Continue\r\nContent-Length: 2\r\n\r\n",
                )
                .unwrap();
                let mut told = [0u8; 25];
                c.read_exact(&mut told).unwrap();
                c.write_all(b"ok").unwrap();
                told
            },
            |mut c| {
                let h = c.head(LONG).unwrap().unwrap();
                c.body(&h, 2, LONG).unwrap()
            },
        );
        assert_eq!(&told, b"HTTP/1.1 100 Continue\r\n\r\n");
        assert_eq!(body, b"ok");
    }

    #[test]
    fn a_refusal_reaches_a_client_that_is_still_sending() {
        let (got, ()) = pair(
            |mut c| {
                c.write_all(b"POST / HTTP/1.1\r\nContent-Length: 9000000\r\n\r\n")
                    .unwrap();
                c.write_all(&vec![b'a'; 9_000_000]).unwrap();
                let mut text = String::new();
                c.read_to_string(&mut text).unwrap();
                text
            },
            |mut c| {
                c.head(LONG).unwrap().unwrap();
                let no = Answer::refuse(405, "http-host", &[]).with("Allow", "GET");
                c.send(&no, true, LONG).unwrap();
            },
        );
        let (head, body) = got.split_once("\r\n\r\n").unwrap();
        assert!(
            head.starts_with("HTTP/1.1 405 Method Not Allowed\r\n"),
            "{head}"
        );
        assert!(head.contains(&format!("Content-Length: {}\r\n", body.len())));
        assert!(head.contains("\r\nAllow: GET\r\n"));
        assert!(head.ends_with("Connection: close"));
        assert!(body.contains("http-host"));
    }

    #[test]
    fn a_client_that_left_is_noticed() {
        let (go, gone) = std::sync::mpsc::channel::<()>();
        pair(
            // It leaves once the server has seen it there.
            move |c| gone.recv().map(|()| drop(c)).unwrap(),
            |c| {
                assert!(!c.is_left());
                go.send(()).unwrap();
                while !c.is_left() {
                    thread::sleep(Duration::from_millis(5));
                }
            },
        );
    }

    #[test]
    fn head_and_not_modified_have_no_body() {
        let a = Answer::new(200, "text/plain", "words");
        let text = String::from_utf8(a.bytes(false)).unwrap();
        assert!(text.contains("Content-Length: 5\r\n") && text.ends_with("\r\n\r\n"));
        let a = Answer::new(304, "text/plain", "").with("ETag", "\"x\"");
        let text = String::from_utf8(a.bytes(true)).unwrap();
        assert!(
            !text.contains("Content-") && text.contains("ETag: \"x\"\r\n"),
            "{text}"
        );
    }
}
