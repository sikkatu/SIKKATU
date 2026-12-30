// SPDX-License-Identifier: AGPL-3.0-or-later
//! `loads.build`: the loads the house is analysed under, by cases (PR 4.3).
//!
//! `lc-1` is the frame itself, `lc-2` what stands on it for good (floors, ceilings, walls,
//! stairs, the soil on the caps), `lc-3` the roof, `lc-4` people and furniture, `lc-5` who
//! mends the roof or the snow on it, whichever is more. A case holds loads on the elements
//! of the frame: an area of a slab, a stretch of a beam, a column, a point. The solver
//! makes forces at nodes of them.
//!
//! * Everything is weighed once, by the body the IFC draws. A slab weighs over its whole
//!   contour; a beam what hangs under the slab, from face to face of the columns and beams
//!   that hold it; a column all but what the slabs took. A wall is the body between the
//!   parts of the frame (`sikkatu_model::extent`) without its openings, plus the doors and
//!   windows in them; it rests on what is right under it: the beam along it, the slab, a
//!   grade beam, the raft. A stair is its flights and landings.
//! * A floor and what is on it count by the contours of the rooms, along the axes of their
//!   walls; a ceiling hangs under the whole slab.
//! * The rafters of a pitched roof lie along the slope from beam to beam and reach out over
//!   the eaves: each beam gets its share by the lever. What reaches out sideways beyond the
//!   last beams comes to their ends. A flat roof lies on its slab.
//! * At a hip the rafters grow shorter to the corner and end on one along the hip (PR 5.7).
//!   That one lies on the column of the corner and on every beam it crosses under the roof;
//!   its top leans on that of the opposite one, as in a pyramid, or on the rafters across the
//!   end of the ridge, which take what comes there to their beams.
//! * Half of a flight stands on the floor it starts from and half hangs on the floor it
//!   comes to. The landing of a U-shaped stair stands on posts on the lower floor.
//! * The floor of the lowest storey between separate caps lies on the ground, and so do the
//!   walls and the stair on it that no grade beam carries: they are not in the cases, their
//!   weight is in the report.
//! * What lies on the slab of a terrace on a roof (PR 5.7) is its screed, its insulation and its
//!   paving ([`sikkatu_model::terrace`]); its parapet stands on it. Snow drifts there to the wall of
//!   the house and to the parapet. Water that stands there when the drains are stopped is a case of
//!   its own, in place of the people: nobody walks in it.
//! * A heavy thing of the user (PR 4.8) presses on the slab under it, evenly over the place it
//!   covers; people and furniture stay there too. What lies over a whole roof comes down
//!   as the roof does. All of them are in `lc-2`: they stand there for good.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use sikkatu_geom::{intersection, without, Poly, Pt};
use sikkatu_model::catalog::{flights, STAIR_WAIST_MM};
use sikkatu_model::extent::{line_inside, slab_parts, wall_pieces, Piece};
use sikkatu_model::landing::{self, Foot, POST_MM};
use sikkatu_model::lang::{current, num, num2, object, ByLang, TextFile};
use sikkatu_model::roof::EdgeKind;
use sikkatu_model::terrace;
use sikkatu_model::things::{over_roofs, Nowhere};
use sikkatu_model::units::poly;
use sikkatu_model::{
    cmp_ids, content_hash, lib_loads_hash, site_loads_hash, FootingKind, Heaviest, Lang, LcId,
    Load, LoadCase, LoadPer, LoadValue, LoadWhat, Loads, LoadsBuiltFrom, Masonry, MatId, Mm,
    Origin, Pile, Project, Real, Roof, RoofKind, RoomKind, Side, Stair, StairHand, StairKind,
    StairStart, Thing, ThingKind, Xy, Xyz,
};
use sikkatu_norms::weights::{weights, Laid, G};
use sikkatu_norms::{CaseSpec, NormPackage, Source};

use crate::down::way_down;
use crate::facings::rests;
use crate::frame::{
    chords, clip, kn_mm3, level, net, rect, ring_poly, xy, Frame, Plate, PlateKind, Post,
};
use crate::map::{hung_kg_m2, Seg};
use crate::place::{snow_of, SnowHere};
use crate::rules::struct_rules;
use crate::snow::{most, snow_ways, Lies, OnRoofs, Patch};
use crate::things::{homeless, over, standing};
use crate::walls::{build_walls, plastered};

/// Why there are no loads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoLoads {
    /// The project has no frame.
    NoFrame,
    /// Nobody has said how much snow falls where the house stands.
    Snow,
    /// These walls, rooms, stairs and roofs have no part of the frame under them.
    OnNothing(Vec<String>),
    /// These things of the user have no place in the plan.
    NoPlace(Vec<(String, Nowhere)>),
}

/// What the loads add up to besides their cases.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct LoadsReport {
    /// The concrete of the frame and the foundation without the piles.
    pub concrete_m3: f64,
    /// What stands on the ground beside the foundation, kN.
    pub ground_kn: f64,
    /// The snow on the ground the roof was loaded by, kPa; none where no snow falls.
    pub snow_kpa: Option<f64>,
}

/// The texts of the loads (`data/texts_<lang>.json`, object `loads`).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Texts {
    /// The names of the cases by their ids, of `lc-5` with snow, of the same where the snow may
    /// lie otherwise, and of the snow the wind has carried to a side of the house.
    cases: BTreeMap<String, String>,
    /// The name of the case of the water on terraces, and what is said of its depth: `{mm}` over
    /// the drain, `{head}` over the foot of the overflow.
    water_case: String,
    water: String,
    snow_case: String,
    snow_even_case: String,
    snow_more_case: BTreeMap<String, String>,
    /// The layers of `data/loads.json` by their keys.
    layers: BTreeMap<String, String>,
    layer_mm: String,
    concrete: String,
    /// Of a wall whose density holds its plaster, and of any other.
    wall: String,
    wall_bare: String,
    /// A layer before a wall that hangs on it, and one that stands by itself.
    wall_before: String,
    wall_facing: String,
    stair: String,
    soil: String,
    people: String,
    repair: String,
    snow: String,
    snow_region: String,
    snow_wall: String,
    snow_valley: String,
    /// On the slope the wind carries it to and on the one it carries it from: `{times}`.
    snow_more: String,
    snow_less: String,
    /// A thing of the user: `{name}`, `{kg}`, its sides `{w}` and `{d}` in metres; one over a
    /// whole roof by the square metre of it.
    thing: String,
    thing_over: String,
    /// The words of the user it was said with.
    said: String,
    own_data: String,
    own_assumption: String,
}

/// The name of the program in the lists of documents: a number it takes itself.
const OWN: &str = "Sikkatu";

fn texts() -> &'static Texts {
    static T: ByLang<Texts> = ByLang::new();
    object(TextFile::Texts, "loads", &T)
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

/// The weight of the water on a terrace whose drains are stopped, kPa: as deep everywhere as it is
/// over the drain.
fn water_kpa(s: &sikkatu_model::Space, sky: &sikkatu_model::OpenSky) -> f64 {
    G * terrace::water_mm(s, sky) as f64 / 1000.0
}

/// The normal of a ring of points in space, all of them counted, so that no three in line
/// spoil it.
fn normal(points: &[sikkatu_model::Xyz]) -> [f64; 3] {
    let p = |i: usize| {
        let a = &points[i % points.len()];
        [a.0 .0 as f64, a.1 .0 as f64, a.2 .0 as f64]
    };
    let mut n = [0.0f64; 3];
    for i in 0..points.len() {
        let (a, b) = (p(i), p(i + 1));
        n[0] += (a[1] - b[1]) * (a[2] + b[2]);
        n[1] += (a[2] - b[2]) * (a[0] + b[0]);
        n[2] += (a[0] - b[0]) * (a[1] + b[1]);
    }
    n
}

/// The square metre of a slope by the square metre of its plan: the length of the normal
/// of the plane by its height.
pub(crate) fn slope_of(points: &[sikkatu_model::Xyz]) -> f64 {
    let n = normal(points);
    if n[2] == 0.0 {
        return 1.0;
    }
    (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt() / n[2].abs()
}

/// What a roof weighs by the square metre of its plan, kPa; of a flat one what lies on the
/// slab.
pub(crate) fn on_roof(r: &Roof) -> f64 {
    let slope = r.planes.first().map_or(1.0, |q| slope_of(&q.points));
    weights().roof(r.kind).kpa() * slope
}

/// The flights and the landing of a stair in its rectangle: `at` runs up the first flight
/// from the side of its first riser, `across` to the left of one who faces up it from the
/// right side of the rectangle.
struct StairBody {
    /// From, to along the run, the band across it, the weight and the area in plan.
    flights: Vec<StairPart>,
    /// The landings: of a U-shaped stair the one at the far end.
    landings: Vec<StairPart>,
    len: f64,
}

struct StairPart {
    at: [f64; 2],
    across: [f64; 2],
    /// How high over the lower floor one walks at the two ends of `at`.
    high: [f64; 2],
    /// The mean thickness of its concrete, straight down.
    concrete_mm: f64,
}

impl StairPart {
    fn area(&self) -> f64 {
        (self.at[1] - self.at[0]) * (self.across[1] - self.across[0])
    }

    fn mid(&self) -> f64 {
        (self.at[0] + self.at[1]) / 2.0
    }
}

/// The parts of a stair; `None` where a storey is missing.
fn stair_body(p: &Project, s: &Stair) -> Option<StairBody> {
    let rise = level(p, &s.to)?.elevation_mm.0 - level(p, &s.from)?.elevation_mm.0;
    let n = flights(s.kind, s.risers, rise);
    let step = rise as f64 / f64::from(s.risers.max(1));
    let (tread, width) = (s.tread_mm.0 as f64, s.width_mm.0 as f64);
    let along_x = matches!(s.start_or_default(), StairStart::XMin | StairStart::XMax);
    let (w, d) = (
        (s.rect.max.0 .0 - s.rect.min.0 .0) as f64,
        (s.rect.max.1 .0 - s.rect.min.1 .0) as f64,
    );
    let (len, side) = if along_x { (w, d) } else { (d, w) };
    let right = s.hand_or_default() == StairHand::Right;
    let first = if right {
        [0.0, width]
    } else {
        [side - width, side]
    };
    let waist = STAIR_WAIST_MM as f64;
    // The steps fill half a riser over the waist; at its foot the waist ends on the floor.
    let foot = waist * waist * tread / step.max(1.0) / 2.0;
    let flight = |at: [f64; 2], across: [f64; 2], high: [f64; 2]| StairPart {
        at,
        across,
        high,
        concrete_mm: waist + step / 2.0 - foot / (at[1] - at[0]).max(1.0),
    };
    let landing = |at: [f64; 2], across: [f64; 2], high: f64| StairPart {
        at,
        across,
        high: [high; 2],
        concrete_mm: waist,
    };
    let run = |k: u32| f64::from(k.saturating_sub(1)) * tread;
    let up = |k: u32| f64::from(k) * step;
    Some(match s.kind {
        StairKind::Straight => {
            let (mut a, mut z) = (0.0, 0.0);
            let (mut rising, mut flat) = (Vec::new(), Vec::new());
            for (i, &k) in n.iter().enumerate() {
                if i > 0 {
                    flat.push(landing([a, a + width], first, z));
                    a += width;
                }
                rising.push(flight([a, a + run(k)], first, [z + step, z + up(k)]));
                a += run(k);
                z += up(k);
            }
            StairBody {
                flights: rising,
                landings: flat,
                len,
            }
        }
        StairKind::UShape => {
            let far = run(n[0]);
            let second = if right {
                [side - width, side]
            } else {
                [0.0, width]
            };
            let back = n.get(1).copied().unwrap_or(0);
            let (mid, top) = (up(n[0]), up(n[0]) + up(back));
            StairBody {
                flights: vec![
                    flight([0.0, far], first, [step, mid]),
                    flight([far - run(back), far], second, [top, mid + step]),
                ],
                landings: vec![landing([far, len], [0.0, side], mid)],
                len,
            }
        }
    })
}

/// The concrete and the finish of a part of a stair, kPa of its plan.
fn part_kpa(part: &StairPart) -> f64 {
    let concrete = struct_rules().concrete.density_kg_m3;
    kn_mm3(concrete) * part.concrete_mm * 1e6 + weights().stair.kpa()
}

/// The weight of a stair spread over its rectangle, kPa.
pub(crate) fn stair_kpa(p: &Project, s: &Stair) -> f64 {
    let Some(b) = stair_body(p, s) else {
        return 0.0;
    };
    let kn: f64 = b
        .flights
        .iter()
        .chain(&b.landings)
        .map(|x| part_kpa(x) * x.area())
        .sum();
    let (w, d) = (
        s.rect.max.0 .0 - s.rect.min.0 .0,
        s.rect.max.1 .0 - s.rect.min.1 .0,
    );
    kn / ((w * d) as f64).max(1.0)
}

// ---------------------------------------------------------------- the loads

/// What a load is and where it comes from.
#[derive(Clone)]
struct Tag {
    case: usize,
    what: LoadWhat,
    from: Option<String>,
}

fn tag(case: usize, what: LoadWhat, from: Option<&str>) -> Tag {
    Tag {
        case,
        what,
        from: from.map(str::to_string),
    }
}

/// A load along a line from `a` to `b`: kN/m between two distances from `a`, growing
/// evenly from the first to the second.
#[derive(Clone, Copy)]
struct Stretch {
    from: f64,
    to: f64,
    q: [f64; 2],
}

impl Stretch {
    fn kn(&self) -> f64 {
        (self.q[0] + self.q[1]) / 2.0 * (self.to - self.from) / 1000.0
    }

    fn at(&self, t: f64) -> f64 {
        let s = (t - self.from) / (self.to - self.from);
        self.q[0] + (self.q[1] - self.q[0]) * s
    }

    fn part(&self, from: f64, to: f64) -> Stretch {
        Stretch {
            from,
            to,
            q: [self.at(from), self.at(to)],
        }
    }

    fn times(&self, k: f64) -> Stretch {
        Stretch {
            q: [self.q[0] * k, self.q[1] * k],
            ..*self
        }
    }
}

/// How far beyond its support the end of a wall may reach: it stands on it all the same.
const REACH_MM: f64 = 500.0;
/// How far from the edge of an opening the beam or the slab is that a stair rests on.
const EDGE_MM: i64 = 100;
/// The farthest beam a flight may rest on beyond the edge of its opening.
const FLIGHT_MM: i64 = 2000;

/// The cases of the package, `lc-1` to `lc-5`: the frame, the floors and walls, the roof, the
/// people, and what lies on the roof. Snow that lies otherwise has cases of its own after them.
const CASES: usize = 5;
/// The place of the last of them.
const ON_ROOF: usize = CASES - 1;

struct Builder<'a> {
    f: Frame<'a>,
    /// By the cases: the five of the package, and those in place of the last.
    loads: Vec<Vec<Load>>,
    ground_kn: f64,
    nothing: Vec<String>,
}

