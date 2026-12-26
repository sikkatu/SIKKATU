// SPDX-License-Identifier: AGPL-3.0-or-later
//! The straps that keep the rafters of a gable or of a shed from falling over along the ridge
//! (PR 5.7): crosses in the planes of the slopes, from the wall to the ridge, in the bays at
//! both ends. Under a hip the slopes at the ends do that.
//!
//! What pushes that way is the wind on the walls of the gables, as much of it as their slanted
//! edges get, and a part of all that the roof bears, for no rafter is quite plumb. Of the two
//! straps of a cross the one that is pulled holds, the other one is slack.

use sikkatu_model::rafters::{
    Brace, Fix, Foot, Joint, JointKind, Made, Part, PartKind, RafterKind, Why,
};
use sikkatu_model::RoofKind;

use super::data::rules;
use super::net::{Net, On};
use super::place::steep;
use super::shape::{Face, Shape};

/// The wind before a wall and behind the other one (SP 20.13330.2016, B.1.2).
const FACES: f64 = 0.8 + 0.5;
/// So much of what the roof bears pushes aside.
const LEANS: f64 = 0.02;
/// How much longer a strap is than from one end of its way to the other: both are laid down the
/// side of a rafter.
const ENDS_MM: f64 = 400.0;

/// The straps, what they are cut from and how their ends hold.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Braces {
    pub all: Vec<Brace>,
    pub parts: Vec<Part>,
    pub joint: Option<Joint>,
}

/// A slope between two lines along the eaves where it does not bend.
struct Panel<'a> {
    face: &'a Face,
    from: f64,
    to: f64,
}

impl Panel<'_> {
    fn high(&self) -> f64 {
        (self.to - self.from) * steep(self.face.tan_at((self.from + self.to) / 2.0))
    }
}

fn panels(f: &Face) -> Vec<Panel<'_>> {
    let at: Vec<f64> = match f.band {
        Some((_, to)) if to > 1.0 && to < f.deep - 1.0 => vec![0.0, to, f.deep],
        _ => vec![0.0, f.deep],
    };
    at.windows(2)
        .map(|w| Panel {
            face: f,
            from: w[0],
            to: w[1],
        })
        .collect()
}

/// The first and the last rafter of each cross, by their numbers: as near to half of a right
/// angle as the rafters let it be, one at each end of a long roof, one over the whole of a short
/// one.
fn crosses(at: &[f64], high: f64) -> Vec<[usize; 2]> {
    /// Two of them have to be at least so much of their height wide.
    const LEAST: f64 = 0.6;
    let last = at.len() - 1;
    let long = at[last] - at[0];
    let half = last / 2;
    if half == 0 || long / 2.0 < LEAST * high {
        return vec![[0, last]];
    }
    let off = |i: &usize| ((at[*i] - at[0]) - high).abs();
    let n = (1..=half)
        .min_by(|a, b| off(a).total_cmp(&off(b)))
        .unwrap_or(half);
    vec![[0, n], [last - n, last]]
}

/// The area of the wall of a gable over the line of the eaves, mm2, and what part of the wind on
/// it its slanted edges get: that nearer to them than to the lower one.
fn wall(s: &Shape) -> (f64, f64) {
    const STRIPS: u32 = 64;
    let (mut area, mut along) = (0.0, 0.0);
    for f in &s.faces {
        let step = f.deep / f64::from(STRIPS);
        for i in 0..STRIPS {
            let t = (f64::from(i) + 0.5) * step;
            area += f.rise(t) * step;
            along += step * steep(f.tan_at(t));
        }
    }
    let base: f64 = s.faces.iter().map(|f| f.deep).sum();
    // The high wall of a shed holds its side too.
    if s.kind == RoofKind::Shed {
        along += s.faces[0].rise(s.faces[0].deep);
    }
    (area, along / (along + base))
}

/// What pushes the roof along its ridge, N.
fn push(s: &Shape, on: &On, feet: &[Foot]) -> f64 {
    let (area, part) = wall(s);
    let wind = FACES * on.wind * rules().wind.gamma / 1000.0 * area * part;
    let bears: f64 = feet.iter().map(|f| f.most_kn).sum();
    wind + LEANS * bears * 1000.0
}

