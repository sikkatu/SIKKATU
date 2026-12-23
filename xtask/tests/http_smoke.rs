// SPDX-License-Identifier: AGPL-3.0-or-later
//! `cargo xtask http-smoke` against a server in this process (PR 6.7). A test binary of its
//! own: the unit tests of `xtask` measure the memory of a child, which begins as large as
//! the process that starts it.

use sikkatu_api::{new_token, Server, Settings, Token};
use xtask::smoke::smoke;

#[test]
fn http_smoke_of_a_running_server() {
    let d = std::env::temp_dir().join(format!("sikkatu-smoke-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let file = d.join("token");
    new_token(&file).unwrap();
    let word = std::fs::read_to_string(&file).unwrap();
    let settings = Settings::new(&d, Token::read(&file).unwrap());
    let server = Server::bind("127.0.0.1:0", settings).unwrap();
    let url = server.url();
    std::thread::spawn(move || server.run());

    let made = smoke(&url, word.trim(), None);
    assert_eq!(made.as_ref().map(Vec::len), Ok(4), "{made:?}");
    let call = r#"{"op":"project.new","project":"house","args":{"title":"t"}}"#;
    let made = smoke(&url, word.trim(), Some(call)).unwrap();
    assert!(made[3].starts_with("\"project.new\" as a job"), "{made:?}");
    assert!(d.join("house/project.json").is_file());
    // The second time there is such a project already.
    assert!(smoke(&url, word.trim(), Some(call)).is_err());
    let e = smoke(&url, "another", None).unwrap_err();
    assert!(e.starts_with("/ops: 401 instead of 200"), "{e}");
    std::fs::remove_dir_all(&d).unwrap();
}
