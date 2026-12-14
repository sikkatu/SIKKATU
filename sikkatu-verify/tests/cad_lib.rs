// SPDX-License-Identifier: AGPL-3.0-or-later
//! With the cargo feature `cad-lib` the core of SikkatuCAD (crate `cadbridge`, built
//! without JNI) is linked into this process and answers through its library entry
//! `cadbridge::api_global::call`, the entry the CAD check of an export will use
//! (PR 2.6). `health` and `guide` need no file, so the tests run anywhere the crate builds.
#![cfg(feature = "cad-lib")]

use serde_json::Value;

#[test]
fn cad_lib_health() {
    let (status, body) = cadbridge::api_global::call(r#"{"op":"health"}"#, false);
    assert_eq!(status, 200, "{body}");
    let v: Value = serde_json::from_str(&body).expect("the answer is JSON");
    assert_eq!(v["ok"], true, "{body}");
    assert!(v["data"]["version"].is_string(), "{body}");
    assert!(v["data"]["api"].is_number(), "{body}");
    assert_eq!(v["data"]["sessions"], 0, "{body}");
    assert!(
        v["data"]["max_sessions"].as_u64().unwrap_or(0) > 0,
        "{body}"
    );

    // An unknown operation is refused, not a crash.
    let (status, body) = cadbridge::api_global::call(r#"{"op":"no_such_op"}"#, false);
    assert_eq!(status, 400, "{body}");
    let v: Value = serde_json::from_str(&body).expect("the answer is JSON");
    assert_eq!(v["ok"], false, "{body}");
    assert_eq!(v["error"]["code"], "bad_args", "{body}");
}

/// `guide` hands an agent the rules of the API (`docs/AGENT.md` of SikkatuCAD) without a
/// file or a session; the agent of Sikkatu reads it before it drives SikkatuCAD.
#[test]
fn cad_lib_guide() {
    let (status, body) = cadbridge::api_global::call(r#"{"op":"guide"}"#, false);
    assert_eq!(status, 200, "{body}");
    let v: Value = serde_json::from_str(&body).expect("the answer is JSON");
    assert_eq!(v["data"]["format"], "markdown", "{body}");
    let text = v["data"]["text"].as_str().unwrap_or("");
    assert!(
        text.len() > 1000,
        "a whole guide, not a stub: {} bytes",
        text.len()
    );
    assert!(
        text.contains("reason"),
        "the guide explains refusals by reason"
    );
}