impl<'a> Builder<'a> {
    fn new(p: &'a Project) -> Builder<'a> {
        Builder {
            f: Frame::new(p),
            loads: vec![Vec::new(); CASES],
            ground_kn: 0.0,
            nothing: Vec::new(),
        }
    }

    fn area(&mut self, on: &str, t: Tag, kpa: f64, contour: &Poly, holes: &[Poly]) {
        self.loads[t.case].push(Load::Area {
            on: on.to_string(),
            what: t.what,
            from: t.from,
            kpa: Real(round3(kpa)),
            contour: xy(contour),
            holes: holes.iter().map(xy).collect(),
        });
    }

    fn line(&mut self, on: &str, t: &Tag, a: (i64, i64), b: (i64, i64), q: [f64; 2]) {
        if a == b || q == [0.0, 0.0] {
            return;
        }
        let q = q.map(|v| Real(round3(v)));
        // It goes on from the one before.
        if let Some(Load::Line {
            on: o,
            what,
            from,
            b: end,
            kn_m,
            a: first,
        }) = self.loads[t.case].last_mut()
        {
            let straight =
                (first.0 == end.0 && first.0 .0 == b.0) || (first.1 == end.1 && first.1 .0 == b.1);
            let even = kn_m[0] == kn_m[1] && *kn_m == q;
            let same = o == on && *what == t.what && *from == t.from;
            if same && even && straight && *end == Xy::new(a.0, a.1) {
                *end = Xy::new(b.0, b.1);
                return;
            }
        }
        self.loads[t.case].push(Load::Line {
            on: on.to_string(),
            what: t.what,
            from: t.from.clone(),
            a: Xy::new(a.0, a.1),
            b: Xy::new(b.0, b.1),
            kn_m: q,
        });
    }

    fn point(&mut self, on: &str, t: &Tag, at: (i64, i64), kn: f64) {
        if round3(kn) == 0.0 {
            return;
        }
        self.loads[t.case].push(Load::Point {
            on: on.to_string(),
            what: t.what,
            from: t.from.clone(),
            at: Xy::new(at.0, at.1),
            kn: Real(round3(kn)),
        });
    }

    /// The concrete of the frame, each part of it once.
    fn frame(&mut self) -> f64 {
        let own = tag(0, LoadWhat::Frame, None);
        let mut mm3 = 0.0;
        for i in 0..self.f.plates.len() {
            let s = &self.f.plates[i];
            let (id, kpa, t) = (s.id.clone(), s.kn_mm3 * s.t as f64 * 1e6, s.t as f64);
            let wells: Vec<sikkatu_model::Rect> = s
                .wells
                .iter()
                .filter_map(sikkatu_geom::ortho::Rect::of_poly)
                .map(|r| sikkatu_model::Rect {
                    min: Xy::new(r.x0, r.y0),
                    max: Xy::new(r.x1, r.y1),
                })
                .collect();
            for (outer, holes) in slab_parts(&xy(&s.contour), &wells) {
                let (outer, holes) = (ring_poly(&outer), holes.iter().map(ring_poly));
                let holes: Vec<Poly> = holes.collect();
                mm3 += net(&outer, &holes) as f64 * t;
                self.area(&id, own.clone(), kpa, &outer, &holes);
            }
        }
        for i in 0..self.f.bars.len() {
            let (lo, hi) = self.f.clear(i);
            let b = &self.f.bars[i];
            if hi <= lo {
                continue;
            }
            let (x, half) = (b.seg, b.b / 2);
            let body = if x.along_x {
                rect(lo, x.pos - half, hi, x.pos + half)
            } else {
                rect(x.pos - half, lo, x.pos + half, hi)
            };
            let all = ((hi - lo) * b.b * b.h) as f64;
            let taken = match b.grade {
                true => 0.0,
                false => self.f.in_slabs(&body, b.top - b.h, b.top),
            };
            let kn = b.kn_mm3 * (all - taken).max(0.0);
            mm3 += (all - taken).max(0.0);
            let q = kn / (hi - lo) as f64 * 1000.0;
            let (id, a, z) = (b.id.clone(), x.at(lo), x.at(hi));
            self.line(&id, &own, a, z, [q, q]);
        }
        // The flanks the facings stand on, beside their beams (PR 4.9).
        for i in 0..self.f.bars.len() {
            let b = &self.f.bars[i];
            let Some(l) = b.flank else { continue };
            let [near, far] = l.aside;
            let area = ((far - near).abs() * b.h) as f64;
            mm3 += area * (l.ends[1] - l.ends[0]) as f64;
            let q = b.kn_mm3 * area * 1000.0;
            let middle = b.seg.pos + (near + far) / 2;
            let at = |t: i64| match b.seg.along_x {
                true => (t, middle),
                false => (middle, t),
            };
            let (id, a, z) = (b.id.clone(), at(l.ends[0]), at(l.ends[1]));
            self.line(&id, &own, a, z, [q, q]);
        }
        // And the ledges under the posts of landings (PR 5.4).
        for (id, r) in landing::ledges(self.f.p) {
            let beam = self.f.bars.iter().find(|b| b.id == id.as_str());
            let Some(b) = beam else { continue };
            let all = (r.area() * i128::from(b.h)) as f64;
            mm3 += all;
            let (at, kn) = (((r.x0 + r.x1) / 2, (r.y0 + r.y1) / 2), b.kn_mm3 * all);
            self.point(id.as_str(), &own, at, kn);
        }
        for i in 0..self.f.posts.len() {
            let c = &self.f.posts[i];
            let (hx, hy) = (c.sides.0 / 2, c.sides.1 / 2);
            let body = rect(c.at.0 - hx, c.at.1 - hy, c.at.0 + hx, c.at.1 + hy);
            let high = c.top - c.bottom;
            if high <= 0 {
                continue;
            }
            let all = (c.sides.0 * c.sides.1 * high) as f64;
            let left = (all - self.f.in_slabs(&body, c.bottom, c.top)).max(0.0);
            mm3 += left;
            let kn = c.kn_mm3 * left;
            self.loads[0].push(Load::Height {
                on: c.id.clone(),
                what: LoadWhat::Frame,
                from: None,
                z_mm: [Mm(c.bottom), Mm(c.top)],
                kn_m: Real(round3(kn / high as f64 * 1000.0)),
            });
        }
        mm3 * 1e-9
    }

    /// The floors by rooms: what lies on the concrete and who walks on it. The ceilings by
    /// slabs.
    fn floors(&mut self, norms: &dyn NormPackage) {
        let ceiling = weights().ceiling.kpa();
        for i in 0..self.f.plates.len() {
            let s = &self.f.plates[i];
            if !matches!(s.kind, PlateKind::Floor | PlateKind::Roof) {
                continue;
            }
            let id = s.id.clone();
            for (c, holes) in clip(&s.contour, s) {
                self.area(&id, tag(1, LoadWhat::Ceiling, None), ceiling, &c, &holes);
            }
        }
        for l in 0..self.f.levels.len() {
            let rooms: Vec<_> = self.f.rooms(l).collect();
            for room in rooms {
                let body = poly(&room.contour).to_ccw();
                let from = Some(room.id.as_str());
                let mut covered = 0i128;
                for i in 0..self.f.plates.len() {
                    let s = &self.f.plates[i];
                    let under = match s.kind {
                        PlateKind::Floor => s.level == l,
                        PlateKind::Raft => l == 0,
                        _ => false,
                    };
                    if !under {
                        continue;
                    }
                    let id = s.id.clone();
                    let parts = clip(&body, s);
                    // The opening of a stair is covered by the stair.
                    let wells: i128 = s
                        .wells
                        .iter()
                        .filter_map(|w| intersection(w, &body).ok())
                        .flat_map(|r| r.shapes)
                        .filter_map(|w| intersection(&w.outer, &s.contour).ok())
                        .map(|r| r.area())
                        .sum();
                    covered += wells;
                    for (c, holes) in parts {
                        covered += net(&c, &holes);
                        let laid = match &room.open_sky {
                            Some(sky) => terrace::buildup(room, sky).kg_m2() * G / 1000.0,
                            None => weights().floor(room.kind).kpa(),
                        };
                        self.area(&id, tag(1, LoadWhat::Floor, from), laid, &c, &holes);
                        let q = norms.floor_load(room.kind).map_or(0.0, |q| q.q_kpa);
                        self.area(&id, tag(3, LoadWhat::People, from), q, &c, &holes);
                    }
                }
                // A floor over the ground needs a slab; half a square metre may be missing
                // where contours round off.
                if l > 0 && body.area() - covered > 500_000 {
                    self.nothing.push(room.id.to_string());
                }
            }
        }
    }

    /// The line `a`-`b` loaded by `parts` rests on what lies along it with its top at `z`:
    /// beams first, then slabs. What reaches a little beyond its supports comes to their
    /// ends. On the lowest storey the rest stands on the ground.
    fn rest(
        &mut self,
        z: i64,
        ends: ((i64, i64), (i64, i64)),
        parts: Vec<Stretch>,
        t: &Tag,
        ground: bool,
    ) {
        self.rest_beside(z, ends, parts, t, ground, (0, 0));
    }

    /// The same of a load that lies `aside` of the line, as a facing does before the wall: a
    /// beam along the line carries it there on its flank, a raft where it is.
    fn rest_beside(
        &mut self,
        z: i64,
        (a, b): ((i64, i64), (i64, i64)),
        parts: Vec<Stretch>,
        t: &Tag,
        ground: bool,
        aside: (i64, i64),
    ) {
        let (dx, dy) = ((b.0 - a.0) as f64, (b.1 - a.1) as f64);
        let len = (dx * dx + dy * dy).sqrt();
        if len == 0.0 || parts.is_empty() {
            return;
        }
        let at = |t: f64| {
            (
                (a.0 as f64 + dx * t / len).round() as i64 + aside.0,
                (a.1 as f64 + dy * t / len).round() as i64 + aside.1,
            )
        };
        let (first, last) = (parts[0].from, parts[parts.len() - 1].to);
        // Where along the line what lies, beams before slabs.
        let mut held: Vec<(f64, f64, String)> = Vec::new();
        let mut take = |from: f64, to: f64, id: &str| {
            let mut free = vec![(from.max(first), to.min(last))];
            for h in &held {
                free = free
                    .into_iter()
                    .flat_map(|(u, v)| [(u, v.min(h.0)), (u.max(h.1), v)])
                    .filter(|(u, v)| v - u > 0.5)
                    .collect();
            }
            held.extend(
                free.into_iter()
                    .filter(|(u, v)| v - u > 0.5)
                    .map(|(u, v)| (u, v, id.to_string())),
            );
        };
        let line = (a.0 == b.0 || a.1 == b.1).then(|| Seg::between(a, b));
        if let Some(line) = line {
            let up = if line.along_x { a.0 <= b.0 } else { a.1 <= b.1 };
            for x in self.f.bars.iter().filter(|x| x.top == z) {
                if x.seg.along_x != line.along_x || x.seg.pos != line.pos {
                    continue;
                }
                let from = |t: i64| (if up { t - line.lo } else { line.hi - t }) as f64;
                let (u, v) = (from(x.seg.lo), from(x.seg.hi));
                take(u.min(v), u.max(v), &x.id);
            }
        }
        // A floor reaches to the axis of its edge beam, a raft beyond it.
        let raft = |s: &Plate| s.kind == PlateKind::Raft;
        for s in self.f.floors_at(z) {
            let by = if raft(s) { aside } else { (0, 0) };
            let [a, b] = [a, b].map(|q| (q.0 + by.0, q.1 + by.1));
            for (u, v) in line_inside(a, b, &s.contour, &s.wells) {
                take(u, v, &s.id);
            }
        }
        // The head of a column under a pitched roof, with a strip of the wall over it.
        for c in self.f.posts.iter().filter(|c| c.top == z) {
            let (px, py) = ((c.at.0 - a.0) as f64, (c.at.1 - a.1) as f64);
            let (along, off) = ((px * dx + py * dy) / len, (px * dy - py * dx) / len);
            if off.abs() < 0.5 {
                let half = c.sides.0.max(c.sides.1) as f64 / 2.0;
                take(along - half, along + half, &c.id);
            }
        }
        held.sort_by(|x, y| x.0.total_cmp(&y.0));
        let Some((begin, end)) = held.first().map(|h| (h.0, held[held.len() - 1].1)) else {
            let kn: f64 = parts.iter().map(Stretch::kn).sum();
            self.lost(kn, t, ground);
            return;
        };
        // What reaches beyond the first and the last support, if it is little.
        let mut parts = parts;
        for low in [true, false] {
            let beyond = if low { begin - first } else { last - end };
            if beyond <= 0.0 || beyond > REACH_MM {
                continue;
            }
            let mut kn = 0.0;
            if !low {
                parts.reverse();
            }
            while let Some(p) = parts.first().copied() {
                let outside = if low { p.to <= begin } else { p.from >= end };
                let cut = if low { p.from < begin } else { p.to > end };
                if outside {
                    kn += p.kn();
                    parts.remove(0);
                } else if cut {
                    let (off, on) = match low {
                        true => (p.part(p.from, begin), p.part(begin, p.to)),
                        false => (p.part(end, p.to), p.part(p.from, end)),
                    };
                    kn += off.kn();
                    let own = on.kn();
                    parts[0] = on.times(if own > 0.0 { 1.0 + kn / own } else { 1.0 });
                    kn = 0.0;
                } else {
                    let own = p.kn();
                    if own > 0.0 {
                        parts[0] = p.times(1.0 + kn / own);
                        kn = 0.0;
                    }
                    break;
                }
            }
            if !low {
                parts.reverse();
            }
            if kn > 0.0 {
                let h = if low { &held[0] } else { &held[held.len() - 1] };
                let (id, q) = (h.2.clone(), at(if low { begin } else { end }));
                self.point(&id, t, q, kn);
            }
        }
        for p in &parts {
            let mut left = p.kn();
            for (u, v, id) in &held {
                let (u, v) = (u.max(p.from), v.min(p.to));
                if v - u <= 0.0 {
                    continue;
                }
                let x = p.part(u, v);
                left -= x.kn();
                match self.f.posts.iter().find(|c| &c.id == id).map(|c| c.at) {
                    Some(q) => self.point(id, t, q, x.kn()),
                    None => self.line(id, t, at(u), at(v), x.q),
                }
            }
            if left > 1e-6 {
                self.lost(left, t, ground);
            }
        }
    }

    /// A load without a part of the frame under it.
    fn lost(&mut self, kn: f64, t: &Tag, ground: bool) {
        if kn < 0.01 {
            return;
        }
        if ground {
            // Those who walk there weigh on the ground too, but they are not the house.
            if t.what != LoadWhat::People {
                self.ground_kn += kn;
            }
        } else if let Some(id) = &t.from {
            self.nothing.push(id.clone());
        }
    }

    /// The walls: their bodies without the openings, and what fills those.
    fn walls(&mut self) {
        let p = self.f.p;
        let filled = weights().opening.kpa();
        let mut walls: Vec<&sikkatu_model::Wall> = p.arch.walls.iter().collect();
        walls.sort_by(|a, b| cmp_ids(a.id.as_str(), b.id.as_str()));
        for w in walls {
            let Some(l) = self.f.levels.iter().position(|l| l.id == w.level) else {
                continue;
            };
            let Some(ty) = p.lib.wall_types.iter().find(|t| t.id == w.wall_type) else {
                continue;
            };
            let density = p
                .lib
                .materials
                .iter()
                .find(|m| m.id == ty.material)
                .map_or(0.0, |m| m.density_kg_m3.0);
            // kN/m by the millimetre of height.
            let solid = kn_mm3(density) * ty.thickness_mm.0 as f64 * 1000.0;
            let z0 = self.f.levels[l].elevation_mm.0;
            let ends = ((w.a.0 .0, w.a.1 .0), (w.b.0 .0, w.b.1 .0));
            let holes: Vec<[f64; 4]> = p
                .arch
                .openings
                .iter()
                .filter(|o| o.host == w.id)
                .map(|o| {
                    let from = o.offset_mm.0;
                    [from, from + o.width_mm.0, o.sill_mm.0, o.head_mm.0].map(|v| v as f64)
                })
                .collect();
            let t = tag(1, LoadWhat::Wall, Some(w.id.as_str()));
            for piece in wall_pieces(p, w) {
                let parts = wall_stretches(&piece, &holes, solid, filled);
                self.rest(z0 + piece.base_mm, ends, parts, &t, l == 0);
            }
            // What hangs on the core passes in front of the columns and of the beams, and round
            // the corners of the house.
            let hung = hung_kg_m2(p, w, ty) * G / 1000.0 / 1000.0;
            if hung > 0.0 {
                let own = terrace::parapet_of(p, w);
                let own = own.and_then(|s| Some((s, s.open_sky.as_ref()?)));
                let base_mm = match (foot(p), own) {
                    (Some(z), _) if l == 0 => z - z0,
                    // What hangs on a parapet weighs from its slab up.
                    (_, Some((s, sky))) => -terrace::drop_mm(s, sky),
                    _ => 0,
                };
                for s in w.top().windows(2).filter(|s| s[1].0 - s[0].0 > 0.5) {
                    let piece = Piece {
                        from_mm: s[0].0,
                        to_mm: s[1].0,
                        base_mm,
                        height_mm: s[0].1.round() as i64,
                        height_to_mm: s[1].1.round() as i64,
                    };
                    let parts = wall_stretches(&piece, &holes, hung, 0.0);
                    self.rest(z0 + base_mm, ends, parts, &t, l == 0);
                }
            }
        }
    }

    /// The facings that stand by themselves, where they come down ([`crate::facings`]).
    fn facings(&mut self) {
        let p = self.f.p;
        let foot = foot(p);
        let levels: Vec<sikkatu_model::Level> =
            self.f.levels.iter().map(|l| (*l).clone()).collect();
        for r in rests(p, &levels) {
            let z = match (r.floor, levels.get(r.floor), levels.last()) {
                (0, Some(l), _) => foot.unwrap_or(l.elevation_mm.0),
                (_, Some(l), _) => l.elevation_mm.0,
                (_, None, Some(l)) => l.elevation_mm.0 + l.height_mm.0,
                _ => continue,
            };
            let (Some(first), Some(last)) = (r.runs.first(), r.runs.last()) else {
                continue;
            };
            let (from, to) = (first.from.round() as i64, last.to.round() as i64);
            let out = r.out.round() as i64;
            let (ends, aside) = match r.along_x {
                true => (((from, r.pos), (to, r.pos)), (0, out)),
                false => (((r.pos, from), (r.pos, to)), (out, 0)),
            };
            let parts = r.runs.iter().map(|x| Stretch {
                from: x.from - from as f64,
                to: x.to - from as f64,
                q: x.q,
            });
            let t = tag(1, LoadWhat::Wall, Some(r.wall.as_str()));
            self.rest_beside(z, ends, parts.collect(), &t, r.floor == 0, aside);
        }
    }

    /// The edge of a floor a flight or a landing rests on: a beam next to it, else the slab
    /// there; on the lowest storey the raft or the ground.
    fn edge(&mut self, z: i64, line: Seg, out: i64, kn: f64, t: &Tag, ground: bool) {
        let span = line.span() as f64;
        if span <= 0.0 || kn <= 0.0 {
            return;
        }
        let q = kn / span * 1000.0;
        let tops: Vec<i64> = match ground {
            false => vec![z],
            // The raft and the grade beams lie under the finish of the floor.
            true => {
                let mut v: Vec<i64> = self
                    .f
                    .plates
                    .iter()
                    .filter(|s| s.kind == PlateKind::Raft)
                    .map(|s| s.top)
                    .chain(self.f.bars.iter().filter(|b| b.grade).map(|b| b.top))
                    .collect();
                v.sort_unstable();
                v.dedup();
                v
            }
        };
        // The beams along the edge, the nearest first.
        let mut best: Option<(i64, usize)> = None;
        for far in [false, true] {
            for (i, x) in self.f.bars.iter().enumerate() {
                let off = (x.seg.pos - line.pos) * out;
                let near = if far { FLIGHT_MM } else { x.b / 2 + EDGE_MM };
                let along = x.seg.along_x == line.along_x && tops.contains(&x.top);
                let over = x.seg.lo.max(line.lo) < x.seg.hi.min(line.hi);
                if along && over && (-x.b / 2 - EDGE_MM..=near).contains(&off) {
                    let key = (off.abs(), i);
                    if best.is_none_or(|b| key < b) {
                        best = Some(key);
                    }
                }
            }
            if best.is_some() {
                break;
            }
            // The slab beyond the edge before a beam farther off.
            let shifted = Seg {
                pos: line.pos + out * EDGE_MM,
                ..line
            };
            let ends = (shifted.at(shifted.lo), shifted.at(shifted.hi));
            let held = tops.iter().copied().find(|&z| {
                let on = |s: &Plate| {
                    let parts = line_inside(ends.0, ends.1, &s.contour, &s.wells);
                    parts.iter().map(|(u, v)| v - u).sum::<f64>()
                };
                self.f.floors_at(z).map(on).sum::<f64>() >= span / 2.0
            });
            if let Some(z) = held {
                let all = Stretch {
                    from: 0.0,
                    to: span,
                    q: [q, q],
                };
                self.spread(z, ends, all, t);
                return;
            }
            if ground {
                break;
            }
        }
        let Some((_, i)) = best else {
            self.lost(kn, t, ground);
            return;
        };
        let x = &self.f.bars[i];
        let (lo, hi) = (x.seg.lo.max(line.lo), x.seg.hi.min(line.hi));
        let (id, a, b) = (x.id.clone(), x.seg.at(lo), x.seg.at(hi));
        let q = kn / (hi - lo) as f64 * 1000.0;
        self.line(&id, t, a, b, [q, q]);
    }

    /// An even load along a line on the slabs under most of it: all of it on them.
    fn spread(&mut self, z: i64, ends: ((i64, i64), (i64, i64)), all: Stretch, t: &Tag) {
        let mut on: Vec<(f64, f64, String)> = Vec::new();
        for s in self.f.floors_at(z) {
            for (u, v) in line_inside(ends.0, ends.1, &s.contour, &s.wells) {
                on.push((u, v, s.id.clone()));
            }
        }
        let held: f64 = on.iter().map(|(u, v, _)| v - u).sum();
        let k = (all.to - all.from) / held.max(1.0);
        let along_x = ends.0 .1 == ends.1 .1;
        for (u, v, id) in on {
            let at = |d: f64| {
                let d = d.round() as i64;
                if along_x {
                    (ends.0 .0 + d, ends.0 .1)
                } else {
                    (ends.0 .0, ends.0 .1 + d)
                }
            };
            self.line(&id, t, at(u), at(v), [all.q[0] * k, all.q[1] * k]);
        }
    }

    /// The stairs: their weight and who walks on them.
    fn stairs(&mut self, norms: &dyn NormPackage) {
        let p = self.f.p;
        let people = norms.floor_load(RoomKind::Stair).map_or(0.0, |q| q.q_kpa);
        for s in &p.arch.stairs {
            let at = |id| self.f.levels.iter().position(|l| &l.id == id);
            let (Some(from), Some(to)) = (at(&s.from), at(&s.to)) else {
                continue;
            };
            let Some(body) = stair_body(p, s) else {
                continue;
            };
            let id = Some(s.id.as_str());
            for (t, walked) in [
                (tag(1, LoadWhat::Stair, id), None),
                (tag(3, LoadWhat::People, id), Some(people)),
            ] {
                let kn = |x: &StairPart| walked.unwrap_or_else(|| part_kpa(x)) * x.area() * 1e-6;
                self.stair(s, &body, from, to, &kn, &t);
            }
        }
    }

    /// One load of a stair on the floors it starts from and comes to.
    fn stair(
        &mut self,
        s: &Stair,
        body: &StairBody,
        from: usize,
        to: usize,
        kn: &dyn Fn(&StairPart) -> f64,
        t: &Tag,
    ) {
        let (a, b) = (s.rect.min, s.rect.max);
        let (x0, y0, x1, y1) = (a.0 .0, a.1 .0, b.0 .0, b.1 .0);
        // The side of the first riser and the one across, with the way out of the
        // rectangle there; `across` counts from the right hand of one who goes up.
        let side = |far: bool, across: [f64; 2]| -> (Seg, i64) {
            let (c0, c1) = (across[0].round() as i64, across[1].round() as i64);
            let start = s.start_or_default();
            let along_x = matches!(start, StairStart::YMin | StairStart::YMax);
            let (lo, hi) = match start {
                // Facing +x the right hand is at the lower y; facing -x at the upper one.
                StairStart::XMin => (y0 + c0, y0 + c1),
                StairStart::XMax => (y1 - c1, y1 - c0),
                // Facing +y the right hand is at the upper x; facing -y at the lower one.
                StairStart::YMin => (x1 - c1, x1 - c0),
                StairStart::YMax => (x0 + c0, x0 + c1),
            };
            let low = matches!(start, StairStart::XMin | StairStart::YMin) != far;
            let pos = match (along_x, low) {
                (false, true) => x0,
                (false, false) => x1,
                (true, true) => y0,
                (true, false) => y1,
            };
            let out = if low { -1 } else { 1 };
            (
                Seg {
                    along_x,
                    pos,
                    lo,
                    hi,
                },
                out,
            )
        };
        let (low_z, high_z) = (
            self.f.levels[from].elevation_mm.0,
            self.f.levels[to].elevation_mm.0,
        );
        let ground = from == 0;
        match s.kind {
            StairKind::Straight => {
                // One plate from floor to floor, bent at its landings.
                let len = body.len.max(1.0);
                let all = || body.flights.iter().chain(&body.landings);
                let total: f64 = all().map(kn).sum();
                let above: f64 = all().map(|x| kn(x) * x.mid() / len).sum();
                let band = body.flights[0].across;
                let (line, out) = side(false, band);
                self.edge(low_z, line, out, total - above, t, ground);
                let (line, out) = side(true, band);
                self.edge(high_z, line, out, above, t, false);
            }
            StairKind::UShape => {
                let (up, back) = (&body.flights[0], &body.flights[1]);
                let (first, second) = (kn(up), kn(back));
                let (line, out) = side(false, up.across);
                self.edge(low_z, line, out, first / 2.0, t, ground);
                let (line, out) = side(false, back.across);
                self.edge(high_z, line, out, second / 2.0, t, false);
                let rest = (first + second) / 2.0 + body.landings.iter().map(kn).sum::<f64>();
                let across = body.landings[0].across;
                let far = side(true, across);
                match landing::posts(self.f.p, s) {
                    None => self.edge(low_z, far.0, far.1, rest, t, ground),
                    Some(posts) => {
                        let own = match t.what {
                            LoadWhat::Stair => {
                                kn_mm3(struct_rules().concrete.density_kg_m3)
                                    * (POST_MM * POST_MM) as f64
                            }
                            _ => 0.0,
                        };
                        for q in &posts {
                            self.on_post(q, rest / 2.0 + own * q.high(), far, t);
                        }
                    }
                }
            }
        }
    }

    /// What a post under a landing brings to what it stands on; `far` is the edge of the landing,
    /// and the way out of the stair there. On a landing it goes on straight down to what holds that.
    fn on_post(&mut self, post: &landing::Post, kn: f64, far: (Seg, i64), t: &Tag) {
        let p = self.f.p;
        let [x, y] = post.middle();
        let under = match &post.on {
            Foot::Plate(id) => return self.point(id, t, (x, y), kn),
            Foot::Grade(id, _) => return self.point(id.as_str(), t, (x, y), kn),
            Foot::Landing(id) => p.arch.stairs.iter().find(|s| &s.id == id),
        };
        let Some(lower) = under else { return };
        let same = |q: &landing::Post| q.rect == post.rect;
        let next = landing::posts(p, lower).and_then(|two| two.into_iter().find(same));
        if let Some(next) = next {
            return self.on_post(&next, kn, far, t);
        }
        // On the wall under it.
        let from = self.f.levels.iter().position(|l| l.id == lower.from);
        let Some(from) = from else { return };
        let (line, out) = far;
        let (lo, hi) = match line.along_x {
            true => (post.rect.x0, post.rect.x1),
            false => (post.rect.y0, post.rect.y1),
        };
        let z = self.f.levels[from].elevation_mm.0;
        self.edge(z, Seg { lo, hi, ..line }, out, kn, t, from == 0);
    }

    /// The heavy things of the user where they stand.
    fn things(&mut self) {
        for x in standing(self.f.p, &self.f.levels) {
            let t = tag(1, LoadWhat::Thing, Some(x.thing.id.as_str()));
            let l = self.f.levels[x.level];
            let top = l.elevation_mm.0 + l.height_mm.0;
            let under = |s: &Plate| match (s.kind, x.thing.on_roof) {
                (PlateKind::Floor, false) => s.level == x.level,
                (PlateKind::Raft, false) => x.level == 0,
                (PlateKind::Roof, true) => (s.top - top).abs() <= struct_rules().roof.post_mm,
                _ => false,
            };
            let body = x.rect.poly();
            let plates = self.f.plates.iter().filter(|s| under(s));
            let parts: Vec<(String, Poly, Vec<Poly>)> = plates
                .flat_map(|s| {
                    clip(&body, s)
                        .into_iter()
                        .map(|(c, h)| (s.id.clone(), c, h))
                })
                .collect();
            let area: i128 = parts.iter().map(|(_, c, h)| net(c, h)).sum();
            if area <= 0 {
                self.lost(x.kn, &t, x.level == 0 && !x.thing.on_roof);
                continue;
            }
            for (id, c, holes) in parts {
                self.area(&id, t.clone(), x.kn / area as f64 * 1e6, &c, &holes);
            }
        }
    }

    /// The soil that lies on a cap up to the ground beside it or the bed of the floor over
    /// it, but for the column and the grade beams that stand there.
    fn soil(&mut self) {
        let r = struct_rules();
        let floor = self.f.levels[0].elevation_mm.0;
        let g = &r.ground_floor;
        let site = self.f.p.site.ground_z_mm.as_ref();
        let ground = site.map_or(floor + g.ground_z_mm, |z| z.value.0);
        let bed = floor - g.build_up_mm - g.slab_mm - g.bedding_mm;
        let up_to = ground.max(bed);
        for i in 0..self.f.plates.len() {
            let s = &self.f.plates[i];
            if s.kind != PlateKind::Cap || up_to <= s.top {
                continue;
            }
            let mut bodies: Vec<Poly> = Vec::new();
            for c in &self.f.posts {
                let (hx, hy) = (c.sides.0 / 2, c.sides.1 / 2);
                bodies.push(rect(c.at.0 - hx, c.at.1 - hy, c.at.0 + hx, c.at.1 + hy));
            }
            for b in self
                .f
                .bars
                .iter()
                .filter(|b| b.grade && b.top - b.h <= s.top)
            {
                let (x, half) = (b.seg, b.b / 2);
                bodies.push(match x.along_x {
                    true => rect(x.lo, x.pos - half, x.hi, x.pos + half),
                    false => rect(x.pos - half, x.lo, x.pos + half, x.hi),
                });
                // The flank its facing stands on (PR 4.9).
                if let Some(l) = b.flank {
                    let [near, far] = l.aside.map(|v| x.pos + v);
                    let ([v0, v1], [u0, u1]) = ([near.min(far), near.max(far)], l.ends);
                    bodies.push(match x.along_x {
                        true => rect(u0, v0, u1, v1),
                        false => rect(v0, u0, v1, u1),
                    });
                }
            }
            let area = without(&s.contour, &bodies).map_or(0, |r| r.area());
            let kn = area as f64 * (up_to - s.top) as f64 * kn_mm3(weights().soil_kg_m3);
            let at = {
                let xs = s.contour.points().iter().map(|q| q.x);
                let ys = s.contour.points().iter().map(|q| q.y);
                let mid =
                    |v: Vec<i64>| (v.iter().min().unwrap_or(&0) + v.iter().max().unwrap_or(&0)) / 2;
                (mid(xs.collect()), mid(ys.collect()))
            };
            let id = s.id.clone();
            self.point(&id, &tag(1, LoadWhat::Soil, None), at, kn);
        }
    }
}

/// The top of what the outside walls stand on: of the grade beams or of the raft.
fn foot(p: &Project) -> Option<i64> {
    let carries = |f: &&sikkatu_model::Footing| f.kind != FootingKind::PileCap;
    let all = p.structure.footings.iter().filter(carries);
    all.map(|f| f.top_z_mm.0).min()
}

/// The loads of a piece of a wall along its axis: its height without the openings times
/// `solid` (kN/m by the millimetre), the openings times `filled` (kPa).
fn wall_stretches(p: &Piece, holes: &[[f64; 4]], solid: f64, filled: f64) -> Vec<Stretch> {
    let (from, to) = (p.from_mm, p.to_mm);
    let (h0, h1) = (p.height_mm as f64, p.height_to_mm as f64);
    let base = p.base_mm as f64;
    let top = |t: f64| h0 + (h1 - h0) * (t - from) / (to - from);
    let mut at = vec![from, to];
    for [u, v, sill, head] in holes {
        at.extend([*u, *v]);
        // Where a sloping top crosses the sill or the head.
        for h in [*sill, *head] {
            if (h - h0) * (h - h1) < 0.0 {
                at.push(from + (to - from) * (h - h0) / (h1 - h0));
            }
        }
    }
    at.retain(|t| (from..=to).contains(t));
    at.sort_by(f64::total_cmp);
    at.dedup();
    at.windows(2)
        .filter(|w| w[1] - w[0] > 1e-9)
        .map(|w| {
            let mid = (w[0] + w[1]) / 2.0;
            let q = |t: f64| {
                let (mut wall, mut open) = (top(t) - base, 0.0);
                for [u, v, sill, head] in holes {
                    if *u < mid && mid < *v {
                        let part = (head.min(top(t)) - sill.max(base)).max(0.0);
                        wall -= part;
                        open += part;
                    }
                }
                wall.max(0.0) * solid + open / 1000.0 * filled
            };
            Stretch {
                from: w[0],
                to: w[1],
                q: [q(w[0]), q(w[1])],
            }
        })
        .collect()
}

// ---------------------------------------------------------------- the roof

/// The shares of an even load on a bar from `c0` to `c1` that lies on supports at `ps`: by
/// the lever between two neighbours, and beyond the last ones over them.
fn shares(c0: f64, c1: f64, ps: &[f64]) -> Vec<f64> {
    if ps.len() < 2 {
        return vec![c1 - c0; ps.len()];
    }
    let mut cuts = vec![c0];
    cuts.extend(ps.iter().copied().filter(|p| c0 < *p && *p < c1));
    cuts.push(c1);
    let mut out = vec![0.0; ps.len()];
    for w in cuts.windows(2) {
        let (len, mid) = (w[1] - w[0], (w[0] + w[1]) / 2.0);
        let i = ps
            .windows(2)
            .position(|q| mid <= q[1])
            .unwrap_or(ps.len() - 2);
        let t = (mid - ps[i]) / (ps[i + 1] - ps[i]);
        out[i] += len * (1.0 - t);
        out[i + 1] += len * t;
    }
    out
}

/// The shares of a load at `t` on a bar that lies on supports at `ps`: by the lever between
/// two neighbours, beyond the last ones over them.
fn lever(t: f64, ps: &[f64]) -> Vec<f64> {
    let mut out = vec![0.0; ps.len()];
    if ps.len() < 2 {
        out.fill(1.0);
        return out;
    }
    let i = ps.windows(2).position(|q| t <= q[1]);
    let i = i.unwrap_or(ps.len() - 2);
    let k = (t - ps[i]) / (ps[i + 1] - ps[i]);
    (out[i], out[i + 1]) = (1.0 - k, k);
    out
}

/// A plane of a pitched roof: its contour in plan, the way its rafters lie, a point of it
/// and how much it rises along x and y.
struct Slope {
    contour: Poly,
    along_x: bool,
    at: [f64; 3],
    rise: [f64; 2],
    /// Its square metre by that of the plan.
    long: f64,
}

impl Slope {
    fn of(points: &[sikkatu_model::Xyz]) -> Option<Slope> {
        let n = normal(points);
        if points.len() < 3 || n[2] == 0.0 {
            return None;
        }
        let rise = [-n[0] / n[2], -n[1] / n[2]];
        let ring = points.iter().map(|q| Pt::new(q.0 .0, q.1 .0)).collect();
        Some(Slope {
            contour: Poly::new(ring).to_ccw(),
            along_x: rise[0].abs() > rise[1].abs(),
            at: [points[0].0 .0, points[0].1 .0, points[0].2 .0].map(|v| v as f64),
            rise,
            long: slope_of(points),
        })
    }

