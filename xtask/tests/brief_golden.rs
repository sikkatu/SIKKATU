// SPDX-License-Identifier: AGPL-3.0-or-later
//! The briefs of `tests/briefs/` read from their records give their files, so that
//! `cargo test` alone finds a record made stale by a change of the template or of the
//! schema of the answer (the key of a request holds both). The test never writes into
//! `tests/`: `cargo xtask brief-golden --hand` records anew, `--update` rewrites.

use xtask::brief::{facts_only, fallback, golden, pretty, BRIEFS, FALLBACK};

#[test]
fn briefs_read_from_their_records_give_their_files() {
    let root = xtask::workspace_root();
    for name in BRIEFS {
        let g = golden(&root, name).unwrap_or_else(|e| panic!("{e}"));
        let file = root.join(format!("tests/briefs/{name}.brief.json"));
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(
            text == pretty(&g),
            "{name} differs from {}: cargo xtask brief-golden {name}",
            file.display()
        );
        if FALLBACK.contains(&name) {
            let f = fallback(&root, name).unwrap();
            assert_eq!(facts_only(&f), facts_only(&g), "{name}: the fallback");
        }
    }
}
