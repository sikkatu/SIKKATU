// SPDX-License-Identifier: AGPL-3.0-or-later
//! How snow lies on the roofs of a house (PR 5.7): as it falls, with more of it in a valley
//! and at the wall of a higher part of the house, and as the wind carries it over the ridges,
//! to each side of the house in turn.
//!
//! Every way is a case of the loads of its own, and they stand in place of each other: snow
//! lies one way at a time. Whoever works out the roof itself, its rafters and what they lie
//! on, takes the snow from here ([`snow_ways`]), so that the roof and the frame bear the same.
//!
//! * Guards keep it from sliding off, so a steep plane bears as much as a flat one: the table of
//!   the package for steep slopes is that of a roof nothing holds the snow on. EN 1991-1-3 says
//!   the same (5.3.3, 2), and the rafters are chosen for it.
//! * The wind carries snow over a ridge between two planes of one roof that look to opposite
//!   sides of the house, when the package has it for their angles. A hip roof has two such
//!   pairs: along the ridge and across it. All the roofs of the house have the same wind.
//! * Where it comes to there is more on every plane of that side, whatever its angle: a flat
//!   part below a steep one catches it. On the side it comes from there is less only on the
//!   planes the package names. So a roof of such sides bears more than fell, never less.
//! * In a valley the snow of two slopes gathers. Along each rafter that ends at the valley it
//!   grows less evenly from the line of the valley to the top; here the lower half of the
//!   rafter has what lies on it on average, and the upper half too.
//! * At the wall of a higher part of the house it lies as the package says, whatever the wind.
//! * On a terrace on the roof of the lower storey it drifts to that wall from both roofs, and to
//!   the parapet round it ([`on_terrace`]); where both reach, there lies the more of the two.

use sikkatu_geom::{without, Poly, Pt};
use sikkatu_model::extent::line_inside;
use sikkatu_model::roof::{edges, slopes_of, EdgeKind, Slope};
use sikkatu_model::terrace::{buildup, drop_mm, parapet_of, parapet_top_mm, terraces};
use sikkatu_model::units::poly;
use sikkatu_model::{OpenSky, Project, Side, Space, Wall};
use sikkatu_norms::{Beside, Drift, NormPackage};

use crate::frame::chords;

/// A part of a plane of a roof with even snow on it.
#[derive(Clone, Debug, PartialEq)]
pub struct Patch {
    /// From above, counterclockwise.
    pub contour: Poly,
    /// By the square metre of the plan.
    pub kpa: f64,
}

/// The snow on each plane of each roof, in their order in the model; nothing on a plane that is
/// none.
pub type OnRoofs = Vec<Vec<Vec<Patch>>>;

/// One way the snow lies.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lies {
    /// The side of the house whose slopes the wind has carried it to; none as it falls.
    pub more_on: Option<Side>,
    pub on: OnRoofs,
    /// On the terraces on roofs, in the order of `sikkatu_model::terrace::terraces`.
    pub on_terraces: Vec<Vec<Patch>>,
}

/// The snow on the roofs of a house: as it falls, then every way the wind carries it.
#[derive(Clone, Debug, PartialEq)]
pub struct Snowfall {
    pub ways: Vec<Lies>,
    /// Whether some of it gathers at a wall, and in a valley.
    pub at_wall: bool,
    pub in_valley: bool,
}

/// A plane of a roof with what the snow asks of it.
struct OnRoof {
    contour: Poly,
    /// The side it looks to; none for a flat one.
    looks: Option<Side>,
    degrees: f64,
    /// How far the house rises beside it over its highest point, mm.
    step: i64,
}

impl OnRoof {
    fn whole(&self, kpa: f64) -> Vec<Patch> {
        vec![Patch {
            contour: self.contour.clone(),
            kpa,
        }]
    }
}

/// The largest load by the square metre of the plan.
pub fn most(on: &OnRoofs) -> f64 {
    let all = on.iter().flatten().flatten();
    all.map(|q| q.kpa).fold(0.0, f64::max)
}

