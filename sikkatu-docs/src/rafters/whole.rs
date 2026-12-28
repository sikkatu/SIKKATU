// SPDX-License-Identifier: AGPL-3.0-or-later
//! The frame of a roof as a whole, seen from above one corner of the house: what every other
//! sheet shows a part of. The battens are left out, they would hide the rest.

use std::collections::BTreeMap;

use sikkatu_model::rafters::{bodies, Brace, Made, PartKind};
use sikkatu_model::solid::{add, around, cross, scale, sub, unit, Solid};

use super::house::{side, House, Side};
use super::notes::{clear, Aimed};
use super::words::words;
use super::Page;
use crate::paper::{note_reach, sheets, Ink, Note, Paper, P2};
use crate::view::{look, Eye, Seen};

/// Where one stands: more along x than along y, so that no hip is seen end on.
const FROM: P2 = [-0.42, -0.9];
/// Between the frame and its notes, and the room those need, millimetres of paper.
const TO_NOTES: f64 = 10.0;
const NOTES: f64 = 74.0;

/// What is told, in this order where two are at one height.
const TOLD: [PartKind; 11] = [
    PartKind::Ridge,
    PartKind::Rafter,
    PartKind::Edge,
    PartKind::Jack,
    PartKind::Hip,
    PartKind::Valley,
    PartKind::Purlin,
    PartKind::Post,
    PartKind::Girder,
    PartKind::Plate,
    PartKind::Brace,
];

/// Of a house with wings: before its inner corner, where the valley is.
fn from(h: &House) -> P2 {
    let inner = |along_x: bool| h.sides.iter().find(|s| !s.outer && s.along_x == along_x);
    let out = |s: Option<&Side>| s.map(|s| -s.inwards.signum());
    match (out(inner(false)), out(inner(true))) {
        (Some(x), Some(y)) => [FROM[0].abs() * x, FROM[1].abs() * y],
        _ => FROM,
    }
}

/// A member at this scale is as wide and as high as it is, no more.
fn plain(m: &Made) -> Made {
    Made {
        n: 1,
        b_mm: side(m),
        h_mm: m.h_mm,
        t_mm: None,
        flange_mm: None,
        tube: false,
        name: None,
    }
}

/// The concrete at the top of the house: beams of one height that meet are one body.
fn concrete(h: &House) -> Vec<Solid> {
    let mut by: BTreeMap<[i64; 2], Vec<[f64; 4]>> = BTreeMap::new();
    for b in &h.beams {
        // Over a corner they go on to the outer faces.
        let half = b.wide / 2.0;
        let (lo, hi, u, v) = (b.lo - half, b.hi + half, b.pos - half, b.pos + half);
        let plan = if b.along_x {
            [lo, u, hi, v]
        } else {
            [u, lo, v, hi]
        };
        by.entry([b.top as i64, b.deep as i64])
            .or_default()
            .push(plan);
    }
    let one = |([top, deep], all): (&[i64; 2], &Vec<[f64; 4]>)| {
        let z = [(top - deep) as f64, *top as f64];
        let mut out = Solid::default();
        for [x0, y0, x1, y1] in all {
            out.faces
                .extend(Solid::upright([*x0, *y0, z[0]], [*x1, *y1, z[1]]).faces);
        }
        for ring in around(all) {
            for (i, a) in ring.iter().enumerate() {
                let b = ring[(i + 1) % ring.len()];
                out.edges
                    .extend(z.map(|z| [[a[0], a[1], z], [b[0], b[1], z]]));
                out.edges.push(z.map(|z| [a[0], a[1], z]));
            }
        }
        out
    };
    by.iter().map(one).collect()
}

