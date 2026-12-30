// SPDX-License-Identifier: AGPL-3.0-or-later
//! `cargo xtask chain` as it is run (PR 4.6): every step is a process of its own, so the
//! command itself is asked, and not a function of it.

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use xtask::brief::TempDir;
use xtask::chain::KEPT;
use xtask::workspace_root;

fn chain(args: &[&str]) -> (i32, String, String) {
    let Output {
        status,
        stdout,
        stderr,
    } = Command::new(env!("CARGO_BIN_EXE_xtask"))
        .arg("chain")
        .args(args)
        .env_remove("CI")
        .output()
        .unwrap();
    let text = |b: Vec<u8>| String::from_utf8(b).unwrap();
    (status.code().unwrap(), text(stdout), text(stderr))
}

/// The cells of the row of a house in a table of the page, after the heading `## NAME`.
fn cells(page: &str, table: &str, house: &str) -> Vec<String> {
    let after = page.split(&format!("## {table}\n")).nth(1).unwrap();
    let row = after
        .lines()
        .find(|l| l.starts_with(&format!("| {house} |")));
    let cells = row.unwrap().trim_matches('|').split(" | ");
    cells.map(|c| c.trim().to_string()).collect()
}

/// A sample and a house from a sketch go the whole way, and the numbers are the kept ones.
#[test]
fn houses_go_the_whole_way() {
    let work = TempDir::new("chain-test").unwrap();
    let report = work.path().join("report");
    let (code, out, err) = chain(&["house-a", "p02", "--report", report.to_str().unwrap()]);
    assert_eq!(code, 0, "{out}\n{err}");
    assert!(out.ends_with("chain: every house passes\n"), "{out}");
    let page = fs::read_to_string(report.join("chain.md")).unwrap();
    assert!(out.contains(&page), "{out}");
    let house = page.lines().find(|l| l.starts_with("| house-a |")).unwrap();
    let kept = fs::read_to_string(workspace_root().join(KEPT)).unwrap();
    let kept = kept.lines().find(|l| l.starts_with("house-a\t")).unwrap();
    let weight = kept.split('\t').nth(3).unwrap();
    assert!(
        house.starts_with(&format!("| house-a | {weight} | 29 |")),
        "{house}"
    );
    assert!(house.ends_with("| passes |"), "{house}");
    // Every step has its time and its memory; the sample has its frame already.
    let seconds = cells(&page, "Seconds", "house-a");
    assert_eq!(seconds.len(), 11, "{seconds:?}");
    // Nor has it a journal it was made by.
    assert_eq!([&seconds[2], &seconds[9]], ["-", "-"]);
    // Then the same house with sizes a person has fixed.
    assert!(
        out.contains("house-a: with fixed sizes 1 of 1 hold\n"),
        "{out}"
    );
    assert!(seconds[10] != "-", "{seconds:?}");
    let bars = cells(&page, "Bars", "house-a");
    let (used, forgives) = (bars[10].parse::<f64>(), bars[11].parse::<f64>());
    assert!(used.unwrap() <= 1.0 && forgives.unwrap() >= 1.0, "{bars:?}");
    let rafters = cells(&page, "Rafters", "house-a");
    assert_eq!(rafters[1], "steel", "{rafters:?}");
    assert!(rafters[5].parse::<f64>().unwrap() <= 1.0, "{rafters:?}");
    // A flat roof has no rafters: that step is left out. The other one has no sizes of a person
    // to go with either.
    let peaks = cells(&page, "Peak of memory, MiB", "p02");
    let ran = |c: &String| c.parse::<f64>().is_ok_and(|v| v > 1.0);
    let left_out: Vec<usize> = (1..peaks.len()).filter(|i| !ran(&peaks[*i])).collect();
    assert!(left_out == [10] || left_out == [3, 10], "{peaks:?}");
}

/// Any project, as far as asked; and one with an error in its model stops the way there.
#[test]
fn a_project_goes_as_far_as_asked() {
    let fixture = workspace_root().join("tests/fixtures/house-a");
    let from = fixture.to_str().unwrap();
    let (code, out, err) = chain(&["--project", from, "--until", "solve.run"]);
    assert_eq!(code, 0, "{out}\n{err}");
    let seconds = cells(&out, "Seconds", "house-a");
    assert!(seconds[5] != "-" && seconds[6] == "-", "{seconds:?}");

    let work = TempDir::new("chain-broken").unwrap();
    let broken = work.path().join("broken");
    fs::create_dir_all(&broken).unwrap();
    let text = fs::read_to_string(fixture.join("project.json")).unwrap();
    let mut model: serde_json::Value = serde_json::from_str(&text).unwrap();
    model["struct"]["piles"] = serde_json::json!([]);
    fs::write(broken.join("project.json"), model.to_string()).unwrap();
    let (code, out, err) = chain(&["--project", broken.to_str().unwrap()]);
    assert_eq!(code, 1, "{out}\n{err}");
    assert!(err.contains("chain: broken: loads.build:"), "{err}");
    assert!(err.contains("ref-missing"), "{err}");
    assert!(
        out.ends_with("chain: not every house passes, see above\n"),
        "{out}"
    );
}

#[test]
fn the_command_takes_its_words() {
    let nowhere = Path::new("/no/such/project").to_str().unwrap();
    for (bad, why) in [
        (&["b99"][..], "not one of house-a"),
        (&["--until", "design.iterate"], "not one of struct.derive"),
        (&["--until"], "a value is missing"),
        (&["--project", nowhere], "no project.json there"),
        (&["house-a", "--update"], "every house the whole way"),
    ] {
        let (code, _, err) = chain(bad);
        assert_eq!(code, 2, "{bad:?}");
        assert!(err.contains(why), "{bad:?}: {err}");
    }
}
