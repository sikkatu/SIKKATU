// SPDX-License-Identifier: AGPL-3.0-or-later
//! The plot as a map or its papers give it (PR 4.8): a contour of a file ([`file`]) or the
//! table of a paper, the corners by their coordinates or the sides by their bearings and
//! lengths ([`paper`]).
//!
//! Whichever it is, the contour is put in order. Points said twice and points on a straight
//! side go; it runs counter-clockwise; corners a few centimetres off a line along an axis
//! go onto it, so a plot of 20 by 40 m measured to a centimetre is a rectangle again. The axes
//! of the project turn along the direction most of the sides follow, because houses are
//! drawn along the axes: by half a right angle at most, so north stays up. The lower left
//! corner of the plot is the origin of the project. `site.utm_origin` says where that is on
//! the map and how the grid lies, `site.north_angle_deg` where true north is.
//!
//! The shape may come from one hand and the place from another. A paper has the corners to
//! ten centimetres, often in a grid no map knows; a contour traced on a picture from space
//! has its place on the Earth and is right within a metre or three. [`lie`] lays the one on
//! the other: the shape stays, the place and the north are taken. So does a plot said in
//! words or drawn in a sketch ([`keep_place`]).

pub mod file;
pub mod paper;

use serde::Deserialize;
use serde_json::{json, Value};
use sikkatu_geom::utm::{forward_in, inverse, zone_of};
use sikkatu_geom::{intersection, Poly, Pt};
use sikkatu_model::lang::{current, num, num2, object, ByLang, Lang, TextFile};
use sikkatu_model::units::poly;
use sikkatu_model::{Deg, Fact, Hemisphere, Project, Site, Source, UtmOrigin, Xy};

use crate::geology;

/// A point of a grid, metres east and north.
pub type En = (f64, f64);

/// Points nearer than this are one, and one this near the line of its neighbours is on it, m.
const NEAR_M: f64 = 0.05;
/// How far a corner goes to lie on a line along an axis, mm.
const SQUARE_MM: i64 = 50;
/// The most sides a plot keeps: a shore or a hedge drawn by hundreds of points gets fewer,
/// each point within the last step at most of the side it is left out for.
const SIDES_MAX: usize = 60;
const STEPS_M: [f64; 5] = [NEAR_M, 0.1, 0.25, 0.5, 1.0];
/// Sides within this of each other's direction follow one direction, degrees.
const ALONG_DEG: f64 = 2.0;
/// Two contours are of one plot when they share this much of what they cover together.
const SAME: f64 = 0.8;
/// And words say nothing new of a contour that shares this much with what they say.
const NO_NEWS: f64 = 0.9;
/// Ways to lay a contour whose shares differ by less are equally good: a rectangle turned by
/// half a turn covers itself.
const TIE: f64 = 0.03;

/// Why a plot is not taken: the key of the reason (`data/messages_<lang>.json`) and what it
/// names.
#[derive(Clone, Debug, PartialEq)]
pub struct PlotError {
    pub reason: &'static str,
    pub vars: Vec<(&'static str, String)>,
}

impl PlotError {
    pub(crate) fn new(reason: &'static str, vars: &[(&'static str, String)]) -> PlotError {
        let vars = vars.to_vec();
        PlotError { reason, vars }
    }
}

/// `v` for the user, to a place after the point.
pub(crate) fn tenth(v: f64) -> String {
    num(v)
}

/// Degrees within half a turn.
fn half_turn(deg: f64) -> f64 {
    let d = deg - 360.0 * (deg / 360.0).round();
    if d <= -180.0 {
        d + 360.0
    } else {
        d
    }
}

/// The bearing from `a` to `b`, degrees clockwise from the north of their grid.
fn bearing(a: En, b: En) -> f64 {
    let deg = libm::atan2(b.0 - a.0, b.1 - a.1).to_degrees();
    if deg < 0.0 {
        deg + 360.0
    } else {
        deg
    }
}

fn long(a: En, b: En) -> f64 {
    libm::hypot(b.0 - a.0, b.1 - a.1)
}

/// The sides of a ring: bearing and length.
fn sides(ring: &[En]) -> Vec<(f64, f64)> {
    let next = |i: usize| ring[(i + 1) % ring.len()];
    let all = ring.iter().enumerate();
    all.map(|(i, &a)| (bearing(a, next(i)), long(a, next(i))))
        .collect()
}

