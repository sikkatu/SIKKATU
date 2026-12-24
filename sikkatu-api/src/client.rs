// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the command line asks of a server that is there already (PR 6.9): whose it is, and to
//! end. One request at a time, to this device only.

use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

use serde_json::Value;

use crate::token::Token;

/// How long a server of this device may take to be found, and to answer.
const FOUND: Duration = Duration::from_secs(2);
const ANSWERED: Duration = Duration::from_secs(10);

/// The longest answer that is read, bytes.
const ANSWER_MAX: u64 = 16 * 1024 * 1024;

/// Sends `method path` to the server at `address`: the status and the JSON of its answer.
pub fn ask(address: &str, token: &Token, method: &str, path: &str) -> io::Result<(u16, Value)> {
    let odd = |what: &str| io::Error::new(io::ErrorKind::InvalidData, what.to_string());
    let address: SocketAddr = address.parse().map_err(|_| odd("the address"))?;
    let mut server = TcpStream::connect_timeout(&address, FOUND)?;
    server.set_read_timeout(Some(ANSWERED))?;
    server.set_write_timeout(Some(ANSWERED))?;
    let head = format!(
        "{method} {path} HTTP/1.1\r\nHost: {address}\r\nAuthorization: Bearer {}\r\n\
         Content-Length: 0\r\nConnection: close\r\n\r\n",
        token.text()
    );
    server.write_all(head.as_bytes())?;
    let mut answer = String::new();
    server.take(ANSWER_MAX).read_to_string(&mut answer)?;
    let (head, body) = answer
        .split_once("\r\n\r\n")
        .ok_or_else(|| odd("the head"))?;
    let status = head
        .strip_prefix("HTTP/1.1 ")
        .and_then(|rest| rest.get(..3)?.parse().ok())
        .ok_or_else(|| odd("the status"))?;
    Ok((status, serde_json::from_str(body).unwrap_or_default()))
}
