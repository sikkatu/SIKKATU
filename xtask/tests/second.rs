// SPDX-License-Identifier: AGPL-3.0-or-later
//! `cargo xtask second-check` with a stand-in for suanPan (PR 4.5). A process of its own: the
//! analysis of a house takes memory, and a test of the library measures that of a child, which
//! begins with what its parent holds.

use std::fs;

use xtask::brief::TempDir;
use xtask::second::{report, table, twice};
use xtask::workspace_root;

/// The two samples with a stand-in for suanPan: one house it knows, one it does not.
#[test]
fn houses_are_calculated_twice() {
    let root = workspace_root();
    let work = TempDir::new("twice").unwrap();
    let stub = root.join("tests/stub/suanpan-answers");
    let known = twice(&root, work.path(), "house-a", &stub).unwrap();
    assert_eq!(known.second.agrees(), Some(true), "{:?}", known.second);
    // Under its loads and pushed in its modes: 0.1 s each.
    assert_eq!((known.unknowns, known.seconds), (7296, Some(0.2)));
    let other = twice(&root, work.path(), "house-b", &stub).unwrap();
    assert_eq!(other.second.agrees(), None);
    let rows = [known, other];
    report(&work.path().join("report"), &rows).unwrap();
    let mut left: Vec<String> = fs::read_dir(work.path().join("report"))
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    left.sort();
    let want = [
        "house-a.answers.txt",
        "house-a.sways.answers.txt",
        "house-b.log.txt",
        "house-b.model.sp",
        "houses.md",
    ];
    assert_eq!(left, want);
    let page = table(&rows);
    assert!(
        page.contains("| house-a | 7296 | 0.05 (pil-1 of 29) |"),
        "{page}"
    );
    let row = page.lines().find(|l| l.starts_with("| house-a |")).unwrap();
    let cells: Vec<&str> = row.split(" | ").collect();
    assert!(cells[7].ends_with(" of 96)"), "{row}");
    assert!(page.contains("| house-b | 22854 | - | - |"), "{page}");
    assert!(page.contains("no answer: Answer R1-U"), "{page}");
}