/// The side a plane that rises so along x and y looks to.
fn looks([x, y]: [f64; 2]) -> Option<Side> {
    match (x.abs() > y.abs(), x > 0.0, y > 0.0) {
        _ if x == 0.0 && y == 0.0 => None,
        (true, true, _) => Some(Side::W),
        (true, false, _) => Some(Side::E),
        (false, _, true) => Some(Side::S),
        (false, _, false) => Some(Side::N),
    }
}

fn opposite(s: Side) -> Side {
    match s {
        Side::N => Side::S,
        Side::S => Side::N,
        Side::E => Side::W,
        Side::W => Side::E,
    }
}

/// The step from a lower roof up to the top of the house beside it, mm: a wall of a higher
/// storey stands on the roof or at its edge. `z` is its highest point.
fn step_beside(p: &Project, roof: &Poly, z: i64) -> i64 {
    let mut high = 0;
    for w in &p.arch.walls {
        let Some(l) = p.levels.iter().find(|l| l.id == w.level) else {
            continue;
        };
        if !w.external || l.elevation_mm.0 + w.height_mm.0 <= z || l.elevation_mm.0 < z - 1000 {
            continue;
        }
        let (a, b) = ((w.a.0 .0, w.a.1 .0), (w.b.0 .0, w.b.1 .0));
        let along = line_inside(a, b, roof, &[]);
        let beside: f64 = along.iter().map(|(u, v)| v - u).sum();
        if beside > 0.0 {
            high = high.max(l.elevation_mm.0 + w.most_height().0 - z);
        }
    }
    // The storeys over that wall go on up.
    if high > 0 {
        let top = p.levels.iter().map(|l| l.elevation_mm.0 + l.height_mm.0);
        high = high.max(top.max().unwrap_or(z) - z);
    }
    high
}

/// The planes of the roofs, `None` for one that is no plane.
fn planes(p: &Project) -> Vec<Vec<Option<OnRoof>>> {
    let of = |q: &sikkatu_model::RoofPlane| {
        let slope = Slope::of(q)?;
        let ring = slope.ring().iter();
        let ring = ring.map(|c| Pt::new(c[0] as i64, c[1] as i64)).collect();
        let contour = Poly::new(ring).to_ccw();
        let top = q.points.iter().map(|v| v.2 .0).max().unwrap_or(0);
        Some(OnRoof {
            looks: looks(slope.rise),
            degrees: slope.degrees(),
            step: step_beside(p, &contour, top),
            contour,
        })
    };
    let roofs = p.arch.roofs.iter();
    roofs.map(|r| r.planes.iter().map(of).collect()).collect()
}

/// A line of the snow on a terrace: along x or not, where it is, from and to, and how the snow lies
/// beside it.
struct Bank {
    along_x: bool,
    pos: i64,
    ends: [i64; 2],
    drift: Drift,
}

impl Bank {
    fn at(w: &Wall, drift: Drift) -> Bank {
        let (a, b) = ((w.a.0 .0, w.a.1 .0), (w.b.0 .0, w.b.1 .0));
        let along_x = a.1 == b.1;
        let (pos, u, v) = if along_x {
            (a.1, a.0, b.0)
        } else {
            (a.0, a.1, b.1)
        };
        Bank {
            along_x,
            pos,
            ends: [u.min(v), u.max(v)],
            drift,
        }
    }
}

/// How far the part of the storey of `w` under a roof goes from that wall: the wind sweeps the snow
/// of so much of the upper roof over it.
fn behind(p: &Project, w: &Wall) -> f64 {
    let along_x = w.a.1 == w.b.1;
    let of = |q: &sikkatu_model::Xy| if along_x { q.1 .0 } else { q.0 .0 };
    let rooms = p.arch.spaces.iter();
    let rooms = rooms.filter(|s| s.level == w.level && s.open_sky.is_none());
    let far = rooms
        .flat_map(|s| &s.contour)
        .map(|q| (of(q) - of(&w.a)).abs());
    far.max().unwrap_or(0) as f64
}

