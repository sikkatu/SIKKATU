// SPDX-License-Identifier: AGPL-3.0-or-later
//! The bars of the stairs where they lie (PR 5.3).
//!
//! A flight with its landing is a plate that is bent. A bar that is pulled goes round a bend
//! only when it is pressed into the concrete there; where it would be pulled out of it, it goes
//! straight on to the other face, and another one begins beside it. So the bars along the bottom
//! of a flight go up into its upper landing or into the floor, and those of a landing begin
//! there anew; along the top it is the other way about.

use sikkatu_model::catalog::{flights, STAIR_WAIST_MM};
use sikkatu_model::rebar::Role;
use sikkatu_model::{Project, Stair, StairHand, StairKind, StairStart, Xy};

use crate::net::Net;
use crate::practice::practice;
use crate::rod::{plus, radius, times, P3};
use crate::yard::{Row, Yard};

/// What the bars of a stair are.
#[derive(Clone, Copy, Debug)]
pub struct Bars {
    /// Along the bottom of its flights.
    pub along: Net,
    /// Along their top and across them.
    pub net: Net,
    /// The concrete over the bars at both faces.
    pub cover: f64,
    /// The mandrels of the two.
    pub mandrels: [f64; 2],
}

/// A part of a flight along its way.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Part {
    /// So many risers.
    Steps(u32),
    /// A landing so long.
    Landing(f64),
}

/// A flight with the landings it goes on in, a strip of the stair from one support to the other.
struct Strip {
    /// Where it begins on the plan, the way it goes and the way across it, to the left.
    from: [f64; 2],
    along: P3,
    left: P3,
    long: f64,
    wide: f64,
    /// The height it begins at.
    low: f64,
    parts: Vec<Part>,
    /// The bars across its landings go over all of the stair: from where, and how far. None
    /// where those of another strip do.
    landing: Option<[f64; 2]>,
}

/// The floors a stair stands on and goes up to.
#[derive(Clone, Copy, Debug)]
pub struct Floors {
    /// The top of the concrete under the first step, and how thick it is.
    pub foot: [f64; 2],
    /// How high the bars along X and along Y lie near the top of the floor above.
    pub above: [f64; 2],
}

/// The strips of a stair as the model draws them, and how high and how deep its steps are.
fn strips(p: &Project, s: &Stair) -> Option<(Vec<Strip>, [f64; 2])> {
    let level = |id| {
        let l = p.levels.iter().find(|l| &l.id == id);
        l.map(|l| l.elevation_mm.0)
    };
    let (low, high) = (level(&s.from)?, level(&s.to)?);
    let count = flights(s.kind, s.risers, high - low);
    let rise = (high - low) as f64 / f64::from(s.risers.max(1));
    let tread = s.tread_mm.0 as f64;
    let wide = s.width_mm.0 as f64;
    let xy = |q: &Xy| [q.0 .0 as f64, q.1 .0 as f64];
    let ([x0, y0], [x1, y1]) = (xy(&s.rect.min), xy(&s.rect.max));
    let (x, y) = ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
    let back = |v: P3| times(v, -1.0);
    // The way up the first flight, the corner on its right hand, how long the stair is and how
    // wide.
    let (run, corner, long, side) = match s.start_or_default() {
        StairStart::XMin => (x, [x0, y0], x1 - x0, y1 - y0),
        StairStart::XMax => (back(x), [x1, y1], x1 - x0, y1 - y0),
        StairStart::YMin => (y, [x1, y0], y1 - y0, x1 - x0),
        StairStart::YMax => (back(y), [x0, y1], y1 - y0, x1 - x0),
    };
    let left = [-run[1], run[0], 0.0];
    let at = |a: f64, b: f64| [0usize, 1].map(|k| corner[k] + run[k] * a + left[k] * b);
    let first = match s.hand_or_default() {
        StairHand::Right => 0.0,
        StairHand::Left => side - wide,
    };
    let strip = |from, along, left, low, parts, landing| Strip {
        from,
        along,
        left,
        long,
        wide,
        low,
        parts,
        landing,
    };
    let low = low as f64;
    let all = match s.kind {
        StairKind::Straight => {
            let mut parts = Vec::new();
            for (i, n) in count.iter().enumerate() {
                if i > 0 {
                    parts.push(Part::Landing(wide));
                }
                parts.push(Part::Steps(*n));
            }
            let over = Some([0.0, wide]);
            vec![strip(at(0.0, first), run, left, low, parts, over)]
        }
        StairKind::UShape => {
            let [n, m] = [*count.first()?, *count.get(1)?];
            let landing = Part::Landing(long - f64::from(n - 1) * tread);
            let second = side - first;
            vec![
                strip(
                    at(0.0, first),
                    run,
                    left,
                    low,
                    vec![Part::Steps(n), landing],
                    Some([-first, side]),
                ),
                strip(
                    at(long, second),
                    back(run),
                    back(left),
                    low + f64::from(n) * rise,
                    vec![landing, Part::Steps(m)],
                    None,
                ),
            ]
        }
    };
    Some((all, [rise, tread]))
}