    /// The height of the plane over a point.
    fn z(&self, x: f64, y: f64) -> f64 {
        self.at[2] + self.rise[0] * (x - self.at[0]) + self.rise[1] * (y - self.at[1])
    }
}

/// What lies on the roofs in one of the cases, `lc-5` or one in its place.
struct Above {
    what: LoadWhat,
    /// The side of the house whose slopes the wind has carried the snow to.
    more_on: Option<Side>,
    on: OnRoofs,
    /// The snow on the terraces on roofs, whatever lies on the other roofs.
    on_terraces: Vec<Vec<Patch>>,
}

/// The snow of a house and the ways it lies.
struct Fallen {
    ground: f64,
    at_wall: bool,
    in_valley: bool,
}

/// How far above the underside of a roof the top of a beam may lie that carries it: the
/// planes and the beams are rounded each on its own.
const ROOF_TOL_MM: f64 = 60.0;
/// The widest strip of rafters taken as one where the edge of a plane slants.
const STRIP_MM: f64 = 500.0;

/// The planes of a roof whose rafters lie one way, as one line of them crosses the roof:
/// the two sides of a gable lean on each other at the ridge and carry together.
struct Slopes<'a>(Vec<&'a Slope>);

impl Slopes<'_> {
    /// Along the line `s` as far as the planes go on from `chord`.
    fn chain(&self, s: f64, chord: (f64, f64)) -> (f64, f64) {
        let all: Vec<(f64, f64)> = self
            .0
            .iter()
            .flat_map(|x| chords(&x.contour, x.along_x, s))
            .collect();
        let mut on = chord;
        while let Some(c) = all
            .iter()
            .find(|c| c.0 <= on.1 + 1.0 && on.0 <= c.1 + 1.0 && (c.0 < on.0 || on.1 < c.1))
        {
            on = (on.0.min(c.0), on.1.max(c.1));
        }
        on
    }

    /// The height of the roof at `t` along the line `s`.
    fn z(&self, s: f64, t: f64) -> f64 {
        let at = |x: &Slope| if x.along_x { x.z(t, s) } else { x.z(s, t) };
        self.0
            .iter()
            .filter(|x| {
                let parts = chords(&x.contour, x.along_x, s);
                parts.iter().any(|c| c.0 - 1.0 <= t && t <= c.1 + 1.0)
            })
            .map(|x| at(x))
            .fold(f64::INFINITY, f64::min)
    }
}