/// A strap flat on the tops of the rafters.
fn strap(h: &House, b: &Brace, made: &Made) -> Solid {
    let [a, c] = [b.a, b.b].map(|p| p.map(|v| v as f64));
    let along = if h.ridge_along_x() {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let way = unit(sub(c, a));
    let out = unit(cross(way, along));
    let out = if out[2] < 0.0 { scale(out, -1.0) } else { out };
    let side = scale(unit(cross(out, way)), made.b_mm * f64::from(made.n) / 2.0);
    let ring = [sub(a, side), sub(c, side), add(c, side), add(a, side)];
    Solid::pushed(&ring, scale(out, made.h_mm))
}

/// A point of the body `n` that is seen, as far to the right and as well inside it as can be.
pub fn point_of(seen: &Seen, eye: &Eye, body: &Solid, n: usize) -> Option<P2> {
    let shown = |p: P2| seen.front(p).is_some_and(|f| f.0 == n);
    let (mut best, mut most) = (None, f64::MIN);
    for face in &body.faces {
        let ring: Vec<P2> = face.iter().map(|p| eye.flat(*p)).collect();
        let sum = ring
            .iter()
            .fold([0.0; 2], |s, p| [s[0] + p[0], s[1] + p[1]]);
        let mid = sum.map(|v| v / ring.len() as f64);
        // From the middle of the face to each of its corners.
        for q in &ring {
            for k in [0.0, 0.2, 0.4, 0.6, 0.8] {
                let p = [0, 1].map(|i| mid[i] + (q[i] - mid[i]) * k);
                if p[0] > most && shown(p) {
                    (best, most) = (Some(p), p[0]);
                }
            }
        }
    }
    best
}

/// The sheet of the whole frame.
pub fn page(h: &House) -> Result<Page, String> {
    let w = words();
    let eye = Eye::aslant([0.0; 3], from(h));
    let mut all = concrete(h);
    let beams = all.len();
    all.extend(h.pillars.iter().map(|q| {
        let ([x0, y0, x1, y1], [z0, z1]) = (q.plan, q.z);
        Solid::upright([x0, y0, z0], [x1, y1, z1])
    }));
    let cast = all.len();
    let mut told: Vec<(PartKind, String, String)> = Vec::new();
    // The straps over a timber roof are of steel, they alone.
    let mut steel: Vec<bool> = Vec::new();
    for (m, part) in h.members().filter(|(_, q)| q.kind != PartKind::Batten) {
        for b in bodies(m, &plain(&part.made)) {
            all.push(b);
            told.push((part.kind, m.mark.clone(), w.made(&part.made)));
            steel.push(part.made.t_mm.is_some());
        }
    }
    for b in &h.f.braces {
        let Some(part) = h.f.parts.iter().find(|p| p.mark == b.mark) else {
            continue;
        };
        all.push(strap(h, b, &part.made));
        told.push((PartKind::Brace, b.mark.clone(), w.made(&part.made)));
        steel.push(true);
    }
    let seen = look(&all, &eye, None, 0.0);
    let ends = seen.strokes.iter().flat_map(|s| [s.a, s.b]);
    let [x0, y0, x1, y1] = ends.fold(
        [f64::MAX, f64::MAX, f64::MIN, f64::MIN],
        |[a, b, c, d], [x, y]| [a.min(x), b.min(y), c.max(x), d.max(y)],
    );
    let [l, b, _, _] = sheets().margins_mm;
    let room = super::room();
    let title = sheets().title_mm;
    // As large as there is room for it over the title block: seen so it has no scale.
    let k = ((x1 - x0) / (room[0] - TO_NOTES - NOTES)).max((y1 - y0) / (room[1] - title[1] - 6.0));
    let k = k.ceil().max(1.0);
    let mut paper = Paper::new(k)?;
    // The frame with its notes in the middle of what is over the title block.
    let need = [(x1 - x0) + (TO_NOTES + NOTES) * k, y1 - y0];
    let spare = [
        room[0] * k - need[0],
        (room[1] - title[1] - 2.0) * k - need[1],
    ];
    let corner = [
        x0 - spare[0] / 2.0 - (l + 3.0) * k,
        y0 - spare[1] / 2.0 - (b + title[1] + 4.0) * k,
    ];
    for s in &seen.strokes {
        let layer = match s.of.checked_sub(cast) {
            None => "CONC",
            Some(i) if steel[i] => "STEEL",
            _ => "TIMBER",
        };
        paper.line(s.a, s.b, layer, Ink::Seen);
    }
    // Each at the one that is farthest to the right, or at another one just like that, where the
    // lines to them would cross.
    let mut notes: Vec<Aimed> = Vec::new();
    let mut tell = |mut at: Vec<P2>, [over, under]: [String; 2]| {
        at.sort_by(|a, b| b[0].total_cmp(&a[0]));
        let mut at = at.into_iter();
        notes.extend(at.next().map(|first| Aimed {
            note: Note {
                at: first,
                up: 0.0,
                over,
                under,
            },
            others: at.collect(),
        }));
    };
    let point = |n: usize| point_of(&seen, &eye, &all[n], n);
    for kind in TOLD {
        let own = told.iter().enumerate().filter(|(_, t)| t.0 == kind);
        let own: Vec<(P2, &str, &str)> = own
            .filter_map(|(i, t)| Some((point(cast + i)?, &*t.1, &*t.2)))
            .collect();
        let Some((_, mark, made)) = own.iter().max_by(|a, b| a.0[0].total_cmp(&b.0[0])) else {
            continue;
        };
        let alike = own.iter().filter(|o| o.1 == *mark).map(|o| o.0);
        let name = format!("{} {mark}", w.part(kind, h.f.material));
        tell(alike.collect(), [name, (*made).to_string()]);
    }
    tell(
        (0..beams).filter_map(point).collect(),
        w.told("concrete", &[]),
    );
    let notes = clear(notes, x1 + TO_NOTES * k, &[], k).into_iter();
    let notes: Vec<Note> = notes.map(|n| n.note).collect();
    paper.notes(&notes, x1 + TO_NOTES * k, true);
    debug_assert!(note_reach(&notes, k).is_some());
    Ok(Page {
        name: "whole".into(),
        title: w.head("whole"),
        paper,
        format: "A3",
        corner,
        aslant: true,
    })
}
