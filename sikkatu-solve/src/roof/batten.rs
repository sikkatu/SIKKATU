// SPDX-License-Identifier: AGPL-3.0-or-later
//! The battens across the rafters, under the covering. They are chosen first: their weight lies
//! on the rafters, and how far they reach is how far the rafters are apart.
//!
//! A batten is a beam over two bays: with the covering and the snow all over it bends most over
//! the rafter between them, `q l^2 / 8`; with a man in the middle of one bay and the covering,
//! under him, `0.07 g l^2 + 0.207 P l`. On a slope it bends both ways. Where it crosses a rafter
//! it is nailed, screwed or welded against the wind ([`Crossing`]).
//!
//! At a gable they go on beyond the last rafter and carry the eaves there, `q l^2 / 2`: under
//! the snow, under the wind from below, and under a man, whom the board along their ends spreads
//! over three of them. Where the usual ones are too weak for that, wider boards of the same
//! height lie in their place there ([`Ends`]); so they do at the corners under a hip, where it
//! is farther from the first jack rafter to the hip than from one rafter to the next.

use sikkatu_model::rafters::{batten_places, Why};
use sikkatu_model::RoofKind;

use super::data::{rules, Profile};
use super::net::On;
use super::shape::{Face, Shape, Side};
use super::strength::{Lasts, Stuff};

/// The battens of a roof: what they are of, how far apart, how much of their strength, or of the
/// sag allowed, they need, and what goes on beyond a gable.
#[derive(Clone, Debug)]
pub struct Batten {
    pub of: Profile,
    pub step: f64,
    pub used: (f64, Why),
    pub ends: Option<Ends>,
    /// At the corners under hips, where the roof has gables too and `ends` are those of them.
    pub corner: Option<Ends>,
}

/// What carries the eaves beyond the last rafter: at a gable the battens themselves, or boards
/// in their place, from a rafter inside over the last one to the edge of the roof, with a board
/// along their ends; at the corner under a hip boards from the second jack rafter over the first
/// one to the hip.
#[derive(Clone, Debug)]
pub struct Ends {
    pub of: Profile,
    pub barge: Option<Profile>,
    pub long: f64,
    /// How many bays in they begin, how many of them there are, and on how many members each
    /// lies.
    pub back: usize,
    pub count: usize,
    pub on: usize,
    /// From one rafter to the next.
    pub bay: f64,
    pub used: (f64, Why),
    pub pulls: [f64; 3],
    /// What all of them weigh more than the battens they lie in the place of: on a millimetre
    /// of the last rafters, or of the hips, N.
    pub more: f64,
}

/// A batten over a rafter: how high it is, how far apart they are, what pulls one of them off
/// the rafter and what pushes it down the slope, N.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crossing {
    pub high: f64,
    pub step: f64,
    pub pull: f64,
    pub slide: f64,
    pub ends: Option<Over>,
}

/// Those that go on beyond the last rafter: on how many members all of them lie, on how many of
/// them in the place of a batten, and what pulls one off its rafters, N: the wind off the last
/// one, the snow and a man off the one it begins on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Over {
    pub on: usize,
    pub own: usize,
    pub pulls: [f64; 3],
}

/// The most snow on the planes `k` of the slopes, by the plan, kPa.
fn snow(s: &Shape, on: &On, k: usize) -> f64 {
    let most = s.faces.iter().map(|f| f.planes[k]);
    let most = most.flat_map(|i| on.snow.iter().map(move |w| w[i].most()));
    most.fold(0.0, f64::max)
}

/// The slopes of a roof from the eaves up: the sine and the cosine of each.
fn slopes(s: &Shape) -> [(f64, f64); 2] {
    let f = &s.faces[0];
    [f.band_deg, f.deg].map(|deg| libm::sincos(deg / 180.0 * core::f64::consts::PI))
}