/// A part of what comes to a support of a hip rafter: the beam by its place in the list,
/// the point on it and the share.
type Held = (usize, (i64, i64), f64);

/// The rafter along a hip or a valley: the shorter ones of the planes on both sides of it
/// end on it.
struct Slant {
    /// Its ends in plan, the lower one first, and its length there.
    a: [f64; 2],
    b: [f64; 2],
    long: f64,
    /// Its supports: how far each is from `a`, in order, and what it rests on there.
    on: Vec<(f64, Vec<Held>)>,
}

impl Slant {
    /// How far from `a` the point `q` of it lies; `None` beside it.
    fn at(&self, q: [f64; 2]) -> Option<f64> {
        let u = [0, 1].map(|k| (self.b[k] - self.a[k]) / self.long);
        let v = [0, 1].map(|k| q[k] - self.a[k]);
        let (t, off) = (v[0] * u[0] + v[1] * u[1], v[0] * u[1] - v[1] * u[0]);
        (off.abs() <= SLANT_TOL_MM && -1.0 <= t && t <= self.long + 1.0).then_some(t)
    }
}

/// How far the end of a rafter may lie beside the hip it ends on: the corners of the planes
/// are whole millimetres.
const SLANT_TOL_MM: f64 = 2.0;

/// What a rafter lies on: a beam by its place in the list, or a hip rafter by its own and
/// how far along it.
#[derive(Clone, Copy)]
enum Rest {
    Beam(usize),
    Slant(usize, f64),
}

