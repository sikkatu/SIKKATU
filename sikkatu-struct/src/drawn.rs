// SPDX-License-Identifier: AGPL-3.0-or-later
//! The analysis of a project as `out/model.results.json` holds it for a program that draws
//! it (PR 4.6, `sikkatu_model::results_file`): the files of a run with the places, the words
//! and the `GlobalId`s of the model.
//!
//! Slabs hand their load to a beam joint by joint, so its shear goes down by small steps
//! that are of the mesh and not of the house. Between the places where something holds or
//! loads the beam the file has the middle of each step; where a bar or a pile meets it, both
//! sides stay ([`BarForces::places`]).

use std::collections::BTreeMap;

use serde::Deserialize;
use sikkatu_model::lang::{num, num2, object, ByLang, TextFile};
use sikkatu_model::loads_file::{version_of, ModelFile, ProjectOf};
use sikkatu_model::results::{BarForces, Forces, Results, Sag, Second, SlabForces, Sway};
use sikkatu_model::results_file::{
    BarResult, CheckOf, ElementResult, ForceKind, ForceOf, MomentOf, Peak, PileBack, ResultsFile,
    Said, SlabField, SlabMoment, Units, FORMAT,
};
use sikkatu_model::{CmbId, Issue, LoadCase, Project, Real, Xyz};
use sikkatu_norms::ends::Ends;
use sikkatu_norms::weights::G;

use crate::frame::Frame;
use crate::show::{case_of, combinations, places, Place};

/// The words of the file (object `results_file`).
#[derive(Deserialize)]
pub(crate) struct Words {
    names: BTreeMap<String, String>,
    notes: Vec<String>,
    /// The first of the notes when the bars of the house are chosen (PR 5.6).
    pub(crate) chosen: Vec<String>,
    summary: Sentences,
}

/// The words of the file.
pub(crate) fn words() -> &'static Words {
    static T: ByLang<Words> = ByLang::new();
    object(TextFile::Texts, "results_file", &T)
}

/// The sentences of the summary, `{axes}` and the numbers to be put in.
#[derive(Deserialize)]
struct Sentences {
    /// The most loaded pile, and the same where nobody has reckoned what it may carry.
    pile: String,
    pile_alone: String,
    settles: String,
    settles_even: String,
    column: String,
    slab: String,
    beam: String,
    /// All that lies on the house comes to the piles.
    weight: String,
    /// How long the frame takes to sway to and fro, `{x}` and `{y}` s, and what is said when it
    /// turns first (PR 6.1).
    sways: String,
    twists: String,
    /// Another program gives the same numbers.
    second: String,
}

/// A force that is nowhere this large is left out, kN and kN·m.
const SMALL: f64 = 1.0;

fn near(v: f64) -> Real {
    Real((v * 100.0).round() / 100.0 + 0.0)
}

/// A bar as it stands in the model.
struct Axis {
    points: [Xyz; 2],
    /// The sides of least y and of least z of its section: `mz` and `my` above zero stretch
    /// them.
    y: [i8; 3],
    z: [i8; 3],
}

fn opposite(v: [i8; 3]) -> [i8; 3] {
    v.map(|k| -k)
}

fn axes(p: &Project) -> BTreeMap<String, Axis> {
    let f = Frame::new(p);
    let mut out = BTreeMap::new();
    for b in &f.bars {
        let z = b.top - b.h / 2;
        let at = |t: i64| match b.seg.along_x {
            true => Xyz::new(t, b.seg.pos, z),
            false => Xyz::new(b.seg.pos, t, z),
        };
        let axis = Axis {
            points: [at(b.seg.lo), at(b.seg.hi)],
            y: if b.seg.along_x { [0, -1, 0] } else { [1, 0, 0] },
            z: [0, 0, -1],
        };
        out.insert(b.id.clone(), axis);
    }
    for c in &f.posts {
        let at = |z: i64| Xyz::new(c.at.0, c.at.1, z);
        let axis = Axis {
            points: [at(c.bottom), at(c.top)],
            y: [-1, 0, 0],
            z: [0, -1, 0],
        };
        out.insert(c.id.clone(), axis);
    }
    out
}