impl Batten {
    /// Where one of them lies on a rafter, those `apart` from each other: the wind lifts it by
    /// `lifts` kPa with the lightest covering there is; the heaviest one with its snow slides
    /// down the slope.
    pub fn crossing(
        &self,
        s: &Shape,
        on: &On,
        lifts: f64,
        snow_gamma: f64,
        apart: f64,
    ) -> Crossing {
        let r = rules();
        let l = &r.loads;
        let by = self.step * apart / 1000.0;
        let mut out = Crossing {
            high: self.of.high,
            step: self.step,
            pull: 0.0,
            slide: 0.0,
            ends: None,
        };
        for (e, own) in [(&self.ends, self.wider()), (&self.corner, true)] {
            let Some(e) = e else { continue };
            let over = out.ends.get_or_insert(Over {
                on: 0,
                own: 0,
                pulls: [0.0; 3],
            });
            over.on += e.count * e.on;
            over.own += if own { e.count * e.back } else { 0 };
            for (a, b) in over.pulls.iter_mut().zip(e.pulls) {
                *a = a.max(b);
            }
        }
        for (k, (sin, cos)) in slopes(s).into_iter().enumerate() {
            let up = lifts * r.wind.small * r.wind.gamma - on.light * l.least_gamma * cos;
            let hard = on.heavy * l.covering_gamma + snow(s, on, k) * snow_gamma * cos;
            out.pull = out.pull.max(up * by);
            out.slide = out.slide.max(hard * sin * by);
        }
        out
    }

    /// The first of those there are that carries the covering, the snow and a man from one
    /// rafter to the next; `None` where none does.
    pub fn choose(
        s: &Shape,
        stuff: Stuff,
        on: &On,
        tiles: bool,
        snow_gamma: f64,
        apart: f64,
        least_jack: f64,
    ) -> Option<Batten> {
        let (step, all) = rules().battens(stuff.kind, tiles);
        let gable = s.faces.iter().any(|f| f.rake > 0.0);
        let places = s.places(apart, least_jack);
        // Some rafters of a hip roof may stand a little farther from each other.
        let bay = s.widest(apart, least_jack).max(apart);
        all.into_iter().find_map(|of| {
            let own = used(s, stuff, on, &of, step, snow_gamma, bay);
            let hips = if s.hipped() {
                let first = first_short(s, &places);
                at_corner(s, stuff, on, &of, step, snow_gamma, [apart, first])?
            } else {
                None
            };
            let (ends, corner) = if s.hipped() && !gable {
                (hips, None)
            } else {
                let ends = at_gable(s, stuff, on, &of, step, snow_gamma, &places)?;
                (ends, hips)
            };
            (own.0 <= 1.0).then_some(Batten {
                of,
                step,
                used: own,
                ends,
                corner,
            })
        })
    }

    /// Whether other boards than the battens carry the eaves beyond the last rafter.
    pub fn wider(&self) -> bool {
        self.ends.as_ref().is_some_and(|e| e.of.side > self.of.side)
    }

    /// The weight of all of them on a square metre of the slope, kPa.
    pub fn kpa(&self, density: f64) -> f64 {
        self.of.weight(density) / self.step * 1000.0
    }
}

/// How far from the corner of the walls the first of the rafters on a hip is, at the most.
fn first_short(s: &Shape, places: &[Vec<f64>]) -> f64 {
    let mut out = 0.0f64;
    for (f, v) in s.faces.iter().zip(places) {
        let ends = [v.first().map(|v| v - f.from), v.last().map(|v| f.to - v)];
        for (far, side) in ends.into_iter().zip(f.ends) {
            if side == Side::Hip {
                out = out.max(far.unwrap_or(0.0));
            }
        }
    }
    out
}

/// How long a slope is from its eaves to its top, or to those on the high side of a shed.
fn sloped(s: &Shape, f: &Face) -> f64 {
    let steep = |tan: f64| (1.0 + tan * tan).sqrt();
    let over = if s.kind == RoofKind::Shed {
        f.eaves
    } else {
        0.0
    };
    match f.band {
        Some((tan, to)) => (to + f.eaves) * steep(tan) + (f.deep - to) * steep(f.tan),
        None => (f.deep + f.eaves + over) * steep(f.tan),
    }
}