impl Builder<'_> {
    /// The rafters along the hips and valleys of the roof of these planes, with what holds
    /// them; where the slopes change on their way up, a hip goes on in the same line from
    /// above. One that nothing holds is left out: the rafters beside it do without.
    fn slants(&self, r: &Roof, slopes: &[&Slope]) -> Vec<Slant> {
        let edges = sikkatu_model::roof::edges(&sikkatu_model::roof::slopes_of(r));
        let slanted = |k| matches!(k, EdgeKind::Hip | EdgeKind::Valley);
        let mut out: Vec<Slant> = edges
            .iter()
            .filter(|e| slanted(e.kind))
            .map(|e| {
                let (a, b) = ([e.a[0], e.a[1]], [e.b[0], e.b[1]]);
                let long = ((b[0] - a[0]) * (b[0] - a[0]) + (b[1] - a[1]) * (b[1] - a[1])).sqrt();
                let on = self.under_slant(e, long);
                Slant { a, b, long, on }
            })
            .collect();
        let near = |p: [f64; 2], q: [f64; 2]| (0..2).all(|k| (p[k] - q[k]).abs() <= SLANT_TOL_MM);
        let way = |s: &Slant| [0, 1].map(|k| (s.b[k] - s.a[k]) / s.long);
        // The two parts of one that bends where the slopes do.
        let on_up = |all: &[Slant]| {
            let parts = (0..all.len()).flat_map(|i| (0..all.len()).map(move |j| (i, j)));
            parts.into_iter().find(|(i, j)| {
                let (low, high) = (&all[*i], &all[*j]);
                let (u, v) = (way(low), way(high));
                near(low.b, high.a) && (u[0] - v[0]).abs() + (u[1] - v[1]).abs() < 0.01
            })
        };
        while let Some((i, j)) = on_up(&out) {
            let (b, more, on) = (out[j].b, out[j].long, std::mem::take(&mut out[j].on));
            let low = &mut out[i];
            for (t, held) in on {
                // The beam under the bend itself is found from both sides.
                let twice = low
                    .on
                    .last()
                    .is_some_and(|l| t + low.long - l.0 <= SLANT_TOL_MM);
                if !twice {
                    low.on.push((t + low.long, held));
                }
            }
            (low.b, low.long) = (b, low.long + more);
            out.remove(j);
        }
        // The top of each, where no beam is right under it.
        let tops: Vec<Vec<(f64, Vec<Held>)>> = out
            .iter()
            .map(|s| {
                if s.on.iter().any(|h| (h.0 - s.long).abs() <= SLANT_TOL_MM) {
                    return Vec::new();
                }
                // The one it leans on goes down beyond the top in the same line.
                let u = way(s);
                let other = out.iter().find(|o| {
                    let v = way(o);
                    near(o.b, s.b) && (u[0] + v[0]).abs() + (u[1] + v[1]).abs() < 0.01
                });
                match other {
                    Some(o) => {
                        let beyond = o.on.iter().rev();
                        beyond
                            .map(|(t, h)| (s.long + o.long - t, h.clone()))
                            .collect()
                    }
                    None => match self.over_ridge(slopes, s.b) {
                        held if held.is_empty() => Vec::new(),
                        held => vec![(s.long, held)],
                    },
                }
            })
            .collect();
        for (s, top) in out.iter_mut().zip(tops) {
            s.on.extend(top);
        }
        out.retain(|s| !s.on.is_empty());
        out
    }

    /// The beams under the hip or valley `e`, `long` in plan: at each place the highest one
    /// under the roof, none under the storey the roof covers there.
    fn under_slant(&self, e: &sikkatu_model::roof::Edge, long: f64) -> Vec<(f64, Vec<Held>)> {
        let at = |k: f64| [0, 1, 2].map(|i| e.a[i] + (e.b[i] - e.a[i]) * k);
        let mut found: Vec<(f64, usize, (i64, i64))> = Vec::new();
        for (i, b) in self.f.bars.iter().enumerate().filter(|(_, b)| !b.grade) {
            let across = usize::from(b.seg.along_x);
            let k = (b.seg.pos as f64 - e.a[across]) / (e.b[across] - e.a[across]);
            if !k.is_finite() || k * long < -1.0 || k * long > long + 1.0 {
                continue;
            }
            let q = at(k);
            let along = q[1 - across].round() as i64;
            let here = (b.seg.lo - 1..=b.seg.hi + 1).contains(&along);
            let under = b.top as f64 <= q[2] + ROOF_TOL_MM;
            let over = self.storey_under(q).is_some_and(|z| b.top >= z);
            if here && under && over {
                found.push((k * long, i, self.on_beam(i, along)));
            }
        }
        found.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.1.cmp(&y.1)));
        let mut out: Vec<(f64, Vec<Held>)> = Vec::new();
        for (t, i, q) in found {
            match out.last_mut() {
                // The beams that meet over a column: the highest of them.
                Some((was, held)) if t - *was <= SLANT_TOL_MM => {
                    if self.f.bars[held[0].0].top < self.f.bars[i].top {
                        *held = vec![(i, q, 1.0)];
                    }
                }
                _ => out.push((t, vec![(i, q, 1.0)])),
            }
        }
        out
    }

    /// The place on the beam `i` a hip rafter rests on at `along` it: over the head of a
    /// column its load goes straight into that, not through the end of the beam.
    fn on_beam(&self, i: usize, along: i64) -> (i64, i64) {
        let b = &self.f.bars[i];
        let q = b.seg.at(along.clamp(b.seg.lo, b.seg.hi));
        let over = |c: &&Post| {
            let near =
                2 * (q.0 - c.at.0).abs() <= c.sides.0 && 2 * (q.1 - c.at.1).abs() <= c.sides.1;
            near && c.top >= b.top && b.seg.hit(c.at).is_some()
        };
        self.f.posts.iter().find(over).map_or(q, |c| c.at)
    }

    /// The top of the highest storey that has a room at `q` and stays under the roof there.
    fn storey_under(&self, q: [f64; 3]) -> Option<i64> {
        let (x, y) = (q[0].round() as i64, q[1].round() as i64);
        let around = [(-1, -1), (-1, 1), (1, -1), (1, 1)].map(|(i, j)| Pt::new(x + i, y + j));
        (0..self.f.levels.len()).rev().find_map(|l| {
            let top = self.f.levels[l].elevation_mm.0 + self.f.levels[l].height_mm.0;
            let rooms = self.f.rooms(l).filter(|r| r.open_sky.is_none());
            let mut rooms = rooms.map(|r| poly(&r.contour));
            let here = rooms.any(|r| around.iter().any(|p| r.contains(*p)));
            (here && top as f64 <= q[2] + ROOF_TOL_MM).then_some(top)
        })
    }

    /// What holds the end of a ridge at `q`: the pair of rafters that lean on each other
    /// there, by the lever between the beams on both sides of it.
    fn over_ridge(&self, slopes: &[&Slope], q: [f64; 2]) -> Vec<Held> {
        let mut best: Option<(f64, Vec<Held>)> = None;
        for along_x in [false, true] {
            let one_way = slopes.iter().copied().filter(|x| x.along_x == along_x);
            let roof = Slopes(one_way.collect());
            let (s, t) = if along_x { (q[1], q[0]) } else { (q[0], q[1]) };
            // A hair to each side: the line through the corner itself touches the planes.
            for s in [s - 0.5, s + 0.5] {
                let line = roof.chain(s, (t, t));
                if t - line.0 < STRIP_MM || line.1 - t < STRIP_MM {
                    continue;
                }
                let held = self.holders(&roof, s, line);
                let ps: Vec<f64> = held.iter().map(|h| h.0).collect();
                let (Some(from), Some(to)) = (
                    ps.iter().rev().find(|p| **p <= t),
                    ps.iter().find(|p| **p >= t),
                ) else {
                    continue;
                };
                // The shorter of two spans is the stiffer one.
                let span = to - from;
                if best.as_ref().is_some_and(|b| b.0 <= span) {
                    continue;
                }
                let part = |(k, (_, i)): (f64, &(f64, usize))| {
                    let at = self.on_beam(*i, s.round() as i64);
                    (k != 0.0).then_some((*i, at, k))
                };
                let shares = lever(t, &ps).into_iter().zip(&held);
                best = Some((span, shares.filter_map(part).collect()));
            }
        }
        best.map_or(Vec::new(), |b| b.1)
    }

    /// The loads at places along the hip rafter `s` on what holds it; what would lift off is
    /// not held there.
    fn off_slant(&self, s: &Slant, loads: &[(f64, f64)]) -> Vec<(usize, (i64, i64), f64)> {
        let mut on: Vec<&(f64, Vec<Held>)> = s.on.iter().collect();
        loop {
            let ps: Vec<f64> = on.iter().map(|h| h.0).collect();
            let mut kn = vec![0.0; ps.len()];
            for (t, load) in loads {
                for (sum, k) in kn.iter_mut().zip(lever(*t, &ps)) {
                    *sum += load * k;
                }
            }
            let up = (0..kn.len()).min_by(|a, b| kn[*a].total_cmp(&kn[*b]));
            match up {
                Some(i) if kn[i] < 0.0 && kn.len() > 1 => {
                    on.remove(i);
                }
                _ => {
                    let parts = on.iter().zip(kn);
                    return parts
                        .flat_map(|(h, kn)| h.1.iter().map(move |(i, q, k)| (*i, *q, kn * k)))
                        .collect();
                }
            }
        }
    }

    /// The top of the storey right under the roof along the line `s`: the highest one with
    /// a room there that stays under the roof.
    fn under_roof(&self, roof: &Slopes, s: f64, (c0, c1): (f64, f64)) -> Option<i64> {
        let along_x = roof.0.first()?.along_x;
        let mut ends = vec![c0 + 1.0, c1 - 1.0];
        // The ridge is where two planes meet.
        for x in &roof.0 {
            ends.extend(
                chords(&x.contour, along_x, s)
                    .iter()
                    .flat_map(|c| [c.0, c.1]),
            );
        }
        ends.retain(|t| (c0..=c1).contains(t));
        let highest = ends.iter().map(|t| roof.z(s, *t));
        let highest = highest.filter(|z| z.is_finite()).fold(f64::MIN, f64::max);
        (0..self.f.levels.len()).rev().find_map(|l| {
            let top = self.f.levels[l].elevation_mm.0 + self.f.levels[l].height_mm.0;
            let mut rooms = self.f.rooms(l).filter(|r| r.open_sky.is_none());
            let here = rooms.any(|r| {
                let parts = chords(&poly(&r.contour), along_x, s);
                parts.iter().any(|(u, v)| u.max(c0) < v.min(c1) - 1.0)
            });
            (here && top as f64 <= highest + ROOF_TOL_MM).then_some(top)
        })
    }

    /// The beams across the rafters that hold them on the line `s`: on each line of beams
    /// the highest one under the roof, none under the storey the roof covers. Where they
    /// lie along the rafters and their places in the list.
    fn holders(&self, roof: &Slopes, s: f64, line: (f64, f64)) -> Vec<(f64, usize)> {
        let (Some(low), Some(x)) = (self.under_roof(roof, s, line), roof.0.first()) else {
            return Vec::new();
        };
        let mut best: BTreeMap<i64, usize> = BTreeMap::new();
        for (i, b) in self.f.bars.iter().enumerate() {
            let pos = b.seg.pos as f64;
            let across = !b.grade && b.seg.along_x != x.along_x;
            let here = b.seg.lo as f64 <= s && s <= b.seg.hi as f64;
            if !across || !here || pos < line.0 || pos > line.1 {
                continue;
            }
            if b.top < low || b.top as f64 > roof.z(s, pos) + ROOF_TOL_MM {
                continue;
            }
            let was = best.entry(b.seg.pos).or_insert(i);
            if self.f.bars[*was].top < b.top {
                *was = i;
            }
        }
        best.into_iter().map(|(pos, i)| (pos as f64, i)).collect()
    }

    /// Loads on the plane `x` of a roof, each even on parts of it, through its rafters and
    /// those along its hips to the beams.
    fn rafters(&mut self, x: &Slope, roof: &Slopes, slants: &[Slant], loads: &[(Tag, Vec<Patch>)]) {
        let across = |q: &Pt| if x.along_x { q.y } else { q.x };
        let ring = x.contour.points();
        let mut cuts: Vec<i64> = ring.iter().map(across).collect();
        let parts = loads.iter().flat_map(|l| &l.1);
        cuts.extend(parts.flat_map(|q| q.contour.points().iter().map(across)));
        let (first, last) = (
            cuts.iter().copied().min().unwrap_or(0),
            cuts.iter().copied().max().unwrap_or(0),
        );
        for b in self.f.bars.iter().filter(|b| !b.grade) {
            if b.seg.along_x != x.along_x {
                cuts.extend([b.seg.lo, b.seg.hi]);
            }
        }
        // The planes above and beyond, that its rafters go on in, turn at corners of their
        // own.
        for o in &roof.0 {
            cuts.extend(o.contour.points().iter().map(across));
        }
        // The storey under the roof may change along it.
        for s in &self.f.p.arch.spaces {
            cuts.extend(poly(&s.contour).points().iter().map(across));
        }
        cuts.retain(|t| (first..=last).contains(t));
        cuts.sort_unstable();
        cuts.dedup();
        // Strips of rafters with their supports, those beyond the last beams apart.
        struct Strip {
            lo: f64,
            hi: f64,
            chord: (f64, f64),
            on: Vec<(f64, Rest)>,
        }
        // The hip rafter an end of a strip lies on.
        let slant = |s: f64, t: f64| {
            let q = if x.along_x { [t, s] } else { [s, t] };
            let mut all = slants.iter().enumerate();
            all.find_map(|(i, o)| Some(Rest::Slant(i, o.at(q)?)))
        };
        let mut strips: Vec<Strip> = Vec::new();
        for w in cuts.windows(2) {
            let (lo, hi) = (w[0] as f64, w[1] as f64);
            // The rafters of the plane and the pairs they make with those they lean on.
            let ends = [lo + 0.25, hi - 0.25].map(|s| {
                let own = chords(&x.contour, x.along_x, s);
                let pairs: Vec<(f64, f64)> = own.iter().map(|c| roof.chain(s, *c)).collect();
                [own, pairs].concat()
            });
            let near = |a: f64, b: f64| (a - b).abs() < 0.01;
            let even = ends[0].len() == ends[1].len()
                && ends[0]
                    .iter()
                    .zip(&ends[1])
                    .all(|(a, b)| near(a.0, b.0) && near(a.1, b.1));
            let n = if even {
                1.0
            } else {
                ((hi - lo) / STRIP_MM).ceil()
            };
            for k in 0..n as usize {
                let u = lo + (hi - lo) * k as f64 / n;
                let v = lo + (hi - lo) * (k + 1) as f64 / n;
                let s = (u + v) / 2.0;
                for chord in chords(&x.contour, x.along_x, s) {
                    let line = roof.chain(s, chord);
                    let held = self.holders(roof, s, line);
                    let mut on: Vec<(f64, Rest)> =
                        held.into_iter().map(|(t, i)| (t, Rest::Beam(i))).collect();
                    // At a hip, unless its place there would lift off or a beam is as near.
                    for t in [line.0, line.1] {
                        let Some(rest) = slant(s, t) else { continue };
                        if on.iter().any(|o| (o.0 - t).abs() <= SLANT_TOL_MM) {
                            continue;
                        }
                        let k = on.partition_point(|o| o.0 < t);
                        on.insert(k, (t, rest));
                        let ps: Vec<f64> = on.iter().map(|o| o.0).collect();
                        if shares(chord.0, chord.1, &ps)[k] < 0.0 {
                            on.remove(k);
                        }
                    }
                    strips.push(Strip {
                        lo: u,
                        hi: v,
                        chord,
                        on,
                    });
                }
            }
        }
        let at = |s: f64, pos: f64| {
            let (s, pos) = (s.round() as i64, pos.round() as i64);
            if x.along_x {
                (pos, s)
            } else {
                (s, pos)
            }
        };
        // What of a load lies on a strip: from where to where along it, and how much there.
        let lies = |on: &[Patch], g: &Strip| -> Vec<(f64, f64, f64)> {
            let s = (g.lo + g.hi) / 2.0;
            let of = |q: &Patch| {
                let all = chords(&q.contour, x.along_x, s).into_iter();
                let kpa = q.kpa;
                all.map(move |c| (c.0, c.1, kpa)).collect::<Vec<_>>()
            };
            let all = on.iter().flat_map(of);
            all.map(|(a, b, kpa)| (a.max(g.chord.0), b.min(g.chord.1), kpa))
                .filter(|c| c.0 < c.1)
                .collect()
        };
        // The same by the supports of a strip: metres of it times what lies there.
        let to = |on: &[Patch], g: &Strip, ps: &[f64]| -> Vec<f64> {
            let mut out = vec![0.0; ps.len()];
            for (a, b, kpa) in lies(on, g) {
                for (sum, r) in out.iter_mut().zip(shares(a, b, ps)) {
                    *sum += r * kpa;
                }
            }
            out
        };
        for (t, on) in loads {
            // The lines of one beam one after another, so that equal ones join.
            let mut lines: BTreeMap<usize, Vec<(f64, f64, f64)>> = BTreeMap::new();
            let mut ends: BTreeMap<(usize, (i64, i64)), f64> = BTreeMap::new();
            let mut along: BTreeMap<usize, Vec<(f64, f64)>> = BTreeMap::new();
            let mut lost = 0.0;
            for g in &strips {
                let (c0, c1) = g.chord;
                if !g.on.is_empty() {
                    let ps: Vec<f64> = g.on.iter().map(|o| o.0).collect();
                    for (r, (_, rest)) in to(on, g, &ps).into_iter().zip(&g.on) {
                        match rest {
                            Rest::Beam(i) => {
                                let q = r / 1000.0;
                                lines.entry(*i).or_default().push((g.lo, g.hi, q));
                            }
                            Rest::Slant(i, t) => {
                                let kn = r * (g.hi - g.lo) * 1e-6;
                                along.entry(*i).or_default().push((*t, kn));
                            }
                        }
                    }
                    continue;
                }
                // Beyond the last beams: the nearest strip that has some takes it at its
                // edge.
                let mid = (g.lo + g.hi) / 2.0;
                let near = strips
                    .iter()
                    .filter(|o| !o.on.is_empty() && o.chord.0 < c1 && c0 < o.chord.1)
                    .min_by(|a, b| {
                        let far = |o: &Strip| (o.lo - mid).max(mid - o.hi);
                        far(a).total_cmp(&far(b))
                    });
                let all: f64 = lies(on, g).iter().map(|c| (c.1 - c.0) * c.2).sum();
                let kn = all * (g.hi - g.lo) * 1e-6;
                let Some(o) = near else {
                    lost += kn;
                    continue;
                };
                let edge = if o.lo > mid { o.lo } else { o.hi };
                let ps: Vec<f64> = o.on.iter().map(|q| q.0).collect();
                for (r, (pos, rest)) in to(on, g, &ps).into_iter().zip(&o.on) {
                    let kn = r * (g.hi - g.lo) * 1e-6;
                    match rest {
                        Rest::Beam(i) => *ends.entry((*i, at(edge, *pos))).or_default() += kn,
                        Rest::Slant(i, t) => along.entry(*i).or_default().push((*t, kn)),
                    }
                }
            }
            for (i, v) in along {
                for (i, q, kn) in self.off_slant(&slants[i], &v) {
                    *ends.entry((i, q)).or_default() += kn;
                }
            }
            for (i, v) in lines {
                let (id, pos) = (self.f.bars[i].id.clone(), self.f.bars[i].seg.pos as f64);
                for (lo, hi, q) in v {
                    self.line(&id, t, at(lo, pos), at(hi, pos), [q, q]);
                }
            }
            for ((i, q), kn) in ends {
                let id = self.f.bars[i].id.clone();
                self.point(&id, t, q, kn);
            }
            if lost > 0.0 {
                self.lost(lost, t, false);
            }
        }
    }

    /// What lies on the roofs where the ground bears `ground_kpa`, by the cases: first those
    /// who mend a roof or the snow as it falls, whichever asks more of it by the design loads
    /// (the factor of snow is the larger), then every way the wind carries the snow that asks
    /// more than they do.
    fn above(&self, norms: &dyn NormPackage, ground_kpa: f64) -> (Vec<Above>, Fallen) {
        let p = self.f.p;
        let snow = snow_ways(p, norms, ground_kpa);
        let repair = norms.roof_load().q_kpa;
        let id = &norms.snow_case().id;
        let of_repair = norms.load_cases().iter().find(|c| c.id == *id);
        let of_repair = of_repair.map_or(0.0, |c| c.gamma_f * repair);
        let larger = |x: &Lies| most(&x.on) * norms.snow_case().gamma_f > of_repair;
        let mut ways = snow.ways.into_iter();
        let mut first = ways.next().unwrap_or_default();
        let what = match larger(&first) {
            true => LoadWhat::Snow,
            false => LoadWhat::Repair,
        };
        for q in first.on.iter_mut().flatten().flatten() {
            q.kpa = match what {
                LoadWhat::Snow => repair.max(q.kpa),
                _ => repair,
            };
        }
        let carried = ways.filter(larger).map(|x| Above {
            what: LoadWhat::Snow,
            more_on: x.more_on,
            on: x.on,
            on_terraces: x.on_terraces,
        });
        let first = Above {
            what,
            more_on: None,
            on: first.on,
            on_terraces: first.on_terraces,
        };
        let fallen = Fallen {
            ground: ground_kpa,
            at_wall: snow.at_wall,
            in_valley: snow.in_valley,
        };
        (std::iter::once(first).chain(carried).collect(), fallen)
    }

    /// The snow on the terraces on roofs, in the cases of what lies on the others, and the water that
    /// stands there in a case of its own, the last one.
    fn on_terraces(&mut self, above: &[Above]) {
        let p = self.f.p;
        let l = self.f.levels.iter();
        let l: Vec<_> = l.map(|l| l.id.clone()).collect();
        for (i, (room, sky)) in terrace::terraces(p).enumerate() {
            let from = Some(room.id.as_str());
            let under = |s: &&Plate| s.kind == PlateKind::Floor && l[s.level] == room.level;
            let mut put: Vec<(Tag, f64, Poly)> = Vec::new();
            for (k, a) in above.iter().enumerate() {
                let t = tag(ON_ROOF + k, LoadWhat::Snow, from);
                let on = a.on_terraces.get(i).into_iter().flatten();
                put.extend(on.map(|q| (t.clone(), q.kpa, q.contour.clone())));
            }
            let water = tag(ON_ROOF + above.len(), LoadWhat::Water, from);
            put.push((water, water_kpa(room, sky), poly(&room.contour).to_ccw()));
            for (t, kpa, body) in put {
                let plates = self.f.plates.iter().filter(under);
                let parts: Vec<(String, Poly, Vec<Poly>)> = plates
                    .flat_map(|s| clip(&body, s).into_iter().map(|c| (s.id.clone(), c.0, c.1)))
                    .collect();
                for (id, c, holes) in parts {
                    if net(&c, &holes) > 0 {
                        self.area(&id, t.clone(), kpa, &c, &holes);
                    }
                }
            }
        }
    }

    /// The parts of the plane of a flat roof over the slabs of the roof under it.
    fn over_slabs(
        &self,
        kind: RoofKind,
        contour: &Poly,
        plane: &sikkatu_model::RoofPlane,
    ) -> Vec<(usize, Poly, Vec<Poly>)> {
        let low = plane.points.iter().map(|q| q.2 .0).min().unwrap_or(0);
        let mut out = Vec::new();
        for (i, s) in self.f.plates.iter().enumerate() {
            let near = (s.top - low).abs() <= struct_rules().roof.post_mm;
            if kind == RoofKind::Flat && s.kind == PlateKind::Roof && near {
                let parts = clip(contour, s).into_iter().filter(|(c, h)| net(c, h) > 0);
                out.extend(parts.map(|(c, h)| (i, c, h)));
            }
        }
        out
    }

    /// The roofs: their weight and what lies on them in each case.
    fn roofs(&mut self, above: &[Above]) {
        let p = self.f.p;
        let water = usize::from(terrace::terraces(p).next().is_some());
        self.loads.resize(ON_ROOF + above.len() + water, Vec::new());
        let cases = || above.iter().enumerate().map(|(k, a)| (ON_ROOF + k, a));
        for (i, r) in p.arch.roofs.iter().enumerate() {
            let from = Some(r.id.as_str());
            let laid = weights().roof(r.kind).kpa();
            // The panels and the plants over it, by the metre of its slope: they come from the
            // roof like its covering.
            let more: Vec<(Tag, f64)> = over_roofs(p)
                .filter_map(|t| Some((tag(1, LoadWhat::Thing, from), over(&t, r)?)))
                .collect();
            let slopes: Vec<Option<Slope>> =
                r.planes.iter().map(|q| Slope::of(&q.points)).collect();
            let slants = self.slants(r, &slopes.iter().flatten().collect::<Vec<_>>());
            for (j, plane) in r.planes.iter().enumerate() {
                let Some(x) = &slopes[j] else {
                    continue;
                };
                // The slab of a flat roof, rafters where there is none.
                let over = self.over_slabs(r.kind, &x.contour, plane);
                for (s, c, holes) in &over {
                    let id = self.f.plates[*s].id.clone();
                    self.area(&id, tag(2, LoadWhat::Roof, from), laid, c, holes);
                    // A flat plane has the same all over it.
                    for (case, a) in cases() {
                        for q in a.on[i][j].iter().take(1) {
                            self.area(&id, tag(case, a.what, from), q.kpa, c, holes);
                        }
                    }
                    for (t, kpa) in &more {
                        self.area(&id, t.clone(), *kpa, c, holes);
                    }
                }
                if over.is_empty() {
                    let all = |kpa: f64| {
                        let contour = x.contour.clone();
                        vec![Patch { contour, kpa }]
                    };
                    let mut loads = vec![(tag(2, LoadWhat::Roof, from), all(laid * x.long))];
                    let lies =
                        |(case, a): (usize, &Above)| (tag(case, a.what, from), a.on[i][j].clone());
                    loads.extend(cases().map(lies));
                    let on_slope = more.iter().map(|(t, kpa)| (t.clone(), all(kpa * x.long)));
                    loads.extend(on_slope);
                    let one_way = slopes.iter().flatten().filter(|o| o.along_x == x.along_x);
                    self.rafters(x, &Slopes(one_way.collect()), &slants, &loads);
                }
            }
        }
    }
}