/// Twice the area, positive counter-clockwise; about its first point, so that a grid of
/// millions of metres loses nothing.
fn twice(ring: &[En]) -> f64 {
    let o = ring.first().copied().unwrap_or_default();
    let at = |i: usize| {
        let q = ring[i % ring.len()];
        (q.0 - o.0, q.1 - o.1)
    };
    let cross = |i: usize| at(i).0 * at(i + 1).1 - at(i + 1).0 * at(i).1;
    (0..ring.len()).map(cross).sum()
}

/// The middle of what a ring covers.
fn middle(ring: &[En]) -> En {
    let o = ring.first().copied().unwrap_or_default();
    let n = ring.len().max(1);
    let (mut x, mut y, mut sum) = (0.0, 0.0, 0.0);
    for i in 0..ring.len() {
        let (a, b) = (ring[i], ring[(i + 1) % n]);
        let (a, b) = ((a.0 - o.0, a.1 - o.1), (b.0 - o.0, b.1 - o.1));
        let c = a.0 * b.1 - b.0 * a.1;
        x += (a.0 + b.0) * c;
        y += (a.1 + b.1) * c;
        sum += c;
    }
    if sum == 0.0 {
        return o;
    }
    (o.0 + x / (3.0 * sum), o.1 + y / (3.0 * sum))
}