/// How hard the wind lifts a batten beyond the walls, N/mm.
fn lifts(s: &Shape, stuff: Stuff, on: &On, p: &Profile, step: f64) -> f64 {
    let (r, w) = (&rules().loads, &rules().wind);
    let own = p.weight(stuff.density());
    let up = on.wind * w.over_gable(s.faces[0].deg) * w.small * w.gamma / 1000.0 * step;
    let least = slopes(s).map(|(_, cos)| (on.light / 1000.0 * step + own) * r.least_gamma * cos);
    (up - least[0].min(least[1])).max(0.0)
}

/// What carries the eaves of a gable over battens `p`: these where they do it, else wider boards;
/// nothing where the roof ends over its walls, `None` where no board does it.
fn at_gable(
    s: &Shape,
    stuff: Stuff,
    on: &On,
    p: &Profile,
    step: f64,
    snow_gamma: f64,
    places: &[Vec<f64>],
) -> Option<Option<Ends>> {
    let rake = s.faces.iter().map(|f| f.rake).fold(0.0, f64::max);
    if rake <= 0.0 {
        return Some(None);
    }
    // The rafters as they stand at each gable: the least bay there, and how many of them in the
    // boards begin.
    let gables = s.faces.iter().zip(places).flat_map(|(f, v)| {
        let ends = f.ends.into_iter().enumerate();
        let ends = ends.filter(|(_, e)| *e == Side::Gable);
        ends.map(move |(k, _)| (f, k, v))
    });
    let gables: Vec<(&Face, usize, &Vec<f64>)> = gables.collect();
    let bays = gables.iter().filter_map(|(_, k, v)| match k {
        0 => v.windows(2).next().map(|w| w[1] - w[0]),
        _ => v.windows(2).last().map(|w| w[1] - w[0]),
    });
    let bay = bays.reduce(f64::min)?;
    let least = gables.iter().map(|g| g.2.len()).min()?;
    let back = ((rake / bay).ceil().max(1.0) as usize).min(least.max(2) - 1);
    let arm = back as f64 * bay;
    let all = core::iter::once(p.clone()).chain(rules().wider(stuff.kind, p));
    let mut all = all.map(|of| (hangs(s, stuff, on, &of, step, snow_gamma, [rake, arm]), of));
    let ((used, pulls), of) = all.find(|x| x.0 .0 .0 <= 1.0)?;
    let barge = rules().barge(stuff.kind, p);
    let rows = |f: &Face| batten_places(sloped(s, f), step, p.side).len();
    let weight = |p: &Profile| p.weight(stuff.density());
    Some(Some(Ends {
        long: rake + arm,
        back,
        bay,
        count: gables.iter().map(|g| rows(g.0)).sum(),
        on: back + 1,
        used,
        pulls,
        more: (weight(&of) - weight(p)) * (rake + arm) / step + weight(&barge),
        of,
        barge: Some(barge),
    }))
}

/// What lies in the place of the battens `p` at the corners of a hip roof, where the first jack
/// rafter is `first` from the corner of the walls: the lower a batten is the farther it reaches
/// from there to the hip, farther than from one rafter to the next. `None` where no board does
/// it, nothing where the battens do.
fn at_corner(
    s: &Shape,
    stuff: Stuff,
    on: &On,
    p: &Profile,
    step: f64,
    snow_gamma: f64,
    [apart, first]: [f64; 2],
) -> Option<Option<Ends>> {
    let f = &s.faces[0];
    let far = first + f.eaves;
    let all = core::iter::once(p.clone()).chain(rules().wider(stuff.kind, p));
    let mut all = all.map(|of| (used(s, stuff, on, &of, step, snow_gamma, far), of));
    let (used, of) = all.find(|x| x.0 .0 <= 1.0)?;
    if far <= apart + 1.0 || of.side <= p.side {
        return Some(None);
    }
    let tan = f.tan_at(-1.0);
    let rows = ((far - apart) * (1.0 + tan * tan).sqrt() / step).floor() + 1.0;
    let hip = (f.deep + f.eaves) * core::f64::consts::SQRT_2;
    let weight = |p: &Profile| p.weight(stuff.density());
    let pull = lifts(s, stuff, on, &of, step) * 1.25 * (far + apart) / 2.0;
    // On both sides of each of the hips over the corners.
    let hips = s.creases.iter().filter(|c| !c.valley && c.from < 0.0);
    Some(Some(Ends {
        barge: None,
        long: far + apart,
        back: 1,
        bay: apart,
        count: rows as usize * 2 * hips.count(),
        on: 3,
        used,
        pulls: [pull, 0.0, 0.0],
        more: (weight(&of) - weight(p)) * (far + apart) * rows * 2.0 / hip,
        of,
    }))
}