// ---------------------------------------------------------------- what lies on what

/// An even load on a part of the house that is not of the frame, as it lies there: the frame
/// gets it through the rafters and the flights.
pub(crate) struct Lying {
    pub case: usize,
    pub what: LoadWhat,
    pub on: String,
    pub points: Vec<Xyz>,
    /// By the square metre of the plan.
    pub kpa: f64,
}

/// What lies on the roofs with rafters and on the stairs of `p`.
pub(crate) fn lying(p: &Project) -> Vec<Lying> {
    let Some(norms) = sikkatu_norms::package(p.meta.norm_package.as_str()) else {
        return Vec::new();
    };
    let b = Builder::new(p);
    let (above, _) = b.above(norms, snow_of(p).ground_kpa().unwrap_or(0.0));
    let mut out = Vec::new();
    for (i, r) in p.arch.roofs.iter().enumerate() {
        let thick = sikkatu_model::catalog::roof_rules().of(r.kind).thickness_mm;
        for (j, plane) in r.planes.iter().enumerate() {
            let Some(x) = Slope::of(&plane.points) else {
                continue;
            };
            if !b.over_slabs(r.kind, &x.contour, plane).is_empty() {
                continue;
            }
            // On its covering: the plane is the underside.
            let top = plane.points.iter();
            let top = top.map(|q| Xyz::new(q.0 .0, q.1 .0, q.2 .0 + thick));
            let points: Vec<Xyz> = top.collect();
            // A part of the plane: its corners at the height of the plane there.
            let part = |c: &Poly| -> Vec<Xyz> {
                let at = |q: &Pt| {
                    let z = x.z(q.x as f64, q.y as f64).round() as i64;
                    Xyz::new(q.x, q.y, z + thick)
                };
                c.points().iter().map(at).collect()
            };
            let laid = weights().roof(r.kind).kpa() * x.long;
            let mut lie = vec![(2, LoadWhat::Roof, points.clone(), laid)];
            for (k, a) in above.iter().enumerate() {
                let on = &a.on[i][j];
                lie.extend(on.iter().map(|q| {
                    let whole = on.len() == 1;
                    let points = if whole {
                        points.clone()
                    } else {
                        part(&q.contour)
                    };
                    (ON_ROOF + k, a.what, points, q.kpa)
                }));
            }
            let more = over_roofs(p).filter_map(|t| over(&t, r));
            lie.extend(more.map(|kpa| (1, LoadWhat::Thing, points.clone(), kpa * x.long)));
            for (case, what, points, kpa) in lie {
                out.push(Lying {
                    case,
                    what,
                    on: r.id.to_string(),
                    points,
                    kpa,
                });
            }
        }
    }
    let people = norms.floor_load(RoomKind::Stair).map_or(0.0, |q| q.q_kpa);
    for s in &p.arch.stairs {
        let (Some(body), Some(from)) = (stair_body(p, s), level(p, &s.from)) else {
            continue;
        };
        for x in body.flights.iter().chain(&body.landings) {
            let q = |t: f64, across: f64, high: f64| {
                let (x, y) = stair_at(s, t, across);
                let z = from.elevation_mm.0 + high.round() as i64;
                Xyz::new(x, y, z)
            };
            let points = vec![
                q(x.at[0], x.across[0], x.high[0]),
                q(x.at[1], x.across[0], x.high[1]),
                q(x.at[1], x.across[1], x.high[1]),
                q(x.at[0], x.across[1], x.high[0]),
            ];
            for (case, what, kpa) in [
                (1, LoadWhat::Stair, part_kpa(x)),
                (3, LoadWhat::People, people),
            ] {
                out.push(Lying {
                    case,
                    what,
                    on: s.id.to_string(),
                    points: points.clone(),
                    kpa,
                });
            }
        }
    }
    out
}