/// How far `q` is from the segment `a` to `b`.
fn off(q: En, a: En, b: En) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let l2 = dx * dx + dy * dy;
    let t = if l2 > 0.0 {
        (((q.0 - a.0) * dx + (q.1 - a.1) * dy) / l2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    long(q, (a.0 + t * dx, a.1 + t * dy))
}

/// Leaves out the points within `step` of a side: the nearest first, and only while every point
/// left out before stays as near its side.
fn thin(ring: &[En], step: f64) -> Vec<En> {
    let mut keep: Vec<usize> = (0..ring.len()).collect();
    let within = |from: usize, to: usize| {
        let (a, b) = (ring[from], ring[to]);
        let mut worst = 0.0f64;
        let mut i = (from + 1) % ring.len();
        while i != to {
            worst = worst.max(off(ring[i], a, b));
            i = (i + 1) % ring.len();
        }
        worst
    };
    // How far the points between its neighbours would be from the line of them if a point went.
    let without = |keep: &[usize], k: usize| {
        let n = keep.len();
        within(keep[(k + n - 1) % n], keep[(k + 1) % n])
    };
    let mut worst: Vec<f64> = (0..keep.len()).map(|k| without(&keep, k)).collect();
    while keep.len() > 3 {
        let best = (0..keep.len()).min_by(|&a, &b| worst[a].total_cmp(&worst[b]));
        let Some(k) = best.filter(|&k| worst[k] <= step) else {
            break;
        };
        keep.remove(k);
        worst.remove(k);
        // Only the two beside it have another neighbour now.
        let n = keep.len();
        for k in [(k + n - 1) % n, k % n] {
            worst[k] = without(&keep, k);
        }
    }
    keep.into_iter().map(|i| ring[i]).collect()
}

/// A ring in order.
#[derive(Clone, Debug, PartialEq)]
pub struct Tidy {
    /// Counter-clockwise, the first point not said again at the end.
    pub ring: Vec<En>,
    /// It ran clockwise, as most papers list the corners.
    pub clockwise: bool,
    /// How many points went, but for the first one said again at the end.
    pub dropped: usize,
}

/// Puts a ring in order. `plot_m` is how small and how large the sides round a plot may be.
pub fn tidy(points: &[En], plot_m: [f64; 2]) -> Result<Tidy, PlotError> {
    let few = |n: usize| PlotError::new("plot-few-corners", &[("n", n.to_string())]);
    let mut ring: Vec<En> = points.to_vec();
    if ring.len() > 1 && long(ring[0], ring[ring.len() - 1]) < NEAR_M {
        ring.pop();
    }
    let said = ring.len();
    ring.dedup_by(|b, a| long(*a, *b) < NEAR_M);
    if ring.len() < 3 {
        return Err(few(ring.len()));
    }
    let span = |of: fn(&En) -> f64| {
        let (lo, hi) = ring.iter().map(of).fold(
            (f64::INFINITY, f64::NEG_INFINITY),
            |(lo, hi): (f64, f64), v| (lo.min(v), hi.max(v)),
        );
        hi - lo
    };
    let (w, d) = (span(|q| q.0), span(|q| q.1));
    if w.max(d) > plot_m[1] || w.min(d) < plot_m[0] {
        let size = [("w", tenth(w)), ("d", tenth(d))];
        return Err(PlotError::new("plot-size", &size));
    }
    for step in STEPS_M {
        ring = thin(&ring, step);
        if ring.len() <= SIDES_MAX {
            break;
        }
    }
    if ring.len() > SIDES_MAX {
        let n = [("n", ring.len().to_string())];
        return Err(PlotError::new("plot-many-corners", &n));
    }
    let clockwise = twice(&ring) < 0.0;
    if clockwise {
        ring.reverse();
    }
    Ok(Tidy {
        dropped: said - ring.len(),
        ring,
        clockwise,
    })
}

/// Where the north of the grid lies from the Y axis, degrees counter-clockwise, once the axes
/// run along the direction most sides follow: the longest side of that direction lies exactly
/// along an axis.
fn along(ring: &[En]) -> f64 {
    let quarter = |a: f64| a - 90.0 * (a / 90.0).round();
    let all = sides(ring);
    let follow = |a: f64| -> f64 {
        let same = all.iter().filter(|s| quarter(s.0 - a).abs() <= ALONG_DEG);
        same.map(|s| s.1).sum()
    };
    let mut best = (0.0, 0.0, 0.0);
    for &(a, len) in &all {
        let sum = follow(a);
        if sum > best.0 + NEAR_M || (sum > best.0 - NEAR_M && len > best.1) {
            best = (sum, len, a);
        }
    }
    let deg = (quarter(best.2) * 1e4).round() / 1e4;
    if deg == 0.0 {
        0.0
    } else {
        deg
    }
}

/// A contour in the frame of the project and that frame on its grid.
#[derive(Clone, Debug, PartialEq)]
pub struct Laid {
    pub contour: Vec<Xy>,
    pub frame: UtmOrigin,
}

fn mm(m: f64) -> i64 {
    (m * 1000.0).round() as i64
}

fn in_metres(q: Xy) -> En {
    (q.0 .0 as f64 / 1000.0, q.1 .0 as f64 / 1000.0)
}

/// Corners a few centimetres off a line along an axis go onto it.
fn square(pts: &mut [Xy]) {
    let n = pts.len();
    for i in 0..n {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        let (dx, dy) = ((b.0 .0 - a.0 .0).abs(), (b.1 .0 - a.1 .0).abs());
        if dy <= SQUARE_MM && dx > dy {
            let y = (a.1 .0 + b.1 .0).div_euclid(2);
            (pts[i].1 .0, pts[(i + 1) % n].1 .0) = (y, y);
        } else if dx <= SQUARE_MM && dy > dx {
            let x = (a.0 .0 + b.0 .0).div_euclid(2);
            (pts[i].0 .0, pts[(i + 1) % n].0 .0) = (x, x);
        }
    }
}

/// Lays a ring in order into the frame of the project.
pub fn lay(ring: &[En], zone: u8, hemisphere: Hemisphere) -> Result<Laid, PlotError> {
    let mut frame = UtmOrigin {
        zone,
        hemisphere,
        east_mm: mm(ring[0].0),
        north_mm: mm(ring[0].1),
        grid_angle_deg: Deg(along(ring)),
    };
    let mut pts: Vec<Xy> = ring.iter().map(|q| frame.in_project(q.0, q.1)).collect();
    square(&mut pts);
    let least = |of: fn(&Xy) -> i64| pts.iter().map(of).min().unwrap_or(0);
    let (x, y) = (least(|q| q.0 .0), least(|q| q.1 .0));
    let at = frame.on_grid(Xy::new(x, y));
    (frame.east_mm, frame.north_mm) = (mm(at.0), mm(at.1));
    let contour: Vec<Xy> = pts
        .iter()
        .map(|q| Xy::new(q.0 .0 - x, q.1 .0 - y))
        .collect();
    let body = poly(&contour);
    if body.area() == 0 || body.self_intersects() {
        return Err(PlotError::new("plot-crossed", &[]));
    }
    Ok(Laid { contour, frame })
}

/// A contour of latitudes and longitudes on the grid of the zone its middle lies in.
#[derive(Clone, Debug, PartialEq)]
pub struct OnGrid {
    pub zone: u8,
    pub hemisphere: Hemisphere,
    pub ring: Vec<En>,
}

/// `ring` is longitude and latitude, degrees.
pub fn on_grid(ring: &[(f64, f64)]) -> OnGrid {
    let span = |of: fn(&(f64, f64)) -> f64| {
        let all = ring.iter().map(of);
        let (lo, hi) = all.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
            (f64::min(lo, v), f64::max(hi, v))
        });
        (lo + hi) / 2.0
    };
    let zone = zone_of(span(|q| q.0));
    let south = span(|q| q.1) < 0.0;
    let to = |&(lon, lat): &(f64, f64)| {
        let u = forward_in(lat, lon, zone, south);
        (u.east_m, u.north_m)
    };
    OnGrid {
        zone,
        hemisphere: if south { Hemisphere::S } else { Hemisphere::N },
        ring: ring.iter().map(to).collect(),
    }
}