/// The numbers of one kind by the cases of the project, and their ends for strength.
struct Numbers {
    /// By the cases and then by the places.
    cases: Vec<Vec<Real>>,
    most: Vec<Real>,
    least: Vec<Real>,
}

/// The largest above and below zero of what `here` gives by rows for each of the places, with
/// the point of the place in space.
fn peaks<T: Copy>(
    ends: &Ends,
    places: &[T],
    here: impl Fn(T) -> Vec<f64>,
    at: impl Fn(T) -> Xyz,
) -> Vec<Peak> {
    let mut best: [Option<(f64, usize, T)>; 2] = [None, None];
    for &place in places {
        let [most, least] = ends.worst(&here(place));
        for (best, (size, end)) in best.iter_mut().zip([(most.0, most), (-least.0, least)]) {
            // Of two alike the first.
            if near(size).0 > 0.0 && best.is_none_or(|b| near(b.0).0 < near(size).0) {
                *best = Some((size, end.1, place));
            }
        }
    }
    let signed = best.into_iter().zip([1.0, -1.0]);
    let peak = signed.filter_map(|(best, sign)| {
        let (size, combination, place) = best?;
        Some(Peak {
            value: near(size * sign),
            at: at(place),
            combination: combination as u32,
        })
    });
    peak.collect()
}

fn numbers(ends: &Ends, rows: &[Vec<Real>], places: &[(usize, usize)]) -> Numbers {
    let mut out = Numbers {
        cases: vec![Vec::with_capacity(places.len()); ends.of.len()],
        most: Vec::with_capacity(places.len()),
        least: Vec::with_capacity(places.len()),
    };
    for &(i, j) in places {
        let here: Vec<f64> = rows.iter().map(|r| (r[i].0 + r[j].0) / 2.0).collect();
        for (to, v) in out.cases.iter_mut().zip(ends.whole(&here)) {
            to.push(near(v));
        }
        let (most, least) = ends.under(&ends.strength, &here);
        out.most.push(near(most));
        out.least.push(near(least));
    }
    out
}

/// How far places have moved by the cases, from what each has moved by rows.
fn moved(ends: &Ends, places: impl Iterator<Item = Vec<[f64; 3]>>) -> Vec<Vec<[Real; 3]>> {
    let mut out = vec![Vec::new(); ends.of.len()];
    for rows in places {
        let by: [Vec<f64>; 3] = [0, 1, 2].map(|k| {
            let here: Vec<f64> = rows.iter().map(|r| r[k]).collect();
            ends.whole(&here)
        });
        for (c, to) in out.iter_mut().enumerate() {
            to.push([0, 1, 2].map(|k| near(by[k][c])));
        }
    }
    out
}

