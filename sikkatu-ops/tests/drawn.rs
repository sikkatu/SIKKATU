// SPDX-License-Identifier: AGPL-3.0-or-later
//! The numbers of `out/model.results.json` (PR 4.6) for the two sample houses: a program that
//! draws them gets what the analysis gives, under every combination, with the largest of each
//! part where it is, and in words.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use sikkatu_model::lang::{with, Lang};
use sikkatu_model::loads_file::ModelFile;
use sikkatu_model::results_file::{ForceKind, Peak, ResultsFile, SlabMoment};
use sikkatu_model::{from_json_str, Project, Real};
use sikkatu_solve::{analyse, Analysis};
use sikkatu_struct::{results_file, RunOf};

fn house(name: &str) -> (Project, Analysis) {
    let path = format!("../tests/fixtures/{name}/project.json");
    let text = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(path)).unwrap();
    let mut p = from_json_str(&text).unwrap();
    p.loads = sikkatu_struct::build_loads(&p, 1).unwrap().0;
    let a = analyse(&p, sikkatu_norms::package("sp-ru").unwrap()).unwrap();
    (p, a)
}

fn drawn(p: &Project, a: &Analysis) -> ResultsFile {
    let run = RunOf {
        run: "solve-1",
        results: &a.results,
        forces: &a.forces,
        second: None,
        issues: &[],
    };
    let model = ModelFile {
        file: "model.ifc".into(),
        sha256: sikkatu_model::sha256_hex(b""),
    };
    results_file(p, run, model, &|id| format!("guid of {id}")).unwrap()
}

/// The largest of some peaks above zero, or below it.
fn largest<'a>(peaks: impl Iterator<Item = &'a Peak>, above: bool) -> f64 {
    let sizes = peaks.map(|q| if above { q.value.0 } else { -q.value.0 });
    sizes.fold(0.0, f64::max)
}

#[test]
fn a_combination_is_the_sum_of_its_cases() {
    for name in ["house-a", "house-b"] {
        let (p, a) = house(name);
        let f = drawn(&p, &a);
        // The piles give back every case whole.
        for (i, c) in p.loads.cases.iter().enumerate() {
            let up: f64 = f.piles.iter().map(|q| q.kn[i][2].0).sum();
            assert!((up - c.total_kn.0).abs() < 0.3, "{name} {}: {up}", c.id);
        }
        // No combination for strength gives more than the most, or less than the least.
        let strength: Vec<&Vec<Real>> = f
            .combinations
            .iter()
            .filter(|c| c.state == "ULS")
            .map(|c| &c.factors)
            .collect();
        assert!(strength.len() > 3);
        let within = |cases: &[Vec<Real>], most: &[Real], least: &[Real], what: &str| {
            for (j, (most, least)) in most.iter().zip(least).enumerate() {
                for factors in &strength {
                    let sum: f64 = cases.iter().zip(*factors).map(|(c, f)| c[j].0 * f.0).sum();
                    let near = sum <= most.0 + 0.04 && sum >= least.0 - 0.04;
                    assert!(near, "{name} {what} {j}: {least:?} {sum} {most:?}");
                }
            }
        };
        for b in &f.bars {
            for q in &b.forces {
                within(&q.cases, &q.most, &q.least, &b.on);
                assert_eq!(q.cases.len(), f.cases.len());
                assert_eq!(q.most.len(), b.at_mm.len());
            }
            let places = |row: &Vec<[Real; 3]>| row.len() == b.at_mm.len();
            assert!(b.shift_mm.len() == f.cases.len() && b.shift_mm.iter().all(places));
        }
        for s in &f.slabs {
            for q in &s.moments {
                within(&q.cases, &q.most, &q.least, &s.on);
                assert_eq!(q.most.len(), s.cells.len());
            }
        }
    }
}