/// The layers of a terrace on a roof in words, each as thick as it is by the door.
fn terrace_layers(b: &terrace::Buildup) -> String {
    let t = texts();
    let one = |x: &terrace::Laid| {
        let name = t.layers.get(x.key).map_or(x.key, String::as_str);
        let mm = match x.mm {
            [a, b] if a < b => format!("{a}\u{2013}{b}"),
            [_, b] => b.to_string(),
        };
        t.layer_mm.replace("{name}", name).replace("{mm}", &mm)
    };
    let all: Vec<String> = b.layers.iter().map(one).collect();
    all.join(", ")
}

/// The point of a stair `t` along its first flight and `across` from the right hand of one
/// who goes up it.
fn stair_at(s: &Stair, t: f64, across: f64) -> (i64, i64) {
    let (a, b) = (s.rect.min, s.rect.max);
    let (t, c) = (t.round() as i64, across.round() as i64);
    match s.start_or_default() {
        StairStart::XMin => (a.0 .0 + t, a.1 .0 + c),
        StairStart::XMax => (b.0 .0 - t, b.1 .0 - c),
        StairStart::YMin => (b.0 .0 - c, a.1 .0 + t),
        StairStart::YMax => (a.0 .0 + c, b.1 .0 - t),
    }
}

// ---------------------------------------------------------------- the cases

/// A source in the words of the current language: a norm by its number and its clause, in
/// Latin letters outside Russian; what the program takes itself as such.
fn cited(s: &Source) -> String {
    if s.doc == OWN {
        return texts().own_assumption.clone();
    }
    // The number of a norm stands before its title in quotes.
    let doc = s.doc.split(" \u{ab}").next().unwrap_or(&s.doc);
    let latin = doc.replacen("\u{421}\u{41f} ", "SP ", 1);
    if latin == doc || current() == Lang::Ru {
        return format!("{doc}, {}", s.clause);
    }
    let clause = s.clause.split(',').next().unwrap_or("");
    let number = |c: char| c.is_ascii_digit() || c == '.';
    if clause.is_empty() || !clause.chars().all(number) {
        return latin;
    }
    format!("{latin}, {clause}")
}

/// The layers in words: "tile 12 mm, screed 50 mm".
fn layers(l: &Laid) -> String {
    let t = texts();
    let one = |x: &sikkatu_norms::weights::Layer| {
        let name = t
            .layers
            .get(&x.key)
            .cloned()
            .unwrap_or_else(|| x.key.clone());
        match x.t_mm {
            Some(mm) => t
                .layer_mm
                .replace("{name}", &name)
                .replace("{mm}", &num(mm)),
            None => name,
        }
    };
    let all: Vec<String> = l.layers.iter().map(one).collect();
    all.join(", ")
}

/// A kind of room as the data name it.
pub(crate) fn kind_key(k: RoomKind) -> String {
    let v = serde_json::to_value(k).ok();
    v.and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default()
}

/// The word for a kind of thing in the current language (object `things`).
pub fn thing_word(kind: ThingKind) -> String {
    #[derive(Deserialize)]
    #[serde(transparent)]
    struct Names(BTreeMap<ThingKind, String>);
    static N: ByLang<Names> = ByLang::new();
    let names = &object::<Names>(TextFile::Texts, "things", &N).0;
    names.get(&kind).cloned().unwrap_or_default()
}

/// What the user calls a thing, else the word for it.
pub fn thing_name(t: &Thing) -> String {
    t.name.clone().unwrap_or_else(|| thing_word(t.kind))
}

/// Who has spoken of a thing: the user in their words.
fn said(source: &sikkatu_model::Source) -> String {
    match source {
        sikkatu_model::Source::User { quote, .. } => texts().said.replace("{quote}", quote),
        _ => texts().own_assumption.clone(),
    }
}

/// What the weight of doors and windows is said of among the numbers of `lc-2`.
pub(crate) const OPENING: &str = "opening";