/// How much of its strength, or of the sag allowed, a batten needs that hangs `l` beyond the
/// last rafter and begins `arm` before it, and what pulls it off its rafters ([`Over`]).
fn hangs(
    s: &Shape,
    stuff: Stuff,
    on: &On,
    p: &Profile,
    step: f64,
    snow_gamma: f64,
    [l, arm]: [f64; 2],
) -> ((f64, Why), [f64; 3]) {
    let r = &rules().loads;
    let own = p.weight(stuff.density());
    let mut worst = (0.0, Why::Least);
    let up = lifts(s, stuff, on, p, step);
    let mut pulls = [up * l * (1.0 + l / (2.0 * arm)), 0.0, 0.0];
    for (k, (sin, cos)) in slopes(s).into_iter().enumerate() {
        let g = on.heavy / 1000.0 * step;
        let q = snow(s, on, k) / 1000.0 * step * cos;
        let hard = g * r.covering_gamma + own * r.own_gamma;
        let bends =
            |m: f64, lasts: Lasts| m * (cos / p.wy + sin / p.wz) / (p.strong * stuff.share(lasts));
        // The board along the ends spreads him over three of them.
        let man = r.man_kn * 1000.0 * r.man_gamma / 3.0;
        // A free end sags as a beam twice as long.
        let sag = (g + own + q) * cos * l * l * l * l / (8.0 * stuff.e() * p.iy);
        let all = [
            (
                bends((hard + q * snow_gamma) * l * l / 2.0, Lasts::Snow),
                Why::Bend,
            ),
            (bends(hard * l * l / 2.0 + man * l, Lasts::Short), Why::Bend),
            (
                up * l * l / 2.0 / p.wy / (p.strong * stuff.share(Lasts::Wind)),
                Why::Bend,
            ),
            (sag / rules().sag(2.0 * l), Why::Sag),
        ];
        for v in all {
            if v.0 > worst.0 {
                worst = v;
            }
        }
        let snow = (hard + q * snow_gamma) * cos * l * l / (2.0 * arm);
        let short = (hard * l * l / 2.0 + man * l) * cos / arm;
        pulls = [pulls[0], pulls[1].max(snow), pulls[2].max(short)];
    }
    (worst, pulls)
}

fn used(
    s: &Shape,
    stuff: Stuff,
    on: &On,
    p: &Profile,
    step: f64,
    snow_gamma: f64,
    l: f64,
) -> (f64, Why) {
    let r = &rules().loads;
    let own = p.weight(stuff.density());
    let mut worst = (0.0, Why::Least);
    let mut put = |v: f64, why: Why| {
        if v > worst.0 {
            worst = (v, why);
        }
    };
    for (k, (sin, cos)) in slopes(s).into_iter().enumerate() {
        // N/mm along the batten; the snow by the plan, the most of any way on any slope.
        let g = on.heavy / 1000.0 * step;
        let q = snow(s, on, k) / 1000.0 * step * cos;
        let hard = g * r.covering_gamma + own * r.own_gamma;
        let bends =
            |m: f64, lasts: Lasts| m * (cos / p.wy + sin / p.wz) / (p.strong * stuff.share(lasts));
        put(
            bends((hard + q * snow_gamma) * l * l / 8.0, Lasts::Snow),
            Why::Bend,
        );
        let man = r.man_kn * 1000.0 * r.man_gamma;
        put(
            bends(0.07 * hard * l * l + 0.207 * man * l, Lasts::Short),
            Why::Bend,
        );
        let sag = 2.13 / 384.0 * (g + own + q) * cos * l * l * l * l / (stuff.e() * p.iy);
        put(sag / rules().sag(l), Why::Sag);
    }
    worst
}