fn bar(b: &BarForces, axis: &Axis, ends: &Ends, on: String) -> BarResult {
    let (places, free) = (b.places(true), b.places(false));
    // A place along the axis: its first point is the least, so this is along X, Y or up.
    let along = |at: Real| {
        let [from, to] = [axis.points[0], axis.points[1]].map(|q| [q.0 .0, q.1 .0, q.2 .0]);
        let length: i64 = (0..3).map(|k| to[k] - from[k]).sum();
        let far = at.0.round() as i64;
        let [x, y, z] = [0, 1, 2].map(|k| from[k] + (to[k] - from[k]) * far / length.max(1));
        Xyz::new(x, y, z)
    };
    let of = |what: ForceKind, side: [i8; 3], rows: &[Vec<Real>]| {
        let n = numbers(ends, rows, &places);
        let all = n.cases.iter().flatten().chain(&n.most).chain(&n.least);
        let something = all.into_iter().any(|v| v.0.abs() >= SMALL);
        something.then(|| ForceOf {
            what,
            side,
            cases: n.cases,
            most: n.most,
            least: n.least,
            peaks: peaks(
                ends,
                &free,
                |(i, j)| rows.iter().map(|r| (r[i].0 + r[j].0) / 2.0).collect(),
                |(i, _)| along(b.at_mm[i]),
            ),
        })
    };
    let (up, across) = (opposite(axis.z), opposite(axis.y));
    let forces = [
        of(ForceKind::Moment, axis.z, &b.my),
        of(ForceKind::Moment, axis.y, &b.mz),
        of(ForceKind::Shear, up, &b.vz),
        of(ForceKind::Shear, across, &b.vy),
        of(ForceKind::Axial, up, &b.n),
        of(ForceKind::Twist, up, &b.t),
    ];
    let at_mm: Vec<Real> = places.iter().map(|q| b.at_mm[q.0]).collect();
    BarResult {
        on,
        points: axis.points,
        free_mm: b.free_mm.clone(),
        forces: forces.into_iter().flatten().collect(),
        shift_mm: moved(ends, at_mm.iter().map(|at| b.moved_at(*at))),
        at_mm,
    }
}

fn slab(s: &SlabForces, top: i64, ends: &Ends, on: String) -> SlabField {
    let corner: BTreeMap<[u32; 2], u32> = s.corners.iter().copied().zip(0..).collect();
    let at = |i: u32, j: u32| corner.get(&[i, j]).copied().unwrap_or(0);
    let whole = |v: Real| v.0.round() as i64;
    let all: Vec<(usize, usize)> = (0..s.cells.len()).map(|i| (i, i)).collect();
    // The middles of the cells that count, and then the faces.
    let mut spots: Vec<(bool, usize)> = (0..s.cells.len())
        .filter(|i| !s.over.contains(&(*i as u32)))
        .map(|i| (false, i))
        .collect();
    spots.extend((0..s.faces.at.len()).map(|i| (true, i)));
    let place = |(face, i): (bool, usize)| {
        let [x, y] = if face {
            s.faces.at[i].map(|v| v.0)
        } else {
            let [a, b] = s.cells[i].map(|k| k as usize);
            [(&s.x_mm, a), (&s.y_mm, b)].map(|(line, k)| (line[k].0 + line[k + 1].0) / 2.0)
        };
        Xyz::new(x.round() as i64, y.round() as i64, top)
    };
    let of = |what: SlabMoment, rows: &[Vec<Real>], faces: &[Vec<Real>]| {
        let n = numbers(ends, rows, &all);
        let here = |(face, i): (bool, usize)| {
            let of = if face { faces } else { rows };
            of.iter().map(|r| r[i].0).collect()
        };
        MomentOf {
            what,
            cases: n.cases,
            most: n.most,
            least: n.least,
            peaks: peaks(ends, &spots, here, place),
        }
    };
    SlabField {
        on,
        points: s
            .corners
            .iter()
            .map(|[i, j]| Xyz::new(whole(s.x_mm[*i as usize]), whole(s.y_mm[*j as usize]), top))
            .collect(),
        cells: s
            .cells
            .iter()
            .map(|&[i, j]| [at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)])
            .collect(),
        over: s.over.clone(),
        moments: vec![
            of(SlabMoment::MomentX, &s.x, &s.faces.x),
            of(SlabMoment::MomentY, &s.y, &s.faces.y),
            of(SlabMoment::MomentXy, &s.xy, &s.faces.xy),
        ],
        shift_mm: moved(
            ends,
            (0..s.corners.len()).map(|i| s.moved.iter().map(|r| r[i].map(|v| v.0)).collect()),
        ),
    }
}