/// The braces of a roof whose frame stands on `feet`, `over` the lines of its slopes by the
/// tops of the rafters.
pub fn braces(
    s: &Shape,
    net: &Net,
    on: &On,
    material: RafterKind,
    over: &dyn Fn(&Face, f64) -> f64,
    feet: &[Foot],
) -> Braces {
    let mut out = Braces::default();
    if s.kind == RoofKind::Hip {
        return out;
    }
    let force = push(s, on, feet) / s.faces.len() as f64;
    let r = rules();
    // Each panel: its straps, by their two ends, and what one of them takes.
    let mut most = 0.0f64;
    let mut found: Vec<(f64, [[i64; 3]; 2])> = Vec::new();
    for (i, f) in s.faces.iter().enumerate() {
        let own = net.sticks.iter().filter(|x| x.face == Some(i));
        let mut at: Vec<f64> = own
            .filter(|x| matches!(x.kind, PartKind::Rafter | PartKind::Edge))
            .map(|x| x.s)
            .collect();
        at.sort_by(f64::total_cmp);
        at.dedup();
        if at.len() < 2 {
            return Braces::default();
        }
        for p in panels(f) {
            let high = p.high();
            let all = crosses(&at, high);
            for [a, b] in &all {
                let wide = at[*b] - at[*a];
                let long = (wide * wide + high * high).sqrt();
                most = most.max(force / all.len() as f64 * long / wide);
                let point = |s: f64, t: f64| {
                    let v = f.at(s, t);
                    [v[0], v[1], v[2] + over(f, t)].map(|v| v.round() as i64)
                };
                let long = ((long + ENDS_MM) / 10.0).ceil() * 10.0;
                for [u, v] in [[*a, *b], [*b, *a]] {
                    found.push((long, [point(at[u], p.from), point(at[v], p.to)]));
                }
            }
        }
    }
    let of = &r.brace;
    let kinds = of.made(material);
    // The one that is wide enough, or as many of the widest as it takes.
    let last = kinds.len() - 1;
    let k = kinds
        .iter()
        .position(|k| most <= k[2] * of.mpa)
        .unwrap_or(last);
    let [wide, thick, net_mm2] = kinds[k];
    let strong = net_mm2 * of.mpa;
    let n = (most / strong - 1e-9).ceil().max(1.0);
    let used = most / (n * strong);
    let (fix, held) = match material {
        RafterKind::Timber => {
            // In two rows on the side of the rafter.
            let nails = ((most / of.nail.newtons / 2.0).ceil() * 2.0).max(4.0);
            let fix = Fix::Nails {
                n: nails as u32,
                d_mm: of.nail.d_mm,
                l_mm: of.nail.l_mm,
            };
            (fix, most / (nails * of.nail.newtons))
        }
        RafterKind::Steel => {
            let w = &r.steel.weld;
            let by_mm = w.beta * w.leg_mm * w.mpa;
            let long = ((most / by_mm / 10.0).ceil() * 10.0).max(2.0 * wide);
            let fix = Fix::Weld {
                leg_mm: w.leg_mm,
                long_mm: long,
            };
            (fix, most / (long * by_mm))
        }
    };
    let name = match material {
        RafterKind::Timber => "strap",
        RafterKind::Steel => "flat",
    };
    let made = Made {
        n: n as u32,
        b_mm: wide,
        h_mm: thick,
        t_mm: Some(thick),
        flange_mm: None,
        tube: false,
        name: Some(name.into()),
    };
    let mut lengths: Vec<f64> = found.iter().map(|x| x.0).collect();
    lengths.sort_by(|a, b| b.total_cmp(a));
    lengths.dedup();
    let mark = |i: usize| format!("{}{}", super::letters(PartKind::Brace), i + 1);
    let of_length = |long: f64| lengths.iter().position(|l| *l == long).unwrap_or(0);
    let straps = found.iter().map(|(long, [a, b])| Brace {
        mark: mark(of_length(*long)),
        a: *a,
        b: *b,
    });
    out.all = straps.collect();
    let up = |v: f64| (v * 1000.0).ceil() / 1000.0;
    let kn = |v: f64| (v / 10.0).round() / 100.0;
    let density = r.steel.density_kg_m3;
    let count = |i: usize| found.iter().filter(|x| of_length(x.0) == i).count() as u32;
    out.parts = lengths
        .iter()
        .enumerate()
        .map(|(i, long)| Part {
            mark: mark(i),
            kind: PartKind::Brace,
            made: made.clone(),
            length_mm: *long as i64,
            splices_mm: Vec::new(),
            count: count(i),
            used: up(used),
            why: Why::Least,
            m_knm: 0.0,
            v_kn: 0.0,
            n_kn: kn(most),
            kg: (n * wide * thick * long * 1e-9 * density * f64::from(count(i)) * 10.0).round()
                / 10.0,
        })
        .collect();
    out.joint = Some(Joint {
        kind: JointKind::Brace,
        of: None,
        made: None,
        marks: Vec::new(),
        count: 2 * found.len() as u32,
        press_kn: 0.0,
        pull_kn: kn(most),
        shear_kn: 0.0,
        m_knm: None,
        held: vec![fix],
        used: up(held),
    });
    out
}

#[cfg(test)]
mod tests {
    use core::f64::consts::SQRT_2;

    use super::*;

    #[test]
    fn a_cross_is_as_wide_as_it_is_high() {
        // Rafters every 600 mm over 12 m, the slope 5 m long: 4800 is the nearest to it.
        let at: Vec<f64> = (0..=20).map(|i| f64::from(i) * 600.0).collect();
        assert_eq!(crosses(&at, 5000.0), [[0, 8], [12, 20]]);
        // Over 6 m two would be too steep: 3000 of 5200.
        let at: Vec<f64> = (0..=10).map(|i| f64::from(i) * 600.0).collect();
        assert_eq!(crosses(&at, 5200.0), [[0, 10]]);
        assert_eq!(crosses(&at, 3000.0), [[0, 5], [5, 10]]);
        assert_eq!(crosses(&[0.0, 900.0], 3000.0), [[0, 1]]);
        // Half of a right angle: a strap is longer than its cross is wide by the root of two.
        let (wide, high) = (3000.0f64, 3000.0f64);
        let long = (wide * wide + high * high).sqrt();
        assert!((long / wide - SQRT_2).abs() < 1e-12);
    }
}