/// How far true north lies counter-clockwise from the north of the grid at the origin of
/// the project, degrees.
fn convergence(o: &UtmOrigin) -> f64 {
    let south = o.hemisphere == Hemisphere::S;
    let (e, n) = (o.east_mm as f64 / 1000.0, o.north_mm as f64 / 1000.0);
    let (lat, lon) = inverse(o.zone, south, e, n);
    forward_in(lat, lon, o.zone, south).convergence_deg
}

/// Where true north lies from the Y axis of a project whose frame is `o`: to a hundredth
/// of a degree.
pub fn true_north(o: &UtmOrigin) -> Deg {
    let deg = half_turn(o.grid_angle_deg.0 + convergence(o));
    Deg((deg * 100.0).round() / 100.0)
}

/// How the contour `shape` of the project lies where the ring `there` is on a grid: the
/// frame, and how much the two share. Of the ways that are equally good the one is taken
/// whose grid lies nearest to `near` degrees from the Y axis. `None`: they are not of one
/// plot.
pub fn lie(shape: &[Xy], there: &OnGrid, near: f64) -> Option<(UtmOrigin, f64)> {
    let here: Vec<En> = shape.iter().map(|q| in_metres(*q)).collect();
    let (from, to) = (middle(&here), middle(&there.ring));
    let body = |ring: &[En], about: En, turn: f64| -> Poly {
        // Counter-clockwise by `turn`.
        let (x, y) = sikkatu_geom::from_north(turn);
        let at = |q: &En| {
            let (e, n) = (q.0 - about.0, q.1 - about.1);
            Pt::new(mm(e * y + n * x), mm(n * y - e * x))
        };
        Poly::new(ring.iter().map(at).collect()).to_ccw()
    };
    let ours = body(&here, from, 0.0);
    let longest = |ring: &[En]| {
        let mut all = sides(ring);
        all.sort_by(|a, b| b.1.total_cmp(&a.1));
        all.truncate(4);
        all
    };
    let (a, b) = (longest(&here), longest(&there.ring));
    let mut ways: Vec<(f64, f64)> = Vec::new();
    for (ours_to, _) in &a {
        for (theirs_to, _) in &b {
            let turn = half_turn(theirs_to - ours_to);
            let theirs = body(&there.ring, to, turn);
            let both = intersection(&ours, &theirs).ok()?.area() as f64;
            let all = (ours.area() + theirs.area()) as f64 - both;
            ways.push((turn, if all > 0.0 { both / all } else { 0.0 }));
        }
    }
    let most = ways.iter().map(|w| w.1).fold(0.0, f64::max);
    let far = |w: &(f64, f64)| half_turn(w.0 - near).abs();
    let good = ways.iter().filter(|w| w.1 >= most - TIE);
    let best = good.min_by(|a, b| {
        let by_turn = (far(a) / 5.0).round().total_cmp(&(far(b) / 5.0).round());
        by_turn.then(b.1.total_cmp(&a.1))
    })?;
    if best.1 < SAME {
        return None;
    }
    let mut frame = UtmOrigin {
        zone: there.zone,
        hemisphere: there.hemisphere,
        east_mm: 0,
        north_mm: 0,
        grid_angle_deg: Deg((best.0 * 1e4).round() / 1e4),
    };
    let at = frame.on_grid(Xy::new(mm(from.0), mm(from.1)));
    (frame.east_mm, frame.north_mm) = (mm(to.0 - at.0), mm(to.1 - at.1));
    Some((frame, best.1))
}