/// The snow on the terrace `s` where the ground bears `ground_kpa`, as it drifts to the walls of the
/// rooms beside it and to its parapets: in the parts their drifts cut it into, each with what lies
/// in the middle of it.
fn on_terrace(
    p: &Project,
    norms: &dyn NormPackage,
    (s, sky): (&Space, &OpenSky),
    ground_kpa: f64,
) -> Vec<Patch> {
    let whole = poly(&s.contour).to_ccw();
    if ground_kpa <= 0.0 {
        return Vec::new();
    }
    // The paving under the floor of the storey.
    let low = (drop_mm(s, sky) - buildup(s, sky).mm) as f64;
    let mut banks: Vec<Bank> = Vec::new();
    let on = |w: &&Wall| w.external && w.level == s.level && (w.a.0 == w.b.0 || w.a.1 == w.b.1);
    for w in p.arch.walls.iter().filter(on) {
        let (a, b) = ((w.a.0 .0, w.a.1 .0), (w.b.0 .0, w.b.1 .0));
        let beside = line_inside(a, b, &whole, &[]);
        if beside.iter().map(|(u, v)| v - u).sum::<f64>() <= 0.0 {
            continue;
        }
        let drift = match parapet_of(p, w) {
            Some(own) if own.id == s.id => {
                norms.snow_at_parapet(ground_kpa, parapet_top_mm() as f64 + low)
            }
            Some(_) => None,
            None => {
                let looks = |r: &sikkatu_model::Roof| r.gentlest().0;
                let deg = p.arch.roofs.iter().map(looks).fold(0.0, f64::max);
                let across = |q: &Pt| if a.1 == b.1 { q.y - a.1 } else { q.x - a.0 };
                let lower = whole.points().iter().map(|q| across(q).abs()).max();
                norms.snow_drift(&Beside {
                    ground_kpa,
                    step_mm: w.most_height().0 as f64 + low,
                    upper_mm: behind(p, w),
                    lower_mm: lower.unwrap_or(0) as f64,
                    upper_deg: deg,
                })
            }
        };
        banks.extend(drift.map(|d| Bank::at(w, d)));
    }
    // The lines that part it: its own, and half of each drift and its end.
    let mut cuts: [Vec<i64>; 2] = [Vec::new(), Vec::new()];
    for q in whole.points() {
        cuts[0].push(q.x);
        cuts[1].push(q.y);
    }
    let ends = cuts
        .clone()
        .map(|c| [c.iter().min().copied(), c.iter().max().copied()]);
    for b in &banks {
        let k = usize::from(b.along_x);
        for share in [0.5, 1.0] {
            let mm = (b.drift.wide_mm * share).round() as i64;
            cuts[k].extend([b.pos - mm, b.pos + mm]);
        }
        cuts[1 - k].extend(b.ends);
    }
    for (c, [lo, hi]) in cuts.iter_mut().zip(ends) {
        c.retain(|v| Some(*v) >= lo && Some(*v) <= hi);
        c.sort_unstable();
        c.dedup();
    }
    let mut out: Vec<Patch> = Vec::new();
    for y in cuts[1].windows(2) {
        for x in cuts[0].windows(2) {
            let mid = [(x[0] + x[1]) as f64 / 2.0, (y[0] + y[1]) as f64 / 2.0];
            let of = |b: &Bank| {
                let [along, across] = if b.along_x { mid } else { [mid[1], mid[0]] };
                let here = (b.ends[0] as f64) < along && along < b.ends[1] as f64;
                here.then(|| b.drift.times((across - b.pos as f64).abs()))
            };
            // Where nothing drifts there lies what fell.
            let times = banks.iter().filter_map(of).fold(1.0, f64::max);
            let cell = sikkatu_geom::ortho::Rect::new(x[0], y[0], x[1], y[1]).poly();
            let Ok(parts) = sikkatu_geom::intersection(&cell, &whole) else {
                continue;
            };
            out.extend(parts.shapes.into_iter().map(|q| Patch {
                contour: q.outer.to_ccw(),
                kpa: ground_kpa * times,
            }));
        }
    }
    out
}