/// The peaks are the largest numbers of the analysis, those by which reinforcement is chosen,
/// each where a drawing may show it.
#[test]
fn the_peaks_are_the_numbers_of_the_analysis() {
    for name in ["house-a", "house-b"] {
        let (p, a) = house(name);
        let f = drawn(&p, &a);
        let bars: BTreeMap<&str, _> = f.bars.iter().map(|b| (b.on.as_str(), b)).collect();
        let near = |got: f64, want: Real, what: &str| {
            // A force under 1 kN all along is not in the file.
            let small = want.0 < 1.0 && got == 0.0;
            assert!(
                small || (got - want.0).abs() < 0.03,
                "{name} {what}: {got} {want:?}"
            );
        };
        for b in &a.results.beams {
            let bar = bars[format!("guid of {}", b.id).as_str()];
            // What bends it up and down: to the side of Z.
            let level = |k: ForceKind| {
                let of = bar
                    .forces
                    .iter()
                    .filter(move |q| q.what == k && q.side[2] != 0);
                of.flat_map(|q| &q.peaks)
            };
            let top = b.top_knm[0].0.max(b.top_knm[1].0);
            near(largest(level(ForceKind::Moment), true), b.bottom_knm, &b.id);
            near(largest(level(ForceKind::Moment), false), Real(top), &b.id);
            let [from, to] = [bar.free_mm[0][0], bar.free_mm[0][1]];
            assert!(from.0 >= 0.0 && to.0 <= b.length_mm.0, "{name} {}", b.id);
            for q in bar.forces.iter().flat_map(|q| &q.peaks) {
                assert!((q.combination as usize) < f.combinations.len());
                assert_eq!(f.combinations[q.combination as usize].state, "ULS");
                // Between the faces of what holds it.
                let start = bar.points[0];
                let far = (q.at.0 .0 - start.0 .0 + q.at.1 .0 - start.1 .0) as f64;
                assert!(far >= from.0 && far <= to.0 + 0.5, "{name} {}: {far}", b.id);
            }
        }
        for c in &a.results.columns {
            let bar = bars[format!("guid of {}", c.id).as_str()];
            let of = |axis: usize| {
                let moments = bar
                    .forces
                    .iter()
                    .filter(move |q| q.what == ForceKind::Moment);
                let mine = moments.filter(move |q| q.side[axis] != 0);
                let peaks: Vec<&Peak> = mine.flat_map(|q| &q.peaks).collect();
                let all = || peaks.iter().copied();
                largest(all(), true).max(largest(all(), false))
            };
            near(of(0), c.along_x_knm, c.id.as_str());
            near(of(1), c.along_y_knm, c.id.as_str());
        }
        for s in &a.results.slabs {
            let on = format!("guid of {}", s.id);
            let slab = f.slabs.iter().find(|q| q.on == on).unwrap();
            for (what, bottom, top) in [
                (SlabMoment::MomentX, s.bottom_knm_m.x, s.top_knm_m.x),
                (SlabMoment::MomentY, s.bottom_knm_m.y, s.top_knm_m.y),
            ] {
                let of = slab.moments.iter().find(|m| m.what == what).unwrap();
                near(largest(of.peaks.iter(), true), bottom, &s.id);
                near(largest(of.peaks.iter(), false), top, &s.id);
            }
            assert!(slab.over.iter().all(|i| (*i as usize) < slab.cells.len()));
        }
        // Over the columns and the piles of a raft the cells say nothing.
        let raft = f.slabs.iter().find(|s| s.on.contains("ftg-"));
        assert_eq!(raft.is_some(), name == "house-b");
        assert!(raft.is_none_or(|s| s.over.len() > 20));
    }
}

/// The sentences in the five languages: the numbers are in them, and nothing is left to fill.
#[test]
fn the_summary_speaks_every_language() {
    let (p, a) = house("house-a");
    let mut firsts = Vec::new();
    for lang in Lang::ALL {
        let f = with(lang, || drawn(&p, &a));
        assert_eq!(f.language, lang.tag());
        assert_eq!(f.summary.len(), 6, "{lang:?}");
        for s in &f.summary {
            assert!(!s.text.contains(['{', '}']), "{lang:?}: {}", s.text);
            assert!(s.text.contains(|c: char| c.is_ascii_digit()), "{}", s.text);
        }
        let on: Vec<Option<&str>> = f.summary.iter().map(|s| s.on.as_deref()).collect();
        let pile = a.results.summary.pile.as_ref().unwrap().id.to_string();
        assert_eq!(on[0], Some(format!("guid of {pile}").as_str()));
        assert!(on[1].is_none() && on[2].is_some());
        assert_eq!(f.notes.len(), 5);
        firsts.push(f.summary[0].text.clone());
    }
    firsts.dedup();
    assert_eq!(firsts.len(), 5);
}