/// The same contour within the thickness of a line on a plan.
fn same(a: &[Xy], b: &[Xy]) -> bool {
    const LINE_MM: i64 = 100;
    let near = |(p, q): (&Xy, &Xy)| {
        (p.0 .0 - q.0 .0).abs() <= LINE_MM && (p.1 .0 - q.1 .0).abs() <= LINE_MM
    };
    a.len() == b.len() && a.iter().zip(b).all(near)
}

/// Whether the contour of `site` is of a file or a drawing and `said`, a rectangle in words, is
/// the same plot said less exactly.
pub fn known_better(site: &Site, said: &[Xy]) -> bool {
    let Some(b) = &site.boundary else {
        return false;
    };
    if !matches!(b.source, Source::File { .. } | Source::Sketch { .. }) {
        return false;
    }
    let there = OnGrid {
        zone: 1,
        hemisphere: Hemisphere::N,
        ring: said.iter().map(|q| in_metres(*q)).collect(),
    };
    lie(&b.value, &there, 0.0).is_some_and(|(_, shares)| shares >= NO_NEWS)
}

/// The place of the plot on the map, once its contour has changed from `was`: the same plot
/// takes its place and its north with it, another one has no place yet. The boreholes whose
/// coordinates are known go where they are in the new frame.
pub fn keep_place(p: &mut Project, was: Option<&[Xy]>) {
    let Some(old) = p.site.utm_origin.clone() else {
        return;
    };
    let now = p.site.boundary.as_ref().map(|b| b.value.clone());
    let (Some(was), Some(now)) = (was, now) else {
        return;
    };
    if same(was, &now) {
        return;
    }
    // The north the map gave goes with the place; one the user has said stays.
    let of_map = |s: &Site| {
        let north = s.north_angle_deg.as_ref();
        north.is_none_or(|n| n.source == old.source)
    };
    let there = OnGrid {
        zone: old.value.zone,
        hemisphere: old.value.hemisphere,
        ring: was.iter().map(|q| old.value.on_grid(*q)).collect(),
    };
    let near = match &p.site.north_angle_deg {
        Some(n) if !of_map(&p.site) => n.value.0 - convergence(&old.value),
        _ => old.value.grid_angle_deg.0,
    };
    let of_map = of_map(&p.site);
    match lie(&now, &there, near) {
        Some((frame, _)) => {
            if of_map {
                p.site.north_angle_deg = Some(Fact::new(true_north(&frame), old.source.clone()));
            }
            p.site.utm_origin = Some(Fact::new(frame, old.source));
            geology::place_again(p);
        }
        None => {
            p.site.utm_origin = None;
            if of_map {
                p.site.north_angle_deg = None;
            }
        }
    }
}

/// What a call takes of a contour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Take {
    /// The contour is the plot.
    Shape,
    /// The shape of the project stays; the contour says where it is and where north is.
    Place,
}

/// What came of a contour, besides the model.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Taken {
    pub dropped: usize,
    /// How much the contour shares with the shape of the project ([`Take::Place`]).
    pub shares: Option<f64>,
    /// The place the project had on the map went: the contour is of another shape.
    pub place_lost: bool,
    /// The boreholes that went to their place in the new frame, and those whose coordinates
    /// nobody knows.
    pub holes_moved: usize,
    pub holes_left: usize,
}