/// What the analysis says, in sentences: what is wrong first, then the few numbers of its
/// summary, then why to believe them.
fn summary(
    p: &Project,
    of: &RunOf,
    places: &BTreeMap<String, Place>,
    guid: &dyn Fn(&str) -> String,
) -> Vec<Said> {
    static T: ByLang<Words> = ByLang::new();
    let t = &object(TextFile::Texts, "results_file", &T).summary;
    let s = &of.results.summary;
    let mut out: Vec<Said> = Vec::new();
    for i in of.issues {
        let on = i.ids.first().filter(|id| places.contains_key(*id));
        out.push(Said {
            text: i.message.clone(),
            on: on.map(|id| guid(id)),
            bad: true,
        });
    }
    let mut say = |text: &str, on: Option<&str>, with: &[(&str, String)]| {
        let axes = on.map(|id| {
            let axes = places.get(id).and_then(|q| q.axes.clone());
            axes.unwrap_or_else(|| id.to_string())
        });
        let mut text = text.replace("{axes}", &axes.unwrap_or_default());
        for (key, v) in with {
            text = text.replace(&format!("{{{key}}}"), v);
        }
        out.push(Said {
            text,
            on: on.map(guid),
            bad: false,
        });
    };
    if let Some(q) = &s.pile {
        let mut with = vec![("t", num(q.t.0))];
        with.extend(q.allow_t.map(|t| ("allow", num(t.0))));
        let text = if q.allow_t.is_some() {
            &t.pile
        } else {
            &t.pile_alone
        };
        say(text, Some(q.id.as_str()), &with);
    }
    let (least, most) = (s.settles.least_mm, s.settles.most_mm);
    let even = if least == most {
        &t.settles_even
    } else {
        &t.settles
    };
    say(
        even,
        None,
        &[("least", num(least.0)), ("most", num(most.0))],
    );
    for (text, sag) in [(&t.slab, &s.slab), (&t.beam, &s.beam)] {
        if let Some(q) = sag {
            let with = [("mm", num(q.sag.mm.0)), ("limit", num(q.sag.limit_mm.0))];
            say(text, Some(&q.id), &with);
        }
    }
    if let Some(c) = &s.column {
        say(&t.column, Some(c.id.as_str()), &[("t", num(c.t.0))]);
    }
    // Snow that lies otherwise is the same snow: it stands in the place of what is counted here.
    let cases = p.loads.cases.iter().filter(|c| c.instead_of.is_none());
    let balance = |c: &LoadCase| of.results.balance.iter().find(|b| b.case == c.id);
    let kn: f64 = cases.filter_map(balance).map(|b| b.loads_kn.0).sum();
    say(
        &t.weight,
        None,
        &[("t", num((kn / G * 10.0).round() / 10.0))],
    );
    if let Some(sways) = &s.sways {
        let period = |s: &Sway| num2(s.period_s.0);
        let with = [("x", period(&sways.x)), ("y", period(&sways.y))];
        say(&t.sways, None, &with);
        if sways.twists_first {
            say(&t.twists, None, &[]);
        }
    }
    if let Some(second) = of.second.filter(|s| s.agrees() == Some(true)) {
        say(&t.second, None, &[("program", second.program.clone())]);
    }
    out
}

/// An analysis of a project, with what is said of it.
#[derive(Clone, Copy)]
pub struct RunOf<'a> {
    /// The name of its run.
    pub run: &'a str,
    pub results: &'a Results,
    pub forces: &'a Forces,
    /// What another program has found for the same house.
    pub second: Option<&'a Second>,
    /// What the check of the analysis has found wrong.
    pub issues: &'a [Issue],
}