/// The snow on the roofs of `p` where the ground bears `ground_kpa`.
pub fn snow_ways(p: &Project, norms: &dyn NormPackage, ground_kpa: f64) -> Snowfall {
    let planes = planes(p);
    // On a plane of any angle: guards hold it.
    let fell = norms.snow_on_roof(ground_kpa, 0.0);
    let gathers = |x: &OnRoof| x.step > 0 && ground_kpa > 0.0;
    let (mut at_wall, mut in_valley) = (false, false);
    let mut as_falls: OnRoofs = Vec::new();
    for (r, on) in p.arch.roofs.iter().zip(&planes) {
        let valleys = valleys(r);
        let mut out = Vec::new();
        for (j, x) in on.iter().enumerate() {
            let Some(x) = x else {
                out.push(Vec::new());
                continue;
            };
            let lines: Vec<Line> = valleys
                .iter()
                .filter(|v| v.0.contains(&j))
                .map(|v| v.1)
                .collect();
            out.push(match (gathers(x), lines.is_empty() || fell == 0.0) {
                (true, _) => {
                    at_wall = true;
                    x.whole(norms.snow_at_wall(fell, x.step))
                }
                (false, true) => x.whole(fell),
                (false, false) => {
                    in_valley = true;
                    let more = norms.snow_valley().at_line(x.degrees);
                    over_valley(x, &lines, fell, more)
                }
            });
        }
        as_falls.push(out);
    }
    let on_terraces: Vec<Vec<Patch>> = terraces(p)
        .map(|t| on_terrace(p, norms, t, ground_kpa))
        .collect();
    let mut ways = vec![Lies {
        more_on: None,
        on: as_falls,
        on_terraces: on_terraces.clone(),
    }];
    let by = norms.snow_carried();
    let looks_to = |x: &OnRoof, side: Side| x.looks == Some(side) && by.on(x.degrees);
    for side in [Side::N, Side::E, Side::S, Side::W] {
        // A roof with a ridge between this side and the opposite one.
        let has = |on: &Vec<Option<OnRoof>>, side: Side| {
            let mut on = on.iter().flatten();
            on.any(|x| looks_to(x, side) && !gathers(x))
        };
        let ridge = |on: &&Vec<Option<OnRoof>>| has(on, side) && has(on, opposite(side));
        if ground_kpa <= 0.0 || planes.iter().find(ridge).is_none() {
            continue;
        }
        let on_plane = |on: &Vec<Option<OnRoof>>, x: &OnRoof| {
            if gathers(x) {
                return x.whole(norms.snow_at_wall(fell, x.step));
            }
            let times = match ridge(&on) {
                true if x.looks == Some(side) => by.more,
                true if looks_to(x, opposite(side)) => by.less,
                _ => 1.0,
            };
            x.whole(fell * times)
        };
        let of = |on: &Vec<Option<OnRoof>>| {
            let one = |x: &Option<OnRoof>| x.as_ref().map_or(Vec::new(), |x| on_plane(on, x));
            on.iter().map(one).collect()
        };
        ways.push(Lies {
            more_on: Some(side),
            on: planes.iter().map(of).collect(),
            on_terraces: on_terraces.clone(),
        });
    }
    Snowfall {
        ways,
        at_wall,
        in_valley,
    }
}

/// A line from above.
type Line = [[f64; 2]; 2];

/// Whether a plane goes up from a line along its edge.
fn rises_from(s: &Slope, [a, b]: Line) -> bool {
    let across = |v: [f64; 2]| v[1] * (b[0] - a[0]) - v[0] * (b[1] - a[1]);
    // The corner farthest from the line is on the side of the plane.
    let corners = s.ring().iter();
    let from = corners.map(|q| across([q[0] - a[0], q[1] - a[1]]));
    let far = from.fold(0.0f64, |m, d| if d.abs() > m.abs() { d } else { m });
    far * across(s.rise) > 0.0
}

/// The valleys of a roof: the planes that meet in each, by their places, and its line. Where a
/// steep plane goes over into a flatter one below it the roof bends the same way, but one of
/// the two falls away from the line, and nothing gathers.
fn valleys(r: &sikkatu_model::Roof) -> Vec<([usize; 2], Line)> {
    // The edges count the planes without those that are none.
    let real: Vec<usize> = (0..r.planes.len())
        .filter(|j| Slope::of(&r.planes[*j]).is_some())
        .collect();
    let slopes = slopes_of(r);
    let all = edges(&slopes);
    let of = |e: &sikkatu_model::roof::Edge| {
        let line = [e.a, e.b].map(|q| [q[0], q[1]]);
        let both = [e.plane, e.with?];
        let rises = both.iter().all(|i| rises_from(&slopes[*i], line));
        (e.kind == EdgeKind::Valley && rises).then(|| (both.map(|i| real[i]), line))
    };
    all.iter().filter_map(of).collect()
}