/// Takes a contour of a map, longitude and latitude, into the site.
pub fn take_map(
    p: &mut Project,
    ring: &[(f64, f64)],
    take: Take,
    source: Source,
) -> Result<Taken, PlotError> {
    let mut there = on_grid(ring);
    let t = tidy(&there.ring, crate::limits::plot_m())?;
    let dropped = t.dropped;
    there.ring = t.ring;
    let mut out = Taken {
        dropped,
        ..Taken::default()
    };
    let frame = match (take, &p.site.boundary) {
        (Take::Place, None) => return Err(PlotError::new("plot-no-shape", &[])),
        (Take::Place, Some(b)) => {
            let north = p.site.north_angle_deg.as_ref().map_or(0.0, |n| n.value.0);
            let Some((frame, shares)) = lie(&b.value, &there, north) else {
                return Err(PlotError::new("plot-other-shape", &[]));
            };
            out.shares = Some(shares);
            frame
        }
        (Take::Shape, _) => {
            let laid = lay(&there.ring, there.zone, there.hemisphere)?;
            set_contour(p, laid.contour, &source);
            laid.frame
        }
    };
    p.site.north_angle_deg = Some(Fact::new(true_north(&frame), source.clone()));
    p.site.utm_origin = Some(Fact::new(frame, source));
    if take == Take::Shape {
        (out.holes_moved, out.holes_left) = geology::place_again(p);
    }
    crate::apply::fit_site(p);
    Ok(out)
}

/// Writes a contour and forgets the road of another one.
fn set_contour(p: &mut Project, contour: Vec<Xy>, source: &Source) {
    let was = p.site.boundary.as_ref().map(|b| b.value.clone());
    if !was.is_some_and(|w| same(&w, &contour)) {
        p.site.road_edge = None;
    }
    p.site.boundary = Some(Fact::new(contour, source.clone()));
}

/// Takes the corners of a paper, metres of its grid, into the site. `zone` is of UTM, when
/// the paper is; the north of any other grid counts as true north, which it is within a
/// degree or two. Then a place the project has already stays if the contour is of that plot.
pub fn take_paper(
    p: &mut Project,
    ring: &[En],
    zone: Option<(u8, Hemisphere)>,
    source: Source,
) -> Result<(Taken, Tidy), PlotError> {
    let t = tidy(ring, crate::limits::plot_m())?;
    let (n, h) = zone.unwrap_or((1, Hemisphere::N));
    let laid = lay(&t.ring, n, h)?;
    let mut out = Taken {
        dropped: t.dropped,
        ..Taken::default()
    };
    let was = p.site.boundary.as_ref().map(|b| b.value.clone());
    let had = p.site.utm_origin.is_some();
    set_contour(p, laid.contour, &source);
    match zone {
        Some(_) => {
            p.site.north_angle_deg = Some(Fact::new(true_north(&laid.frame), source.clone()));
            p.site.utm_origin = Some(Fact::new(laid.frame, source));
            (out.holes_moved, out.holes_left) = geology::place_again(p);
        }
        None => {
            let deg = (laid.frame.grid_angle_deg.0 * 100.0).round() / 100.0;
            p.site.north_angle_deg = Some(Fact::new(Deg(deg), source));
            keep_place(p, was.as_deref());
            out.place_lost = had && p.site.utm_origin.is_none();
            out.holes_left = if p.site.utm_origin.is_none() {
                p.geology.boreholes.len()
            } else {
                0
            };
        }
    }
    crate::apply::fit_site(p);
    Ok((out, t))
}

/// The most sides an answer lists.
const LISTED: usize = 40;

