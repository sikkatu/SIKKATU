// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the bars of a house do for it, in the file of results that goes beside its model
//! ([`sikkatu_model::results_file::DesignOf`], PR 5.6).

use std::collections::BTreeMap;

use sikkatu_model::design::{Design, Left, Watch};
use sikkatu_model::results_file::{CheckOf, DesignOf, PartOf, ResultsFile, SteelOf, WeakPlace};
use sikkatu_model::Real;

use crate::drawn::words;

/// What a part uses of its strength, and what a mistake leaves of it.
struct Told<'d> {
    id: &'d str,
    used: f64,
    left: Option<&'d Left>,
}

/// Every part a design speaks of.
fn parts(d: &Design) -> Vec<Told<'_>> {
    let mut out = Vec::new();
    let most = |all: &[f64]| all.iter().copied().fold(0.0, f64::max);
    for c in &d.columns {
        out.push(Told {
            id: c.id.as_str(),
            used: most(&[c.used.0, c.shear.0]),
            left: Some(&c.left),
        });
    }
    for s in d.lines.iter().flat_map(|l| &l.spans) {
        let faces = s.top.iter().flatten().chain(&s.bottom);
        let faces = faces.map(|f| f.used.0).fold(0.0, f64::max);
        out.push(Told {
            id: &s.id,
            used: most(&[faces, s.ties.used.0]),
            left: Some(&s.left),
        });
    }
    for r in d.slab_rows() {
        let nets = r.bottom.iter().chain(r.top).map(|n| n.used.0);
        let through = r.punched.iter().map(|q| q.used.0);
        let all: Vec<f64> = nets.chain(through).chain([r.shear.0]).collect();
        out.push(Told {
            id: r.id,
            used: most(&all),
            left: Some(r.left),
        });
    }
    for f in &d.flights {
        let posts = f.posts.as_ref();
        let posts = posts.map_or(0.0, |q| most(&[q.used.0, q.edge_used.0, q.ledge_used.0]));
        out.push(Told {
            id: f.id.as_str(),
            used: most(&[f.used.0, posts]),
            left: Some(&f.left),
        });
    }
    for c in &d.caps {
        out.push(Told {
            id: c.id.as_str(),
            used: most(&[c.used.0, c.shear.0, c.punch.0]),
            left: Some(&c.left),
        });
    }
    for w in &d.parapets {
        out.push(Told {
            id: w.id.as_str(),
            used: w.used.0,
            left: None,
        });
    }
    for q in &d.piles {
        out.push(Told {
            id: q.id.as_str(),
            used: q.used.0,
            left: None,
        });
    }
    out
}

/// Tells in `file` what the design `d` of the run `run` says: of each part how much of its
/// strength is used, and what a mistake leaves of it. `marks` are those of the drawings by the ids
/// of the elements, `kg` is what all the bars weigh as they are cut, of bars `stock_mm` long;
/// `guid` names the elements.
pub fn designed(
    file: &mut ResultsFile,
    (d, run): (&Design, &str),
    (kg, stock_mm): (Real, Vec<i64>),
    marks: &BTreeMap<String, String>,
    guid: &dyn Fn(&str) -> String,
) {
    let words = words();
    // The first of the notes say what is not known without bars.
    for (note, now) in file.notes.iter_mut().zip(&words.chosen) {
        note.clone_from(now);
    }
    let mut out = BTreeMap::new();
    for t in parts(d) {
        let on = guid(t.id);
        if let Some(e) = file.elements.get_mut(&on) {
            e.checks.push(CheckOf {
                what: "strength".to_string(),
                value: Real((t.used * 1000.0).round() / 10.0),
                limit: Real(100.0),
                unit: "%".to_string(),
                at: None,
                span_mm: None,
                combination: None,
            });
        }
        let part = PartOf {
            mark: marks.get(t.id).cloned().unwrap_or_default(),
            left: t.left.cloned().unwrap_or_default(),
        };
        out.insert(on, part);
    }
    // The floor on the ground: nothing asks how strong it is, and it has a mark and bars.
    let ground = marks.iter().filter(|(id, _)| id.ends_with("/ground"));
    out.extend(ground.map(|(id, mark)| {
        let part = PartOf {
            mark: mark.clone(),
            left: Left::new(),
        };
        (guid(id), part)
    }));
    let weak = |w: &Watch| WeakPlace {
        id: w.id.clone(),
        guid: guid(&w.id),
        mistake: w.mistake,
        carries: w.carries,
    };
    let steel = |grade: &String, class: &String| SteelOf {
        grade: grade.clone(),
        class: class.clone(),
    };
    file.design = Some(DesignOf {
        run: run.to_string(),
        kg,
        steel: [
            steel(&d.steel.grade, &d.steel.class),
            steel(&d.steel.ties.grade, &d.steel.ties.class),
        ],
        stock_mm,
        forgives: d.summary.forgives.as_ref().map(weak),
        watch: d.summary.watch.iter().map(weak).collect(),
        parts: out,
    });
}
