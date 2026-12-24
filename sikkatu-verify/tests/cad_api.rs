// SPDX-License-Identifier: AGPL-3.0-or-later
//! The client of the HTTP API of SikkatuCAD (PR 6.10) against a stand-in of it.

mod common {
    pub mod cad;
}

use std::io::{Read, Write};
use std::net::TcpListener;

use common::cad::{Cad, READS, TOKEN};
use serde_json::json;
use sikkatu_model::sha256_hex;
use sikkatu_verify::cad_api::{CadApi, Trouble};

#[test]
fn cad_api_files_go_there_and_come_back() {
    let cad = Cad::start();
    let api = CadApi::new(cad.port, TOKEN);
    assert_eq!(api.version().unwrap(), "1.5.0");
    assert_eq!(api.files("house").unwrap(), []);
    // More than the answer of any operation may be long, and than one piece of a stream.
    let big: Vec<u8> = (0..3u32 << 20).map(|i| (i % 251) as u8).collect();
    api.put("house", "model.ifc", &big).unwrap();
    api.put("house", "folder.json", b"{}").unwrap();
    api.put("other", "model.ifc", b"another").unwrap();
    let files = api.files("house").unwrap();
    let names: Vec<&str> = files.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["house/folder.json", "house/model.ifc"]);
    assert_eq!(files[1].bytes, 3 << 20);
    assert_eq!(files[1].sha256, sha256_hex(&big).as_str());
    assert_eq!(api.get("house", "model.ifc", 4 << 20).unwrap(), big);
    assert!(api.get("house", "model.ifc", 1 << 20).is_err());
    api.delete("house", "model.ifc").unwrap();
    assert_eq!(api.files("house").unwrap().len(), 1);
    // A name that would lead elsewhere is not even asked for.
    cad.state().asked.clear();
    assert!(api.get("..", "model.ifc", 10).is_err());
    assert!(api.put("house", "a/b.ifc", b"").is_err());
    assert!(cad.state().asked.is_empty());
}

#[test]
fn cad_api_shows_and_waits_for_its_turn() {
    let cad = Cad::start();
    let api = CadApi::new(cad.port, TOKEN);
    api.put("house", "model.ifc", b"ifc").unwrap();
    let show = json!({"op": "show", "file": "house/model.ifc"});
    let shown = api.call(&show).unwrap();
    assert_eq!(shown, json!({"shown": false, "pending": true}));
    // Four requests are served at a time there; the next one comes again.
    cad.state().busy = 3;
    cad.state().seen = true;
    assert_eq!(api.call(&show).unwrap(), json!({"shown": true}));
    assert_eq!(api.call(&json!({"op": "dance"})), Err(Trouble::Old));
}

#[test]
fn cad_api_says_what_is_in_the_way() {
    let cad = Cad::start();
    let of = |token: &str| CadApi::new(cad.port, token).put("house", "a.ifc", &[7; 100_000]);
    assert_eq!(of("another"), Err(Trouble::Token));
    assert_eq!(of("one\r\nX-More: 1"), Err(Trouble::Token));
    assert_eq!(of(""), Err(Trouble::Token));
    assert_eq!(of(READS), Err(Trouble::ReadOnly));
    cad.state().full = true;
    assert!(matches!(of(TOKEN), Err(Trouble::Full(why)) if why.contains("512 files")));
    let port = cad.port;
    drop(cad);
    let gone = CadApi::new(port, TOKEN);
    assert_eq!(gone.files("house"), Err(Trouble::Away));

    // Another program at the port: what it says is not taken for an answer.
    let other = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = other.local_addr().unwrap().port();
    let says = |text: &'static str| {
        let other = other.try_clone().unwrap();
        std::thread::spawn(move || {
            let (mut c, _) = other.accept().unwrap();
            let _ = c.read(&mut [0; 4096]);
            c.write_all(text.as_bytes()).unwrap();
        });
        CadApi::new(port, TOKEN).version()
    };
    let strange = || Err(Trouble::Other(200, String::new()));
    assert_eq!(says("hello\r\n\r\n"), strange());
    assert_eq!(says("HTTP/1.1 200 OK\r\n\r\n<html>"), strange());
    assert_eq!(says("HTTP/1.1 200 OK\r\n\r\n{\"ok\": true}"), strange());
    let cut = "HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\n{\"api\": 1";
    assert_eq!(says(cut), Err(Trouble::Away));
}