/// The plot for an answer, without a coordinate: its area in square metres and in the unit
/// the language counts plots in, the sides round it, and each side with its length and the
/// quarter it looks to, by true north.
pub fn about(site: &Site) -> Value {
    let Some(b) = &site.boundary else {
        return Value::Null;
    };
    let m = |v: i64| v as f64 / 1000.0;
    let ring: Vec<En> = b.value.iter().map(|q| in_metres(*q)).collect();
    let span = |of: fn(&Xy) -> i64| {
        let all = b.value.iter().map(of);
        let (lo, hi) = (all.clone().min(), all.max());
        m(hi.unwrap_or(0) - lo.unwrap_or(0))
    };
    let north = site.north_angle_deg.as_ref().map(|n| n.value.0);
    let outward = if twice(&ring) < 0.0 { -90.0 } else { 90.0 };
    let round = |v: f64, by: f64| (v * by).round() / by;
    let list = sides(&ring).into_iter().take(LISTED).enumerate();
    let list = list.map(|(i, (to, len))| {
        let mut side = json!({"edge": i, "length_m": round(len, 100.0)});
        if let Some(n) = north {
            side["faces"] = json!(quarter_name(to + outward + n));
        }
        side
    });
    let area = twice(&ring).abs() / 2.0;
    let mut out = json!({
        "area_m2": round(area, 10.0),
        "size_m": [round(span(|q| q.0 .0), 100.0), round(span(|q| q.1 .0), 100.0)],
        "corners": ring.len(),
        "sides": list.collect::<Vec<Value>>(),
        "area": in_local_units(area),
    });
    if let Some(n) = north {
        out["north_angle_deg"] = json!(n);
    }
    if let Some(o) = &site.utm_origin {
        out["zone"] = json!(format!("{}{:?}", o.value.zone, o.value.hemisphere));
    }
    out
}

/// The quarter of the horizon a bearing looks to: `N`, `NE`, `E` and so on.
fn quarter_name(deg: f64) -> &'static str {
    let k = (deg / 45.0).round() as i64;
    ["N", "NE", "E", "SE", "S", "SW", "W", "NW"][k.rem_euclid(8) as usize]
}

/// An area in the unit the language counts plots in (object `plot` of
/// `data/texts_<lang>.json`): sotkas of 100 m2, acres, mu of 2000/3 m2, hectares; in Thai rai,
/// ngan and square wah.
fn in_local_units(m2: f64) -> String {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Texts {
        area: String,
    }
    static T: ByLang<Texts> = ByLang::new();
    let hundredths = |v: f64| {
        let text = num2(v);
        let text = text.trim_end_matches('0');
        text.trim_end_matches(['.', ',']).to_string()
    };
    let v = match current() {
        Lang::Ru => hundredths(m2 / 100.0),
        Lang::En => hundredths(m2 / 4_046.856_422_4),
        Lang::ZhCn => hundredths(m2 * 3.0 / 2000.0),
        Lang::EsMx => hundredths(m2 / 10_000.0),
        Lang::Th => {
            // A wah is 2 m, a ngan 100 square wah, a rai 4 ngan.
            let wah = (m2 / 4.0 * 10.0).round() / 10.0;
            let (rai, rest) = ((wah / 400.0).floor(), wah % 400.0);
            let (ngan, rest) = ((rest / 100.0).floor(), rest % 100.0);
            format!("{}-{}-{}", num(rai), num(ngan), num(rest))
        }
    };
    object(TextFile::Texts, "plot", &T).area.replace("{v}", &v)
}

/// The area the contour has against the one the papers give.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AreaFits {
    Yes,
    /// Off by more than a paper is, by less than a hand on a map.
    Nearly,
    No,
}

/// Compares areas: within `close` they are the same, beyond `far` they are of two plots.
pub fn area_fits(got_m2: f64, said_m2: f64, close: f64, far: f64) -> AreaFits {
    let off = (got_m2 - said_m2).abs();
    if off <= (said_m2 * close).max(1.0) {
        AreaFits::Yes
    } else if off <= said_m2 * far {
        AreaFits::Nearly
    } else {
        AreaFits::No
    }
}

/// The area of the plot of `site`, square metres.
pub fn area_m2(site: &Site) -> f64 {
    let b = site.boundary.as_ref();
    b.map_or(0.0, |b| poly(&b.value).area() as f64 / 1e6)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 1472 m2 as people of five languages say it.
    #[test]
    fn a_plot_in_the_units_of_its_language() {
        let was = current();
        let of = |l| {
            sikkatu_model::lang::set(l);
            in_local_units(1472.0)
        };
        let all = [Lang::Ru, Lang::En, Lang::ZhCn, Lang::EsMx, Lang::Th].map(of);
        sikkatu_model::lang::set(was);
        assert!(
            all[0].contains("14,72") && all[1].contains("0.36"),
            "{all:?}"
        );
        assert!(
            all[2].contains("2.21") && all[3].contains("0.15"),
            "{all:?}"
        );
        // 368 square wah: no rai, three ngan and 68 wah.
        assert!(all[4].contains("0-3-68 "), "{all:?}");
    }
}