/// The numbers the loads of each case were made with.
fn values(
    p: &Project,
    norms: &dyn NormPackage,
    above: &[Above],
    snow: &Fallen,
) -> Vec<Vec<LoadValue>> {
    let t = texts();
    let w = weights();
    let water = usize::from(terrace::terraces(p).next().is_some());
    let mut out: Vec<Vec<LoadValue>> = vec![Vec::new(); ON_ROOF + above.len() + water];
    let mut add = |case: usize, what, of: Vec<String>, value: f64, per, text: String, source| {
        let value = Real(round3(value));
        // One line for two roofs alike.
        let same = |x: &&mut LoadValue| {
            let made = x.what == what && x.per == per && x.value == value;
            made && x.text == text && x.source == source
        };
        if let Some(x) = out[case].iter_mut().find(same) {
            x.of.extend(of);
            return;
        }
        out[case].push(LoadValue {
            what,
            of,
            value,
            per,
            text,
            source,
        });
    };
    let mut concretes: Vec<&MatId> = Vec::new();
    let st = &p.structure;
    let all = st.columns.iter().map(|c| &c.material);
    let all = all.chain(st.beams.iter().map(|b| &b.material));
    let all = all.chain(st.slabs.iter().map(|b| &b.material));
    for m in all.chain(st.footings.iter().map(|b| &b.material)) {
        if !concretes.contains(&m) {
            concretes.push(m);
        }
    }
    concretes.sort();
    for id in concretes {
        if let Some(m) = p.lib.materials.iter().find(|m| &m.id == id) {
            let kn = m.density_kg_m3.0 * G / 1000.0;
            let text = t
                .concrete
                .replace("{grade}", &m.grade)
                .replace("{density}", &num(m.density_kg_m3.0));
            let of = vec![id.to_string()];
            add(
                0,
                LoadWhat::Frame,
                of,
                kn,
                LoadPer::Volume,
                text,
                t.own_data.clone(),
            );
        }
    }
    let used: Vec<RoomKind> = p.arch.spaces.iter().map(|s| s.kind).collect();
    let covered = p.arch.spaces.iter().filter(|s| s.open_sky.is_none());
    let covered: Vec<RoomKind> = covered.map(|s| s.kind).collect();
    for (kinds, laid) in w.floors() {
        let of: Vec<String> = kinds
            .iter()
            .filter(|k| covered.contains(k))
            .map(|k| kind_key(*k))
            .collect();
        if !of.is_empty() {
            let (text, source) = (layers(laid), cited(&laid.source));
            add(
                1,
                LoadWhat::Floor,
                of,
                laid.kpa(),
                LoadPer::Plan,
                text,
                source,
            );
        }
    }
    for (s, sky) in terrace::terraces(p) {
        let b = terrace::buildup(s, sky);
        let of = vec![s.id.to_string()];
        let (kpa, text) = (b.kg_m2() * G / 1000.0, terrace_layers(&b));
        let own = t.own_assumption.clone();
        add(
            1,
            LoadWhat::Floor,
            of.clone(),
            kpa,
            LoadPer::Plan,
            text,
            own,
        );
        let mm = terrace::water_mm(s, sky);
        let head = terrace::terrace_rules().overflow.head_mm;
        let text = t.water.replace("{mm}", &num(mm as f64));
        let text = text.replace("{head}", &num(head as f64));
        let (case, own) = (ON_ROOF + above.len(), t.own_assumption.clone());
        add(
            case,
            LoadWhat::Water,
            of,
            water_kpa(s, sky),
            LoadPer::Plan,
            text,
            own,
        );
    }
    let c = &w.ceiling;
    let (text, source) = (layers(c), cited(&c.source));
    add(
        1,
        LoadWhat::Ceiling,
        Vec::new(),
        c.kpa(),
        LoadPer::Plan,
        text,
        source,
    );
    for ty in &p.lib.wall_types {
        let Some(m) = p.lib.materials.iter().find(|m| m.id == ty.material) else {
            continue;
        };
        if !p.arch.walls.iter().any(|w| w.wall_type == ty.id) {
            continue;
        }
        let kpa = kn_mm3(m.density_kg_m3.0) * ty.thickness_mm.0 as f64 * 1e6;
        let said = if plastered(m) { &t.wall } else { &t.wall_bare };
        let text = said
            .replace("{grade}", &m.grade)
            .replace("{mm}", &ty.thickness_mm.0.to_string())
            .replace("{density}", &num(m.density_kg_m3.0));
        let of = vec![ty.id.to_string()];
        add(
            1,
            LoadWhat::Wall,
            of.clone(),
            kpa,
            LoadPer::Face,
            text,
            t.own_data.clone(),
        );
        for l in &ty.outside {
            let of_layer = |m: &&sikkatu_model::Material| Some(&m.id) == l.material.as_ref();
            let Some(m) = p.lib.materials.iter().find(of_layer) else {
                continue;
            };
            let kpa = kn_mm3(m.density_kg_m3.0) * l.thickness_mm.0 as f64 * 1e6;
            let said = if l.stands {
                &t.wall_facing
            } else {
                &t.wall_before
            };
            let text = said
                .replace("{grade}", &m.grade)
                .replace("{mm}", &l.thickness_mm.0.to_string())
                .replace("{density}", &num(m.density_kg_m3.0));
            let source = t.own_data.clone();
            add(
                1,
                LoadWhat::Wall,
                of.clone(),
                kpa,
                LoadPer::Face,
                text,
                source,
            );
        }
    }
    let o = &w.opening;
    let (text, source) = (layers(o), cited(&o.source));
    let of = vec![OPENING.to_string()];
    add(1, LoadWhat::Wall, of, o.kpa(), LoadPer::Face, text, source);
    for s in &p.arch.stairs {
        let kpa = stair_kpa(p, s);
        let text = t.stair.replace("{layers}", &layers(&w.stair));
        let of = vec![s.id.to_string()];
        let source = cited(&w.stair.source);
        add(1, LoadWhat::Stair, of, kpa, LoadPer::Plan, text, source);
    }
    if st.footings.iter().any(|f| f.kind == FootingKind::PileCap) {
        let kn = w.soil_kg_m3 * G / 1000.0;
        let source = cited(&w.soil_source);
        add(
            1,
            LoadWhat::Soil,
            Vec::new(),
            kn,
            LoadPer::Volume,
            t.soil.clone(),
            source,
        );
    }
    for x in standing(p, &p.levels.iter().collect::<Vec<_>>()) {
        let sides = [x.rect.x1 - x.rect.x0, x.rect.y1 - x.rect.y0];
        let [a, b] = sides.map(|v| num2(v as f64 / 1000.0));
        let text = t.thing.replace("{name}", &thing_name(x.thing));
        let text = text.replace("{kg}", &num(x.kn * 1000.0 / G));
        let text = text.replace("{w}", &a).replace("{d}", &b);
        let kpa = x.kn / x.rect.area() as f64 * 1e6;
        let of = vec![x.thing.id.to_string()];
        let source = said(&x.thing.source);
        add(1, LoadWhat::Thing, of, kpa, LoadPer::Plan, text, source);
    }
    for r in &p.arch.roofs {
        let laid = w.roof(r.kind);
        let per = if r.kind == RoofKind::Flat {
            LoadPer::Plan
        } else {
            LoadPer::Slope
        };
        for x in over_roofs(p) {
            let Some(kpa) = over(&x, r) else { continue };
            let text = t.thing_over.replace("{name}", &thing_word(x.kind));
            let text = text.replace("{kg}", &num((kpa * 1000.0 / G).round()));
            let of = vec![r.id.to_string()];
            add(1, LoadWhat::Thing, of, kpa, per, text, said(x.source));
        }
        let of = vec![r.id.to_string()];
        let (text, source) = (layers(laid), cited(&laid.source));
        add(2, LoadWhat::Roof, of, laid.kpa(), per, text, source);
    }
    let mut people: Vec<(f64, Vec<String>, String)> = Vec::new();
    let mut kinds = used;
    if !p.arch.stairs.is_empty() {
        kinds.push(RoomKind::Stair);
    }
    kinds.sort_by_key(|k| kind_key(*k));
    kinds.dedup();
    for k in kinds {
        if let Some(q) = norms.floor_load(k) {
            let source = cited(&q.source);
            match people.iter_mut().find(|x| x.0 == q.q_kpa && x.2 == source) {
                Some(x) => x.1.push(kind_key(k)),
                None => people.push((q.q_kpa, vec![kind_key(k)], source)),
            }
        }
    }
    for (q, of, source) in people {
        add(
            3,
            LoadWhat::People,
            of,
            q,
            LoadPer::Plan,
            t.people.clone(),
            source,
        );
    }
    let q = norms.roof_load();
    let of = Vec::new;
    let (text, source) = (t.repair.clone(), cited(&q.source));
    add(
        4,
        LoadWhat::Repair,
        of(),
        q.q_kpa,
        LoadPer::Plan,
        text,
        source,
    );
    let said = p.site.snow.as_ref();
    let (text, source) = match said.and_then(|s| s.value.region) {
        Some(n) => (
            t.snow_region.replace("{region}", &n.to_string()),
            cited(&norms.snow_regions().source),
        ),
        None => (t.snow.clone(), t.own_data.clone()),
    };
    let snows = above.iter().enumerate();
    for (k, a) in snows.filter(|(_, a)| a.what == LoadWhat::Snow) {
        let mut add = |kpa, text: &str, source: &str| {
            let (text, source) = (text.to_string(), source.to_string());
            let snow = LoadWhat::Snow;
            add(ON_ROOF + k, snow, of(), kpa, LoadPer::Plan, text, source);
        };
        add(snow.ground, &text, &source);
        let most = most(&a.on);
        // On the terraces on roofs, at the wall or at the parapet.
        let drifted = a.on_terraces.iter().flatten().map(|q| q.kpa);
        let drifted = drifted.fold(0.0, f64::max);
        if drifted > snow.ground {
            add(drifted, &t.snow_wall, &cited(&norms.snow_carried().source));
        }
        if a.more_on.is_none() {
            if most > snow.ground && snow.at_wall {
                add(most, &t.snow_wall, &t.own_assumption);
            } else if most > snow.ground && snow.in_valley {
                add(most, &t.snow_valley, &t.own_assumption);
            }
            continue;
        }
        let by = norms.snow_carried();
        for (times, text) in [(by.more, &t.snow_more), (by.less, &t.snow_less)] {
            let text = text.replace("{times}", &num(times));
            add(snow.ground * times, &text, &cited(&by.source));
        }
        if snow.at_wall && most > snow.ground * by.more {
            add(most, &t.snow_wall, &t.own_assumption);
        }
    }
    out
}

/// The cases of a house: those of the package, the last with the snow of the site when it is
/// the larger load on some roof, and one in its place for every other way the snow lies.
/// `water`: the house has a terrace on a roof, and the last case is the water on it, in place of
/// the people.
fn specs(norms: &dyn NormPackage, above: &[Above], water: bool) -> Vec<CaseSpec> {
    let mut v = norms.load_cases().to_vec();
    let last = norms.snow_case();
    if above.first().is_some_and(|a| a.what == LoadWhat::Snow) {
        v[ON_ROOF] = last.clone();
    }
    v.extend((1..above.len()).map(|k| CaseSpec {
        id: LcId::new((CASES + k) as u64),
        instead_of: Some(last.id.clone()),
        ..last.clone()
    }));
    if water {
        let people = v[3].clone();
        v.push(CaseSpec {
            id: LcId::new((ON_ROOF + above.len() + 1) as u64),
            gamma_f: terrace::terrace_rules().overflow.gamma_f,
            long_share: 0.0,
            instead_of: Some(people.id.clone()),
            source: Some(Source {
                doc: OWN.to_string(),
                edition: String::new(),
                clause: String::new(),
            }),
            ..people
        });
    }
    v
}

/// The name of a case that is not one of the package: which way the snow lies in it.
fn snow_name(t: &Texts, above: &[Above], a: &Above) -> Option<String> {
    if a.what != LoadWhat::Snow {
        return None;
    }
    let side = |s: Side| {
        let key = serde_json::to_value(s).ok()?;
        t.snow_more_case.get(key.as_str()?).cloned()
    };
    match a.more_on {
        Some(s) => side(s),
        None if above.len() > 1 => Some(t.snow_even_case.clone()),
        None => Some(t.snow_case.clone()),
    }
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

/// The loads of the house of `p`, as journal line `op` writes them, with what it would weigh
/// with other walls, the column and the pile the most comes to and what each column brings to
/// the foundation.
pub fn build(p: &Project, op: u64) -> Result<(Loads, LoadsReport), NoLoads> {
    let (mut loads, report) = cases_of(p, op)?;
    for kind in Masonry::ALL {
        let mut other = p.clone();
        build_walls(&mut other, kind, op);
        if let Some(t) = cases_of(&other, op)?.0.house_t {
            loads.house_t_if.insert(kind, t);
        }
    }
    let way = way_down(p, &loads);
    if !way.loose.is_empty() {
        return Err(NoLoads::OnNothing(way.loose));
    }
    let st = &p.structure;
    let t = |kn: f64| Real(round1(kn / G));
    // The first of equal ones.
    let more = |a: f64, b: f64| b > a + 1e-6;
    let column = st.columns.iter().map(|c| (&c.id, way.kn(c.id.as_str())));
    let column = column.reduce(|a, b| if more(a.1, b.1) { b } else { a });
    // By the share of what it may carry, where that is known of every pile.
    let known = st.piles.iter().all(|q| q.allow_kn.is_some());
    let share = |q: &Pile| {
        let allow = q.allow_kn.filter(|_| known).map_or(1.0, |v| v.0);
        way.kn(q.id.as_str()) / allow
    };
    let piles = st.piles.iter();
    let pile = piles.reduce(|a, b| if more(share(a), share(b)) { b } else { a });
    loads.heaviest = column.map(|(id, kn)| Heaviest {
        column: id.clone(),
        column_t: t(kn),
        pile: pile.map(|q| q.id.clone()),
        pile_t: pile.map(|q| t(way.kn(q.id.as_str()))),
        pile_allow_t: pile.and_then(|q| q.allow_kn).map(|v| t(v.0)),
    });
    // One that stands on another column or on a beam brings nothing to the foundation.
    let above = |id: &str| {
        let on = way.passes.iter().filter(|x| x.from == id);
        let foundation = |to: &str| st.footings.iter().any(|f| f.id.as_str() == to);
        on.clone().count() > 0 && !on.clone().any(|x| foundation(&x.to))
    };
    let feet = st.columns.iter().filter(|c| !above(c.id.as_str()));
    let feet = feet.map(|c| (c.id.clone(), t(way.kn(c.id.as_str()))));
    loads.at_foot = feet.collect();
    Ok((loads, report))
}

/// The cases alone.
fn cases_of(p: &Project, op: u64) -> Result<(Loads, LoadsReport), NoLoads> {
    let st = &p.structure;
    let norms = sikkatu_norms::package(p.meta.norm_package.as_str()).ok_or(NoLoads::NoFrame)?;
    if st.columns.is_empty() || (st.beams.is_empty() && st.slabs.is_empty()) {
        return Err(NoLoads::NoFrame);
    }
    let lost = homeless(p);
    if !lost.is_empty() {
        let lost = lost.into_iter().map(|(t, why)| (t.id.to_string(), why));
        return Err(NoLoads::NoPlace(lost.collect()));
    }
    let snow = snow_of(p);
    let ground_kpa = snow.ground_kpa().ok_or(NoLoads::Snow)?;
    let mut b = Builder::new(p);
    let (above, fallen) = b.above(norms, ground_kpa);
    let concrete_m3 = b.frame();
    b.floors(norms);
    b.walls();
    b.facings();
    b.stairs(norms);
    b.things();
    b.soil();
    b.roofs(&above);
    b.on_terraces(&above);
    if !b.nothing.is_empty() {
        let mut ids = b.nothing;
        ids.sort_by(|x, y| cmp_ids(x, y));
        ids.dedup();
        return Err(NoLoads::OnNothing(ids));
    }
    let t = texts();
    let origin = Origin::new(op, "loads.build");
    let mut values = values(p, norms, &above, &fallen);
    let mut cases: Vec<LoadCase> = Vec::new();
    let water = terrace::terraces(p).next().is_some();
    for (i, c) in specs(norms, &above, water).into_iter().enumerate() {
        let loads = std::mem::take(&mut b.loads[i]);
        let total: f64 = loads.iter().map(Load::kn).sum::<f64>() + 0.0;
        let on_roof = i.checked_sub(ON_ROOF).and_then(|k| above.get(k));
        let name = on_roof
            .and_then(|a| snow_name(t, &above, a))
            .or_else(|| (water && i == ON_ROOF + above.len()).then(|| t.water_case.clone()))
            .or_else(|| t.cases.get(c.id.as_str()).cloned());
        let name = name.unwrap_or_default();
        cases.push(LoadCase {
            id: LcId::new(i as u64 + 1),
            name,
            nature: c.nature,
            gamma_f: Real(c.gamma_f),
            long_share: Real(c.long_share),
            instead_of: c.instead_of,
            source: c.source.as_ref().map(cited).unwrap_or_default(),
            values: std::mem::take(&mut values[i]),
            loads,
            total_kn: Real(round1(total)),
            total_t: Real(round1(total / G)),
            origin: Some(origin.clone()),
        });
    }
    let house: f64 = cases[..3].iter().map(|c| c.total_kn.0).sum();
    let hash = |r: Result<_, serde_json::Error>| r.expect("a block of a model is written");
    Ok((
        Loads {
            built_from: Some(LoadsBuiltFrom {
                structure: hash(content_hash(&p.structure)),
                arch: hash(content_hash(&p.arch)),
                lib: hash(lib_loads_hash(p)),
                site: hash(site_loads_hash(p)),
                norms: norms.hash().clone(),
            }),
            house_t: Some(Real(round1(house / G))),
            cases,
            ..Loads::default()
        },
        LoadsReport {
            concrete_m3: round1(concrete_m3),
            ground_kn: round1(b.ground_kn),
            snow_kpa: match snow {
                SnowHere::Said(s) => Some(s.ground_kpa.0),
                _ => None,
            },
        },
    ))
}