/// How far the end of a rafter may lie beside the valley it ends at, mm: the corners of the
/// planes are whole millimetres.
const BESIDE_MM: f64 = 2.0;
/// What the engine of polygons leaves along a slanting line is no part of a roof, mm².
const SLIVER_MM2: i128 = 10_000;

/// The snow on a plane whose rafters end at valleys: `kpa` as it fell, `more` times more at the
/// line of a valley, less and less up the rafter.
fn over_valley(x: &OnRoof, lines: &[Line], kpa: f64, more: f64) -> Vec<Patch> {
    let along_x = matches!(x.looks, Some(Side::E | Side::W));
    // Along the ridge, and along the rafters.
    let turn = |q: [f64; 2]| if along_x { [q[1], q[0]] } else { q };
    let ring = x.contour.points();
    let mut parts: Vec<Patch> = Vec::new();
    for [a, b] in lines.iter().map(|l| l.map(turn)) {
        let (lo, hi) = (a[0].min(b[0]).round(), a[0].max(b[0]).round());
        let mut cuts: Vec<f64> = vec![lo, hi];
        let corners = ring.iter().map(|q| turn([q.x as f64, q.y as f64])[0]);
        cuts.extend(corners.filter(|s| lo < *s && *s < hi));
        cuts.sort_by(f64::total_cmp);
        cuts.dedup();
        for w in cuts.windows(2) {
            // Where the valley is, and the rafter that ends there; its ends go straight between
            // two cuts.
            let at = |s: f64| a[1] + (b[1] - a[1]) * (s - a[0]) / (b[0] - a[0]);
            let ends = |s: f64| -> Option<[f64; 2]> {
                let near = |t: f64| (t - at(s)).abs() <= BESIDE_MM;
                let all = chords(&x.contour, along_x, s).into_iter();
                all.map(|c| (near(c.0), near(c.1), c))
                    .find_map(|(low, high, c)| match (low, high) {
                        (true, _) => Some([c.0, c.1]),
                        (_, true) => Some([c.1, c.0]),
                        _ => None,
                    })
            };
            let quarter = (w[1] - w[0]) / 4.0;
            let (Some(p), Some(q)) = (ends(w[0] + quarter), ends(w[1] - quarter)) else {
                continue;
            };
            let half = [0, 1].map(|k| (q[k] - p[k]) / 2.0);
            let (u, v) = (
                [p[0] - half[0], p[1] - half[1]],
                [q[0] + half[0], q[1] + half[1]],
            );
            let mid = |c: [f64; 2]| (c[0] + c[1]) / 2.0;
            let quads = [
                (
                    [(w[0], u[0]), (w[1], v[0]), (w[1], mid(v)), (w[0], mid(u))],
                    0.75,
                ),
                (
                    [(w[0], mid(u)), (w[1], mid(v)), (w[1], v[1]), (w[0], u[1])],
                    0.25,
                ),
            ];
            for (corners, share) in quads {
                let point = |(s, t): (f64, f64)| {
                    let q = turn([s, t]);
                    Pt::new(q[0].round() as i64, q[1].round() as i64)
                };
                let contour = Poly::from_ring(corners.map(point).to_vec()).to_ccw();
                if contour.area() > 0 {
                    parts.push(Patch {
                        contour,
                        kpa: kpa * (1.0 + more * share),
                    });
                }
            }
        }
    }
    // The rest of the plane has what fell.
    let taken: Vec<Poly> = parts.iter().map(|q| q.contour.clone()).collect();
    let rest = without(&x.contour, &taken).map_or(Vec::new(), |r| r.shapes);
    let rest = rest.into_iter().filter(|s| s.area() > SLIVER_MM2);
    parts.extend(rest.map(|s| Patch {
        contour: s.outer.to_ccw(),
        kpa,
    }));
    parts
}