/// The analysis of `p` for the model file `model`, whose elements `guid` names by their ids.
/// `None` when the files of the run are not of the loads of the project.
pub fn results_file(
    p: &Project,
    of: RunOf,
    model: ModelFile,
    guid: &dyn Fn(&str) -> String,
) -> Option<ResultsFile> {
    let RunOf {
        results, forces, ..
    } = of;
    let words = words();
    let norms = sikkatu_norms::package(p.meta.norm_package.as_str())?;
    let ends = Ends::new(&p.loads.cases, &forces.rows, norms)?;
    let f = Frame::new(p);
    let tops: BTreeMap<&str, i64> = (f.plates.iter().map(|s| (s.id.as_str(), s.top)))
        .chain(f.bars.iter().map(|b| (b.id.as_str(), b.top)))
        .collect();

    let combinations = combinations(norms, &p.loads.cases);
    let place_of = |id: &CmbId| combinations.iter().position(|c| &c.id == id);
    let mut checks: BTreeMap<&str, Vec<CheckOf>> = BTreeMap::new();
    let mut sag = |id, sag: &Option<Sag>| {
        let Some(s) = sag else { return };
        let z = tops.get(id).copied().unwrap_or(0);
        let under = s.combination.as_ref().and_then(place_of);
        checks.entry(id).or_default().push(CheckOf {
            what: "sag".to_string(),
            value: s.mm,
            limit: s.limit_mm,
            unit: "mm".to_string(),
            at: Some(Xyz::new(s.at.0 .0, s.at.1 .0, z)),
            span_mm: Some(s.span_mm),
            combination: under.map(|i| i as u32),
        });
    };
    results
        .beams
        .iter()
        .for_each(|b| sag(b.id.as_str(), &b.sag));
    results
        .slabs
        .iter()
        .for_each(|s| sag(s.id.as_str(), &s.sag));
    let head = |id: &str| {
        let pile = p.structure.piles.iter().find(|q| q.id.as_str() == id)?;
        Some((Xyz::new(pile.x_mm.0, pile.y_mm.0, pile.head_z_mm.0), pile))
    };
    for q in &results.piles {
        let Some(limit) = q.allow_kn else { continue };
        checks.entry(q.id.as_str()).or_default().push(CheckOf {
            what: "pile".to_string(),
            value: q.kn,
            limit,
            unit: "kN".to_string(),
            at: head(q.id.as_str()).map(|h| h.0),
            span_mm: None,
            combination: None,
        });
    }
    let places = places(p, guid);
    let summary = summary(p, &of, &places, guid);
    let elements = places.into_iter().map(|(id, place)| {
        let element = ElementResult {
            checks: checks.get(id.as_str()).cloned().unwrap_or_default(),
            axes: place.axes,
            storey: place.storey,
            id: id.clone(),
        };
        (guid(&id), element)
    });

    let axes = axes(p);
    let bars = forces.bars.iter().filter_map(|b| {
        let axis = axes.get(&b.id)?;
        Some(bar(b, axis, &ends, guid(&b.id)))
    });
    let slabs = forces.slabs.iter().filter_map(|s| {
        let top = tops.get(s.id.as_str())?;
        Some(slab(s, *top, &ends, guid(&s.id)))
    });
    let piles = forces.piles.iter().filter_map(|q| {
        let (at, pile) = head(q.id.as_str())?;
        let by = [&q.x, &q.y, &q.up].map(|rows| {
            let rows: Vec<f64> = rows.iter().map(|v| v.0).collect();
            ends.whole(&rows)
        });
        let cases = 0..ends.of.len();
        Some(PileBack {
            on: guid(q.id.as_str()),
            at,
            kn: cases
                .clone()
                .map(|c| [0, 1, 2].map(|k| near(by[k][c])))
                .collect(),
            down_mm: cases
                .map(|c| near(by[2][c] / pile.k_v_kn_per_mm.value.0))
                .collect(),
        })
    });
    Some(ResultsFile {
        format: FORMAT.into(),
        version: version_of(&p.loads.cases),
        model,
        project: ProjectOf {
            uuid: p.meta.uuid.as_str().to_string(),
            title: p.meta.title.as_str().to_string(),
        },
        run: of.run.to_string(),
        language: sikkatu_model::lang::current().tag().to_string(),
        units: Units::default(),
        names: words.names.clone(),
        notes: words.notes.clone(),
        summary,
        cases: p.loads.cases.iter().map(case_of).collect(),
        combinations,
        elements: elements.collect(),
        bars: bars.collect(),
        slabs: slabs.collect(),
        piles: piles.collect(),
        design: None,
    })
}