/// A line in the upright plane of a strip: along it and up.
type Line = Vec<[f64; 2]>;

/// Bars across a strip, one after another from a place along a way.
struct Across {
    from: [f64; 2],
    along: [f64; 2],
    places: Vec<f64>,
    landing: bool,
}

/// A bar along a strip: how many thicknesses beside the first ones it lies, as short as it may
/// be, and how much longer its ends may be.
struct Along {
    beside: f64,
    line: Line,
    room: [f64; 2],
}

/// The bars of a strip.
#[derive(Default)]
struct Drawn {
    /// Along its bottom and along its top.
    bottom: Vec<Along>,
    top: Vec<Along>,
    across: Vec<Across>,
}

/// The places of bars over a length, no farther apart than `step`.
fn evenly(long: f64, step: f64) -> Vec<f64> {
    let gaps = (long / step - 1e-9).ceil().max(1.0);
    let of = |i: u32| long * f64::from(i) / gaps;
    (0..=gaps as u32).map(of).collect()
}

/// How the bars go along a strip whose steps are so high and so deep.
fn drawn(s: &Strip, b: &Bars, floors: &Floors, [rise, tread]: [f64; 2]) -> Drawn {
    /// How far a bar goes on in a floor, and how much farther it may; how much longer an end
    /// that is turned from one face to the other may be, mm.
    const ON: f64 = 340.0;
    const MORE: f64 = 100.0;
    const LEG: f64 = 50.0;
    let ribs = practice().spacer_mm.ribs;
    let waist = STAIR_WAIST_MM as f64;
    let step = b.net.step as f64;
    let k = rise / tread;
    let slant = (1.0 + k * k).sqrt();
    // From a face to the middles of the bars along it.
    let [thick, thin] = [b.along.d, b.net.d].map(|d| ribs * d as f64);
    let (low, high) = (b.cover + thick / 2.0, b.cover + thin / 2.0);
    // How far past the edge of the stair the bars of a landing go into the wall that bears it.
    let past = practice().net.bearing_mm - b.cover - thick / 2.0;
    let last = s.parts.len() - 1;
    let mut out = Drawn::default();
    let (mut at, mut z) = (0.0, s.low);
    // The bars that are being drawn, and the room at their starts.
    let (mut bottom, mut top): (Line, Line) = Default::default();
    let mut begin = [0.0; 2];
    let along = |beside: f64, line: &mut Line, room: [f64; 2]| Along {
        beside,
        line: std::mem::take(line),
        room,
    };
    for (i, part) in s.parts.iter().enumerate() {
        match part {
            Part::Steps(n) => {
                let (run, up) = (f64::from(n - 1) * tread, z + f64::from(*n) * rise);
                // The two lines of its bars, and where each is at a height.
                let lines = [z - waist + low * slant, z - high * slant];
                let height = |line: usize, u: f64| lines[line] + (u - at) * k;
                let place = |line: usize, v: f64| at + (v - lines[line]) / k;
                if i == 0 {
                    // Out of the floor it stands on; those of the bottom turn along it.
                    let deep = floors.foot[0] - floors.foot[1].min(waist) + b.cover + thick;
                    let foot = place(0, deep);
                    bottom = vec![[foot - ON, deep], [foot, deep]];
                    top = vec![[place(1, deep), deep]];
                    begin = [MORE, 0.0];
                } else {
                    // Those of the bottom of the landing go round the bend: they are pressed
                    // into it. Those of its top go on to the other face, and new ones come out
                    // of its bottom.
                    let under = z - waist + low;
                    bottom.push([place(0, under), under]);
                    top.push([place(0, z - high), z - high]);
                    out.top.push(along(3.0, &mut top, [begin[1], 0.0]));
                    let deep = under + thick;
                    top = vec![[place(1, deep), deep]];
                    begin[1] = 0.0;
                }
                // Up to the other face of the landing or, under the net, of the floor above;
                // there those of the top lie among the bars that go the same way.
                let floor = i == last;
                let along_x = s.along[0].abs() > 0.5;
                let over = if floor {
                    floors.above[usize::from(!along_x)]
                } else {
                    up - high
                };
                let face = if floor {
                    floors.above[0].min(floors.above[1]) - 1.5 * (thick + thin) / 2.0 - 1.0
                } else {
                    up - high
                };
                bottom.push([place(0, face), face]);
                out.bottom.push(along(0.0, &mut bottom, [begin[0], 0.0]));
                begin[0] = 0.0;
                top.push([place(1, over), over]);
                if floor {
                    top.push([s.long.max(at + run) + ON, over]);
                    out.top.push(along(2.0, &mut top, [begin[1], MORE]));
                }
                // Across it, inside of these.
                for (line, inward) in [(0, (thick + thin) / 2.0), (1, -thin)] {
                    // Not in the floor it stands on.
                    let from = place(line, z + 2.0 * b.cover).max(at);
                    let from = if i == 0 { from } else { at };
                    let long = (at + run - from) * slant;
                    out.across.push(Across {
                        from: [
                            from - inward * k / slant,
                            height(line, from) + inward / slant,
                        ],
                        along: [1.0 / slant, k / slant],
                        places: evenly(long, step),
                        landing: false,
                    });
                }
                (at, z) = (at + run, up);
            }
            Part::Landing(long) => {
                let (under, over) = (z - waist + low, z - high);
                // The bars of its two faces turn to the other face where it ends.
                let turned = [over - 2.0 * thin - LEG, under + 2.0 * thin + LEG];
                if i == 0 {
                    begin = [LEG; 2];
                    bottom = vec![[at - past, turned[0]], [at - past, under]];
                    let u = at - past + thick;
                    top = vec![[u, turned[1]], [u, over]];
                } else {
                    // At its front down into the flight under it.
                    let front = at + low;
                    let down = under - rise + low * (slant - 1.0) + 2.0 * thick;
                    bottom = vec![[front, down], [front, under]];
                }
                let edge = b.cover + 2.0 * thick + thin;
                for z in [under + (thick + thin) / 2.0, over - thin] {
                    out.across.push(Across {
                        from: [at + edge, z],
                        along: [1.0, 0.0],
                        places: evenly(long - 2.0 * edge, step),
                        landing: true,
                    });
                }
                at += long;
                if i == last {
                    bottom.extend([[at + past, under], [at + past, turned[0]]]);
                    out.bottom.push(along(1.0, &mut bottom, [begin[0], LEG]));
                    let u = at + past - thick;
                    top.extend([[u, over], [u, turned[1]]]);
                    out.top.push(along(2.0, &mut top, [begin[1], LEG]));
                }
            }
        }
    }
    out
}

