// SPDX-License-Identifier: AGPL-3.0-or-later
//! The sun in the rooms of a house (PR 3.19): how long, without a break, it looks into the
//! windows of each room one lives in on the day the norm names, and whether as many rooms
//! get it long enough as the norm wants. The numbers are the rule `insolation` of the norm
//! package; the check `plan` gives `plan-no-sun`, and the generator tells the hours of each
//! variant.
//!
//! The norm holds in one country, so a house is judged by it when it stands there (by
//! `design_settings.country`, else by its coordinates and the language of the project) and
//! the project knows its place on the map and where north is.
//!
//! How the hours are counted (GOST R 57795-2017): by true solar time, minute by minute; the
//! first and the last hour of the day (an hour and a half in the north) do not count; a
//! break of ten minutes does not end a stretch; the windows of a room add up. The point the
//! ray must reach lies in the middle of the window at its sill, half the depth of the
//! reveal behind the face of the wall, so the jambs shade a slanting sun as the angles of
//! the standard do. In the way of a ray stand the head of the window, the outside walls of
//! the house itself on every storey, and its roof with the eaves. Neighbouring houses, trees
//! and the lie of the land are not in the model: a room without enough sun here has not
//! enough for certain, one with enough may still lie in the shade of a neighbour.

use serde::Deserialize;
use sikkatu_model::{lang, Hemisphere, Lang, LvlId, Project, Space, SpcId};

use crate::layout::{RoomSide, WallLine};
use crate::plan::windows_of;
use crate::rules::RulePack;

/// The rule of the pack with the numbers.
pub const RULE: &str = "insolation";

const DEG: f64 = core::f64::consts::PI / 180.0;
/// Radians the sun goes in a minute.
const MINUTE: f64 = core::f64::consts::PI / 720.0;

/// What the norm wants in one belt of latitude.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Zone {
    /// The belt lies north of this latitude and south of the belt before it.
    pub from_lat: f64,
    /// The day the hours are counted on.
    pub month: u32,
    pub day: u32,
    /// Minutes of sun without a break in a room.
    pub minutes: i64,
    /// The same when more rooms get it ([`Rooms::rooms_more`]).
    pub minutes_more: i64,
    /// Minutes after sunrise and before sunset that do not count.
    pub edge_minutes: i64,
}

/// How many rooms must have the sun in a home of so many rooms one lives in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rooms {
    /// A home of up to this many; the last row has none and stands for all larger ones.
    #[serde(default)]
    pub up_to: Option<usize>,
    pub rooms: usize,
    pub rooms_more: usize,
}

/// The parameters of the rule.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SunNorm {
    /// The country the norm holds in, two lower case letters.
    pub country: String,
    /// The belts from the north to the south.
    pub zones: Vec<Zone>,
    pub homes: Vec<Rooms>,
    pub break_minutes: i64,
}

impl SunNorm {
    pub fn of(rules: &RulePack) -> Option<SunNorm> {
        let params = rules.get(RULE)?.params.clone();
        serde_json::from_value(serde_json::Value::Object(params)).ok()
    }
}

/// The sun of one room.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoomSun {
    pub id: SpcId,
    pub name: String,
    /// The longest stretch of the day, minutes of sun.
    pub minutes: i64,
}

/// The sun of a house.
#[derive(Clone, Debug, PartialEq)]
pub struct HouseSun {
    pub lat_deg: f64,
    pub zone: Zone,
    pub home: Rooms,
    /// The rooms one lives in, in the order of the model.
    pub rooms: Vec<RoomSun>,
}

impl HouseSun {
    /// The rooms with at least so many minutes.
    pub fn with(&self, minutes: i64) -> usize {
        self.rooms.iter().filter(|r| r.minutes >= minutes).count()
    }

    /// Whether the norm is met: the rooms it wants with the whole time, or more rooms with
    /// a shorter one.
    pub fn enough(&self) -> bool {
        self.with(self.zone.minutes) >= self.home.rooms
            || self.with(self.zone.minutes_more) >= self.home.rooms_more
    }
}

