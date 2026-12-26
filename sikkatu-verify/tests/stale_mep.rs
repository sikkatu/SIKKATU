// SPDX-License-Identifier: AGPL-3.0-or-later
//! `stale-mep` (PR 8.2): building services are those of the house they were designed for.
//! What they are designed from changes, and the finding says what; the same said in other
//! words leaves them current. A house without services does not hear of them.

use std::fs;
use std::path::PathBuf;

use sikkatu_model::mep::{basis, PackRef};
use sikkatu_model::{from_json_str, Fact, Mm, Project, Real, Severity, Sha256Hex, Source};
use sikkatu_verify::{gate_findings, verify, Scope, VerifyReport, STALE_MEP};

fn read(rel: &str) -> Project {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join(rel);
    from_json_str(&fs::read_to_string(p).unwrap()).unwrap()
}

/// The sample with something of every kind, designed from itself.
fn served() -> Project {
    let mut p = read("tests/mep/ifc/project.json");
    p.mep.derived_from = Some(basis(&p).unwrap());
    p
}

fn report(p: &Project, scope: Option<Scope>) -> VerifyReport {
    verify(p, scope).unwrap()
}

/// What has changed since, by the finding.
fn changed(p: &Project) -> Vec<String> {
    let found = report(p, Some(Scope::Mep)).issues;
    let Some(i) = found.iter().find(|i| i.code.as_str() == STALE_MEP) else {
        return Vec::new();
    };
    assert_eq!(i.severity, Severity::Warning);
    let data = i.data.as_ref().unwrap();
    assert_eq!(data["block"], "mep");
    let parts = data["changed"].as_array().unwrap().iter();
    parts.map(|v| v.as_str().unwrap().to_string()).collect()
}

#[test]
fn stale_mep_says_what_has_changed() {
    let user = |quote: &str| Source::User {
        op: 9.try_into().unwrap(),
        quote: quote.into(),
    };
    let p = served();
    assert_eq!(changed(&p), Vec::<String>::new());
    let after = |change: &dyn Fn(&mut Project)| {
        let mut q = p.clone();
        change(&mut q);
        changed(&q)
    };
    // A door of the plan, a storey.
    assert_eq!(after(&|q| q.arch.openings[0].offset_mm.0 += 100), ["arch"]);
    let higher = |q: &mut Project| q.levels.last_mut().unwrap().height_mm.0 += 100;
    assert_eq!(after(&higher), ["arch"]);
    // The frame, a type of wall, the maker's data, the words of the user.
    assert_eq!(
        after(&|q| q.structure.slabs[0].thickness_mm.0 += 20),
        ["struct"]
    );
    let u = |q: &mut Project| {
        q.lib.wall_types[0].u_w_m2k = Some(Fact::new(Real(0.4), user("0.4")));
    };
    assert_eq!(after(&u), ["lib"]);
    let pack = |q: &mut Project| {
        q.mep.inputs.packs.push(PackRef {
            pack: "z".into(),
            sha256: Sha256Hex::parse(&"0".repeat(64)).unwrap(),
        });
    };
    assert_eq!(after(&pack), ["packs"]);
    let warmer = |q: &mut Project| {
        let t = q.mep.inputs.indoor.as_mut().unwrap().t_c.as_mut().unwrap();
        t.value = Real(26.0);
    };
    assert_eq!(after(&warmer), ["inputs"]);
    let people = |q: &mut Project| q.brief.occupants = Some(Fact::new(6, user("six of us")));
    assert_eq!(after(&people), ["inputs"]);
    // The same in other words is the same.
    let again = |q: &mut Project| {
        let t = q.mep.inputs.indoor.as_mut().unwrap().t_c.as_mut().unwrap();
        t.source = user("twenty-five, as I said");
    };
    assert_eq!(after(&again), Vec::<String>::new());
    // A device that moves is a change of the services themselves.
    let moved = |q: &mut Project| q.mep.equipment[0].pos_mm.0 = Mm(1600);
    assert_eq!(after(&moved), Vec::<String>::new());

    // The finding names them in words, and the release waits.
    let mut q = p.clone();
    q.arch.openings[0].offset_mm.0 += 100;
    let i = report(&q, Some(Scope::Mep)).issues.remove(0);
    assert!(
        i.message.ends_with('.') && !i.message.contains('{'),
        "{}",
        i.message
    );
    let stops = gate_findings("export.all", &q).unwrap();
    assert!(stops.iter().any(|i| i.code.as_str() == STALE_MEP));
}

/// Services nobody has designed yet, only spoken of, are not out of date.
#[test]
fn what_is_only_said_is_not_stale() {
    let mut p = served();
    p.mep.clear_designed();
    assert!(!p.mep.is_empty());
    let r = report(&p, None);
    assert!(r.checks_run.iter().any(|c| c == STALE_MEP));
    assert!(r.issues.iter().all(|i| i.code.as_str() != STALE_MEP));
}

/// The answer for a house without services has not a word of them; for one with them it says
/// what of them is not checked.
#[test]
fn a_house_without_services_does_not_hear_of_them() {
    let house = read("tests/fixtures/house-a/project.json");
    let r = report(&house, None);
    let named = |r: &VerifyReport| {
        let skipped = r.checks_skipped.iter().map(|s| &s.check);
        r.checks_run.iter().chain(skipped).any(|c| c == STALE_MEP)
    };
    assert!(!named(&r));
    let of_services = report(&house, Some(Scope::Mep)).not_verified;
    assert!(!of_services.is_empty());
    assert!(of_services.iter().all(|l| !r.not_verified.contains(l)));
    let served = report(&served(), None);
    assert!(named(&served));
    assert!(of_services.iter().all(|l| served.not_verified.contains(l)));
}