/// Lays the bars of a stair.
pub fn lay(yard: &mut Yard, p: &Project, s: &Stair, b: &Bars, floors: &Floors) {
    let Some((strips, step)) = strips(p, s) else {
        return;
    };
    let ribs = practice().spacer_mm.ribs;
    let own = &practice().bars;
    for strip in &strips {
        let d = drawn(strip, b, floors, step);
        let put = |[u, z]: [f64; 2], v: f64| -> P3 {
            let [x, y] = strip.from;
            plus([x, y, z], plus(times(strip.along, u), times(strip.left, v)))
        };
        let beside = ribs * b.along.d.max(b.net.d) as f64 + 1.0;
        for (net, mandrel, lines) in [
            (b.along, b.mandrels[0], &d.bottom),
            (b.net, b.mandrels[1], &d.top),
        ] {
            let edge = b.cover + ribs * net.d as f64 / 2.0;
            for a in lines {
                let bars = Row {
                    room: a.room,
                    part: s.id.as_str(),
                    role: Role::Flight,
                    d: net.d,
                    r: radius(net.d as f64, mandrel),
                    along: strip.left,
                    most: 2.0 * own.aside_mm,
                };
                let line = a.line.iter().map(|q| put(*q, edge + a.beside * beside));
                let wide = strip.wide - 2.0 * edge - 3.0 * beside;
                bars.lay(
                    yard,
                    &line.collect::<Vec<P3>>(),
                    &evenly(wide, net.step as f64),
                );
            }
        }
        // Those across a flight follow one another up its slope; those across a landing go over
        // all of the stair.
        for a in &d.across {
            let [from, wide] = match (a.landing, strip.landing) {
                (true, Some(over)) => over,
                (true, None) => continue,
                (false, _) => [0.0, strip.wide],
            };
            const LESS: f64 = 15.0;
            let bars = Row {
                room: [LESS; 2],
                part: s.id.as_str(),
                role: Role::FlightAcross,
                d: b.net.d,
                r: 0.0,
                along: plus(times(strip.along, a.along[0]), [0.0, 0.0, a.along[1]]),
                most: 2.0 * own.aside_mm,
            };
            let ends = [from + b.cover + LESS, from + wide - b.cover - LESS];
            bars.lay(yard, &ends.map(|v| put(a.from, v)), &a.places);
        }
    }
}