/// The declination of the sun at noon of a day of a common year, radians: the low precision
/// formula of the Astronomical Almanac (0.01°) for 2026; from year to year a day moves by a
/// tenth of a degree at most.
fn declination(month: u32, day: u32) -> f64 {
    const BEFORE: [u32; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
    let of_year = BEFORE[(month.clamp(1, 12) - 1) as usize] + day - 1;
    // Days from the noon of 1 January 2000.
    let n = 9497.0 + f64::from(of_year);
    let g = (357.528 + 0.985_600_3 * n) * DEG;
    let l = 280.460 + 0.985_647_4 * n;
    let long = (l + 1.915 * libm::sin(g) + 0.020 * libm::sin(2.0 * g)) * DEG;
    let tilt = (23.439 - 0.000_000_4 * n) * DEG;
    libm::asin(libm::sin(tilt) * libm::sin(long))
}

/// The direction to the sun at an hour angle (after noon above zero): east, north, up.
fn towards(lat: f64, decl: f64, hour: f64) -> [f64; 3] {
    let (sl, cl) = (libm::sin(lat), libm::cos(lat));
    let (sd, cd) = (libm::sin(decl), libm::cos(decl));
    let (sh, ch) = (libm::sin(hour), libm::cos(hour));
    [-cd * sh, sd * cl - cd * sl * ch, sd * sl + cd * cl * ch]
}

/// Minutes from sunrise to noon.
fn half_day(lat: f64, decl: f64) -> f64 {
    let c = -libm::tan(lat) * libm::tan(decl);
    libm::acos(c.clamp(-1.0, 1.0)) / MINUTE
}

/// A window: the point the ray must reach and the opening it comes through.
struct Pane {
    at: [f64; 3],
    /// The normal out of the wall.
    out: [f64; 2],
    /// From the point to the face of the wall.
    depth: f64,
    half_width: f64,
    head: f64,
}

/// An outside wall as an upright plane along its axis, or the stretch of one between two
/// bends of its top.
struct Screen {
    a: [f64; 2],
    b: [f64; 2],
    base: f64,
    top: [f64; 2],
}

/// A plane of the roof: its outline from above, a point of it and its normal.
struct Slope {
    ring: Vec<[f64; 2]>,
    at: [f64; 3],
    normal: [f64; 3],
}

impl Screen {
    /// Whether the ray from `p` along `d` meets the wall farther than `from`.
    fn stops(&self, p: [f64; 3], d: [f64; 3], from: f64) -> bool {
        let r = [self.b[0] - self.a[0], self.b[1] - self.a[1]];
        let det = d[0] * r[1] - d[1] * r[0];
        if det.abs() < 1e-9 {
            return false;
        }
        let q = [self.a[0] - p[0], self.a[1] - p[1]];
        let s = (q[0] * r[1] - q[1] * r[0]) / det;
        let u = (q[0] * d[1] - q[1] * d[0]) / det;
        if s <= from || !(0.0..=1.0).contains(&u) {
            return false;
        }
        let z = p[2] + d[2] * s;
        (self.base..=self.top[0] + u * (self.top[1] - self.top[0])).contains(&z)
    }
}

impl Slope {
    fn of(points: &[sikkatu_model::Xyz]) -> Option<Slope> {
        let p: Vec<[f64; 3]> = points
            .iter()
            .map(|v| [v.0 .0 as f64, v.1 .0 as f64, v.2 .0 as f64])
            .collect();
        let sub = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
        let first = *p.first()?;
        let n = (1..p.len().saturating_sub(1)).find_map(|i| {
            let (u, v) = (sub(p[i], first), sub(p[i + 1], first));
            let n = [
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ];
            (n[2].abs() > 1.0).then_some(n)
        })?;
        Some(Slope {
            ring: p.iter().map(|q| [q[0], q[1]]).collect(),
            at: first,
            normal: n,
        })
    }

    fn stops(&self, p: [f64; 3], d: [f64; 3], from: f64) -> bool {
        let n = self.normal;
        let down = n[0] * d[0] + n[1] * d[1] + n[2] * d[2];
        if down == 0.0 {
            return false;
        }
        let to = [self.at[0] - p[0], self.at[1] - p[1], self.at[2] - p[2]];
        let s = (n[0] * to[0] + n[1] * to[1] + n[2] * to[2]) / down;
        if s <= from {
            return false;
        }
        let (x, y) = (p[0] + d[0] * s, p[1] + d[1] * s);
        let k = self.ring.len();
        let mut inside = false;
        for i in 0..k {
            let ([ax, ay], [bx, by]) = (self.ring[i], self.ring[(i + 1) % k]);
            if (ay > y) != (by > y) && x < ax + (y - ay) / (by - ay) * (bx - ax) {
                inside = !inside;
            }
        }
        inside
    }
}

impl Pane {
    /// Whether the sun in the direction `d` reaches the point.
    fn lit(&self, d: [f64; 3], walls: &[Screen], roofs: &[Slope]) -> bool {
        let out = d[0] * self.out[0] + d[1] * self.out[1];
        if out <= 1e-9 || d[2] <= 0.0 {
            return false;
        }
        // Through the opening, at the face of the wall.
        let t = self.depth / out;
        let aside = (d[1] * self.out[0] - d[0] * self.out[1]).abs() * t;
        aside <= self.half_width
            && self.at[2] + d[2] * t <= self.head
            && !walls.iter().any(|w| w.stops(self.at, d, t))
            && !roofs.iter().any(|r| r.stops(self.at, d, t))
    }
}

/// The longest stretch of `lit`, its breaks of up to `gap` left out of the count.
fn longest(lit: &[bool], gap: i64) -> i64 {
    let (mut best, mut run, mut dark) = (0i64, 0i64, 0i64);
    for &l in lit {
        if l {
            if dark > gap {
                run = 0;
            }
            run += 1;
            dark = 0;
            best = best.max(run);
        } else {
            dark += 1;
        }
    }
    best
}

fn level(p: &Project, id: &LvlId) -> f64 {
    p.levels
        .iter()
        .find(|l| &l.id == id)
        .map_or(0.0, |l| l.elevation_mm.0 as f64)
}

fn pane(
    p: &Project,
    o: &sikkatu_model::Opening,
    w: &sikkatu_model::Wall,
    l: &WallLine,
    side: &RoomSide,
) -> Pane {
    let frame = p
        .lib
        .opening_types
        .iter()
        .find(|t| t.id == o.opening_type)
        .map_or(0.0, |t| t.depth_or_default().0 as f64);
    // The frame stands in the middle of the core of the wall; the reveal goes from the outside
    // of all that covers it to the inner plane of the frame.
    let ty = sikkatu_model::facade::type_of(p, w);
    let usual = sikkatu_model::program::plan_rules().wall_external_mm as f64 / 2.0;
    let ([inside, core], face) = ty.map_or(([usual; 2], usual), |t| {
        (t.faces(), t.faces()[1] + t.outside_mm() as f64)
    });
    let middle_of_core = (core - inside) / 2.0;
    let half = (face - middle_of_core + frame.min(core + inside) / 2.0) / 2.0;
    let (a, b) = l.span_of(o);
    let middle = (a + b) as f64 / 2.0;
    let sign = if side.inside_high { -1.0 } else { 1.0 };
    let across = l.pos as f64 + sign * (face - half);
    let base = level(p, &w.level);
    let (x, y, out) = if l.along_x {
        (middle, across, [0.0, sign])
    } else {
        (across, middle, [sign, 0.0])
    };
    Pane {
        at: [x, y, base + o.sill_mm.0 as f64],
        out,
        depth: half,
        half_width: o.width_mm.0 as f64 / 2.0,
        head: base + o.head_mm.0 as f64,
    }
}

/// The wall `w` on the floor `base`, a stretch for each straight piece of its top.
fn screens(w: &sikkatu_model::Wall, base: f64) -> Vec<Screen> {
    let (a, b) = (
        [w.a.0 .0 as f64, w.a.1 .0 as f64],
        [w.b.0 .0 as f64, w.b.1 .0 as f64],
    );
    let len = w.length();
    let at = |t: f64| match t {
        t if t <= 0.0 => a,
        t if t >= len => b,
        t => [0, 1].map(|k| a[k] + (b[k] - a[k]) * (t / len)),
    };
    let top = w.top();
    let piece = |q: &[(f64, f64)]| Screen {
        a: at(q[0].0),
        b: at(q[1].0),
        base,
        top: [base + q[0].1, base + q[1].1],
    };
    top.windows(2).map(piece).collect()
}

/// The latitude of the plot, degrees, when the project has a place on the map in the country
/// of the norm.
fn latitude(p: &Project, norm: &SunNorm) -> Option<f64> {
    let o = &p.site.utm_origin.as_ref()?.value;
    let (e, n) = (o.east_mm as f64 / 1000.0, o.north_mm as f64 / 1000.0);
    let (lat, lon) = sikkatu_geom::utm::inverse(o.zone, o.hemisphere == Hemisphere::S, e, n);
    let here = match &p.design_settings.country {
        Some(c) => *c == norm.country,
        // The rectangle of a country takes in its neighbours too: the language decides.
        None => {
            let speaks = matches!(
                (norm.country.as_str(), lang::of_project(p)),
                ("ru", Lang::Ru) | ("th", Lang::Th) | ("cn", Lang::ZhCn) | ("mx", Lang::EsMx)
            );
            speaks
                && sikkatu_norms::country::country(&norm.country).is_some_and(|c| c.holds(lat, lon))
        }
    };
    here.then_some(lat)
}

/// The sun in the rooms of the house of `p`; none for a house the norm says nothing of, or
/// whose place or north nobody has said.
pub fn house_sun(p: &Project, norm: &SunNorm) -> Option<HouseSun> {
    let north = p.site.north_angle_deg.as_ref()?.value.0;
    let lat_deg = latitude(p, norm)?;
    let zone = *norm.zones.iter().find(|z| lat_deg >= z.from_lat)?;
    let lived: Vec<&Space> = p
        .arch
        .spaces
        .iter()
        .filter(|s| s.kind.habitable())
        .collect();
    let home = *norm
        .homes
        .iter()
        .find(|h| h.up_to.is_none_or(|n| lived.len() <= n))?;
    if lived.is_empty() {
        return None;
    }
    let walls: Vec<Screen> = p
        .arch
        .walls
        .iter()
        .filter(|w| w.external)
        .flat_map(|w| screens(w, level(p, &w.level)))
        .collect();
    let roofs: Vec<Slope> = p
        .arch
        .roofs
        .iter()
        .flat_map(|r| r.planes.iter())
        .filter_map(|q| Slope::of(&q.points))
        .collect();
    // The sun of every minute that counts, in the axes of the project.
    let (lat, decl) = (lat_deg * DEG, declination(zone.month, zone.day));
    let half = half_day(lat, decl) - zone.edge_minutes as f64;
    let (nx, ny) = sikkatu_geom::from_north(north);
    let (from, to) = (libm::ceil(-half) as i64, libm::floor(half) as i64);
    let day: Vec<[f64; 3]> = (from..=to)
        .map(|m| {
            let [e, n, up] = towards(lat, decl, m as f64 * MINUTE);
            [e * ny + n * nx, -e * nx + n * ny, up]
        })
        .collect();
    let rooms = lived
        .into_iter()
        .map(|s| {
            let panes: Vec<Pane> = windows_of(p, s)
                .into_iter()
                .map(|(o, w, l, side)| pane(p, o, w, &l, &side))
                .collect();
            let lit: Vec<bool> = day
                .iter()
                .map(|d| panes.iter().any(|w| w.lit(*d, &walls, &roofs)))
                .collect();
            RoomSun {
                id: s.id.clone(),
                name: s.name.clone(),
                minutes: longest(&lit, norm.break_minutes),
            }
        })
        .collect();
    Some(HouseSun {
        lat_deg,
        zone,
        home,
        rooms,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn reference() -> Value {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../tests/sun/hours.json");
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    fn day(v: &Value) -> (u32, u32) {
        let mut p = v["day"].as_str().unwrap().split('-').skip(1);
        let mut next = || p.next().unwrap().parse().unwrap();
        (next(), next())
    }

    /// Where the sun stands, against an independent program.
    #[test]
    fn the_sun_stands_where_it_does() {
        for v in reference()["sun"].as_array().unwrap() {
            let (month, date) = day(v);
            let lat = v["lat"].as_f64().unwrap() * DEG;
            let m = v["minutes_after_noon"].as_f64().unwrap();
            let [e, n, up] = towards(lat, declination(month, date), m * MINUTE);
            let azimuth = libm::atan2(e, n) / DEG;
            let azimuth = if azimuth < 0.0 {
                azimuth + 360.0
            } else {
                azimuth
            };
            let height = libm::asin(up) / DEG;
            let near = |x: f64, key: &str| (x - v[key].as_f64().unwrap()).abs() < 0.15;
            assert!(
                near(azimuth, "azimuth_deg") && near(height, "elevation_deg"),
                "{azimuth} {height} {v}"
            );
        }
    }

    /// A wall of the house itself in the way: low sun behind it does not reach the window,
    /// high sun over it does, and so does the sun from the other side.
    #[test]
    fn a_wing_of_the_house_shades_a_window() {
        let window = Pane {
            at: [0.0, 100.0, 900.0],
            out: [0.0, -1.0],
            depth: 100.0,
            half_width: 750.0,
            head: 2100.0,
        };
        let wing = [Screen {
            a: [4000.0, 0.0],
            b: [4000.0, -6000.0],
            base: 0.0,
            top: [3000.0, 3000.0],
        }];
        let from = |east: f64, height: f64| {
            let (a, h) = (east * DEG, height * DEG);
            [
                libm::sin(a) * libm::cos(h),
                -libm::cos(a) * libm::cos(h),
                libm::sin(h),
            ]
        };
        for (d, walls, eaves) in [
            (from(45.0, 10.0), false, true),
            (from(45.0, 30.0), true, true),
            (from(-45.0, 10.0), true, true),
            // Past the far end of the wing.
            (from(20.0, 10.0), true, true),
            // Nearly along the wall: the jamb is in the way.
            (from(-85.0, 10.0), false, false),
            // Behind the wall, and under the horizon.
            (from(100.0, 10.0), false, false),
            (from(0.0, -1.0), false, false),
        ] {
            assert_eq!(window.lit(d, &wing, &[]), walls, "{d:?}");
            assert_eq!(window.lit(d, &[], &[]), eaves, "{d:?}");
        }
        // Eaves a metre out, 1.2 m over the sill: the noon of summer is shaded, that of
        // spring is not.
        let roof = [Slope::of(&[
            sikkatu_model::Xyz::new(-5000, -1000, 2100),
            sikkatu_model::Xyz::new(5000, -1000, 2100),
            sikkatu_model::Xyz::new(5000, 5000, 2100),
            sikkatu_model::Xyz::new(-5000, 5000, 2100),
        ])
        .unwrap()];
        assert!(window.lit(from(0.0, 40.0), &[], &roof));
        assert!(!window.lit(from(0.0, 58.0), &[], &roof));
    }

    /// The gable of a wing stands in the way as high as it is there (PR 5.7): the sun over
    /// its eaves is stopped under the ridge, and over the ridge it is not.
    #[test]
    fn a_gable_shades_as_high_as_it_is() {
        let p = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../tests/fixtures/house-a/project.json"
        );
        let p = sikkatu_model::from_json_str(&std::fs::read_to_string(p).unwrap()).unwrap();
        let mut w = p.arch.walls[0].clone();
        (w.a, w.b) = (
            sikkatu_model::Xy::new(4000, 0),
            sikkatu_model::Xy::new(4000, -8000),
        );
        (w.height_mm, w.height_b_mm) = (sikkatu_model::Mm(3000), None);
        w.bends = vec![sikkatu_model::Bend {
            at_mm: sikkatu_model::Mm(4000),
            height_mm: sikkatu_model::Mm(5000),
        }];
        let gable = screens(&w, 0.0);
        assert_eq!(gable.len(), 2);
        // From a point 4 m before it, on the floor, level with `y` along it and `z` up.
        let stopped = |y: f64, z: f64| {
            let d = [4000.0, 0.0, z];
            gable.iter().any(|s| s.stops([0.0, y, 0.0], d, 0.0))
        };
        assert!(stopped(-4000.0, 4900.0) && !stopped(-4000.0, 5100.0));
        assert!(stopped(-2000.0, 3900.0) && !stopped(-2000.0, 4100.0));
        assert!(stopped(-7000.0, 3400.0) && !stopped(-7000.0, 3600.0));
        // One without a bend is one piece, as it was.
        w.bends.clear();
        assert_eq!(screens(&w, 0.0).len(), 1);
    }

    #[test]
    fn a_short_break_does_not_end_a_stretch() {
        let lit = |parts: &[(bool, usize)]| -> Vec<bool> {
            let all = parts.iter().flat_map(|(l, n)| std::iter::repeat_n(*l, *n));
            all.collect()
        };
        let day = lit(&[
            (false, 5),
            (true, 50),
            (false, 10),
            (true, 40),
            (false, 11),
            (true, 60),
        ]);
        assert_eq!(longest(&day, 10), 90);
        assert_eq!(longest(&day, 0), 60);
        assert_eq!(longest(&day, 11), 150);
        assert_eq!(longest(&[], 10), 0);
    }
}
