// SPDX-License-Identifier: AGPL-3.0-or-later
//! The balance of heat in all the rooms of a house at once, on a day that comes again and again.
//!
//! Every room has its air and what its faces see of each other: both are temperatures (the
//! second one is that of a star the faces shine to). A face gives heat to both, takes what the
//! sun and the lamps throw on it, and passes the rest on into the wall, the floor or the window
//! behind it ([`super::layers`]). Of a cooled room the air is known and the heat to be taken
//! out of it is not; of the others the air is warm as it comes out, and what gets into it goes
//! on to its neighbours.
//!
//! All of this is linear, so each source of heat is followed by itself: what the roof over the
//! corridor brings into a bedroom is told as heat of the roof. The day is a mean and swings of a
//! whole number of rounds; each of them has its own small system of equations, and the answer is
//! exact, with no steps in time to be chosen and no days to warm the house up.

use super::cx::{solve, Cx};
use super::layers::{pass, Layer, Pass};

/// A day in quarters of an hour.
pub const STEPS: usize = 96;
/// The swings of a day so many quarters can tell.
const ROUNDS: usize = STEPS / 2;
/// Radians a second of a swing that comes once a day.
const OMEGA: f64 = 2.0 * core::f64::consts::PI / 86_400.0;

/// Something that goes on through the day: its value in the middle of each quarter.
pub type Line = [f64; STEPS];

/// The hour of the clock in the middle of a quarter.
pub fn clock(step: usize) -> f64 {
    (step as f64 + 0.5) * 24.0 / STEPS as f64
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Room {
    /// Whether its air is kept as cool as is asked for.
    pub cooled: bool,
    /// The air from outside that comes into it, W/K.
    pub fresh_w_k: f64,
    /// What its air and the things in it take in, J/K.
    pub holds_j_k: f64,
}

/// A face in a room, with what it gives to the air and to the other faces, W/(m² K).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Side {
    pub room: usize,
    pub air: f64,
    pub others: f64,
}

/// A wall, a floor, a roof, a window: `layers` from its near face on, without the air on it.
#[derive(Clone, Debug, PartialEq)]
pub struct Body {
    pub m2: f64,
    pub layers: Vec<Layer>,
    pub near: Side,
    /// None where it goes out; the air there is its last layer.
    pub far: Option<Side>,
}

/// Air that goes from one room into another, W/K.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Draught {
    pub from: usize,
    pub into: usize,
    pub w_k: f64,
}

/// Where a source of heat acts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum At {
    /// The temperature beyond the last layer of a body that goes out.
    Beyond(usize),
    /// On the near face of a body, W/m².
    Near(usize),
    /// On its far face in another room, W/m².
    Far(usize),
    /// Into the air of a room, W.
    Air(usize),
    /// The temperature of the air that comes into a room from outside.
    Fresh(usize),
    /// How much warmer than the rest of the house a cooled room is kept.
    Kept(usize),
}

/// A line that acts somewhere, so many times over.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drive {
    pub source: usize,
    pub at: At,
    pub line: usize,
    pub times: f64,
}

/// The rooms with all that lies between them and outside.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Net {
    pub rooms: Vec<Room>,
    pub bodies: Vec<Body>,
    pub draughts: Vec<Draught>,
}

/// What comes of a day.
#[derive(Clone, Debug, PartialEq)]
pub struct Held {
    /// The heat to be taken out of each cooled room, W, by its source; nothing of the others.
    pub heat: Vec<Vec<Line>>,
    /// How much warmer than the cooled ones the air of each other room is, K.
    pub warm: Vec<Option<Line>>,
}

/// The cosines and sines of the middles of the quarters.
struct Circle([(f64, f64); 2 * STEPS]);

impl Circle {
    fn new() -> Circle {
        Circle(std::array::from_fn(|i| {
            let a = core::f64::consts::PI * i as f64 / STEPS as f64;
            (libm::cos(a), libm::sin(a))
        }))
    }

    /// Of the swing `k` in the middle of the quarter `j`.
    fn at(&self, k: usize, j: usize) -> (f64, f64) {
        self.0[k * (2 * j + 1) % (2 * STEPS)]
    }

    /// The swings of a line.
    fn swings(&self, line: &Line) -> Vec<Cx> {
        let of = |k: usize| {
            let mut sum = Cx::ZERO;
            for (j, v) in line.iter().enumerate() {
                let (c, s) = self.at(k, j);
                sum += Cx {
                    re: v * c,
                    im: -v * s,
                };
            }
            sum.times(1.0 / STEPS as f64)
        };
        (0..=ROUNDS).map(of).collect()
    }

    /// The line of its swings.
    fn line(&self, swings: &[Cx]) -> Line {
        std::array::from_fn(|j| {
            let one = |(k, x): (usize, &Cx)| {
                let (c, s) = self.at(k, j);
                let twice = if k == 0 || k == ROUNDS { 1.0 } else { 2.0 };
                twice * (x.re * c - x.im * s)
            };
            swings.iter().enumerate().map(one).sum()
        })
    }
}

/// How the faces of a body follow what acts on them: `own` times what acts on the face itself and
/// `other` times what acts on the other one. What acts is the air of its room, the star, the light
/// on it and, on the way out, the weather.
struct Faces {
    near: [Cx; 2],
    far: [Cx; 2],
    out: Cx,
}

impl Faces {
    fn of(b: &Body, p: &Pass) -> Faces {
        let a = p.first + Cx::real(b.near.air + b.near.others);
        let Some(f) = b.far else {
            return Faces {
                near: [Cx::ONE / a, Cx::ZERO],
                far: [Cx::ZERO; 2],
                out: p.across,
            };
        };
        let d = p.second + Cx::real(f.air + f.others);
        let whole = a * d - p.across * p.across;
        let across = p.across / whole;
        Faces {
            near: [d / whole, across],
            far: [a / whole, across],
            out: Cx::ZERO,
        }
    }
}

impl Net {
    /// The balance of a day: `lines` act by `drives`, each for one of so many `sources`. None
    /// where the equations have no answer: a body that holds no heat up, a room without faces.
    pub fn day(&self, lines: &[Line], drives: &[Drive], sources: usize) -> Option<Held> {
        let circle = Circle::new();
        let lines: Vec<Vec<Cx>> = lines.iter().map(|l| circle.swings(l)).collect();
        let n = self.rooms.len();
        // The stars of all the rooms, then the air of those that are not cooled.
        let mut air = vec![None; n];
        let mut size = n;
        for (r, at) in self.rooms.iter().zip(&mut air) {
            if !r.cooled {
                *at = Some(size);
                size += 1;
            }
        }
        let mut heat = vec![vec![Vec::with_capacity(ROUNDS + 1); sources]; n];
        let mut warm = vec![Vec::with_capacity(ROUNDS + 1); n];
        for (k, omega) in (0..=ROUNDS).map(|k| (k, OMEGA * k as f64)) {
            let faces: Option<Vec<Faces>> = self
                .bodies
                .iter()
                .map(|b| pass(&b.layers, omega).map(|p| Faces::of(b, &p)))
                .collect();
            let faces = faces?;
            // What acts on every face by its sources, W/m², and into the air of every room, W.
            let mut on = vec![[vec![Cx::ZERO; sources], vec![Cx::ZERO; sources]]; faces.len()];
            let mut into = vec![vec![Cx::ZERO; sources]; n];
            let mut kept = vec![vec![Cx::ZERO; sources]; n];
            for d in drives {
                let v = lines[d.line][k].times(d.times);
                match d.at {
                    At::Beyond(b) => on[b][0][d.source] += v * faces[b].out,
                    At::Near(b) => on[b][0][d.source] += v,
                    At::Far(b) => on[b][1][d.source] += v,
                    At::Air(r) => into[r][d.source] += v,
                    At::Fresh(r) => into[r][d.source] += v.times(self.rooms[r].fresh_w_k),
                    At::Kept(r) => kept[r][d.source] += v,
                }
            }
            let mut a = vec![vec![Cx::ZERO; size]; size];
            let mut b = vec![vec![Cx::ZERO; sources]; size];
            // What the air of a room loses by itself: to the air from outside and into its own
            // things, and with the air that comes from other rooms.
            let mut own: Vec<Cx> = self
                .rooms
                .iter()
                .map(|r| Cx {
                    re: r.fresh_w_k,
                    im: omega * r.holds_j_k,
                })
                .collect();
            for d in &self.draughts {
                own[d.into] += Cx::real(d.w_k);
            }
            for (body, (f, on)) in self.bodies.iter().zip(faces.iter().zip(&on)) {
                for (s, by, here) in sides(body, f) {
                    // The face gives `s.others` to the star and `s.air` to the air of its room.
                    let gives = [(Some(s.room), s.others), (air[s.room], s.air)];
                    for (row, h) in gives {
                        let Some(row) = row else { continue };
                        let share = body.m2 * h;
                        a[row][row] -= Cx::real(share);
                        for (t, m, there) in
                            [(s, by[0], here), (other(body, here), by[1], 1 - here)]
                        {
                            let m = m.times(share);
                            a[row][t.room] += m.times(t.others);
                            if let Some(col) = air[t.room] {
                                a[row][col] += m.times(t.air);
                            }
                            for (q, right) in b[row].iter_mut().enumerate() {
                                *right -= m * (on[there][q] + kept[t.room][q].times(t.air));
                            }
                        }
                    }
                }
            }
            for (r, at) in air.iter().enumerate() {
                if let Some(row) = *at {
                    a[row][row] -= own[r];
                    for (right, v) in b[row].iter_mut().zip(&into[r]) {
                        *right -= *v;
                    }
                }
            }
            for d in &self.draughts {
                let Some(row) = air[d.into] else { continue };
                match air[d.from] {
                    Some(col) => a[row][col] += Cx::real(d.w_k),
                    None => {
                        for (right, v) in b[row].iter_mut().zip(&kept[d.from]) {
                            *right -= v.times(d.w_k);
                        }
                    }
                }
            }
            if !solve(&mut a, &mut b) {
                return None;
            }
            // The air of a room by its sources.
            let air_of = |r: usize, q: usize| air[r].map_or(kept[r][q], |at| b[at][q]);
            let mut out = vec![vec![Cx::ZERO; sources]; n];
            for (body, (f, on)) in self.bodies.iter().zip(faces.iter().zip(&on)) {
                for (s, by, here) in sides(body, f) {
                    if air[s.room].is_some() {
                        continue;
                    }
                    let to = other(body, here);
                    for (q, sum) in out[s.room].iter_mut().enumerate() {
                        let acts = |t: Side, there: usize| {
                            on[there][q]
                                + air_of(t.room, q).times(t.air)
                                + b[t.room][q].times(t.others)
                        };
                        let face = by[0] * acts(s, here) + by[1] * acts(to, 1 - here);
                        *sum += (face - kept[s.room][q]).times(body.m2 * s.air);
                    }
                }
            }
            for d in &self.draughts {
                if air[d.into].is_none() {
                    for (q, sum) in out[d.into].iter_mut().enumerate() {
                        *sum += air_of(d.from, q).times(d.w_k);
                    }
                }
            }
            for r in 0..n {
                if let Some(at) = air[r] {
                    warm[r].push(b[at].iter().fold(Cx::ZERO, |s, v| s + *v));
                    continue;
                }
                for q in 0..sources {
                    heat[r][q].push(out[r][q] + into[r][q] - kept[r][q] * own[r]);
                }
            }
        }
        let line = |s: &Vec<Cx>| circle.line(s);
        Some(Held {
            heat: heat.iter().map(|r| r.iter().map(line).collect()).collect(),
            warm: warm
                .iter()
                .zip(&air)
                .map(|(s, at)| at.map(|_| line(s)))
                .collect(),
        })
    }
}

/// The faces of a body that are in rooms: each with how it follows what acts, and whether it is
/// the near one (0) or the far one (1).
fn sides<'a>(b: &Body, f: &'a Faces) -> impl Iterator<Item = (Side, &'a [Cx; 2], usize)> {
    let far = b.far.map(|s| (s, &f.far, 1));
    std::iter::once((b.near, &f.near, 0)).chain(far)
}

/// The side across from the one that is `here`; of a body that goes out it is the near one, and
/// what acts there counts for nothing.
fn other(b: &Body, here: usize) -> Side {
    match here {
        0 => b.far.unwrap_or(b.near),
        _ => b.near,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wall(u: f64) -> Vec<Layer> {
        vec![Layer::bare(1.0 / u - 0.13)]
    }

    fn side(room: usize) -> Side {
        Side {
            room,
            air: 2.7,
            others: 5.0,
        }
    }

    fn cooled(fresh_w_k: f64) -> Room {
        Room {
            cooled: true,
            fresh_w_k,
            holds_j_k: 0.0,
        }
    }

    const FREE: Room = Room {
        cooled: false,
        fresh_w_k: 0.0,
        holds_j_k: 50_000.0,
    };

    fn even(v: f64) -> Line {
        [v; STEPS]
    }

    /// Two rooms with an even day: the heat goes by the resistances, and every source of it is
    /// told apart.
    #[test]
    fn an_even_day_goes_by_the_resistances() {
        let net = Net {
            rooms: vec![cooled(10.0), FREE],
            bodies: vec![
                Body {
                    m2: 20.0,
                    layers: wall(0.5),
                    near: side(0),
                    far: None,
                },
                // Between the two rooms.
                Body {
                    m2: 12.0,
                    layers: vec![Layer::bare(0.2)],
                    near: side(0),
                    far: Some(side(1)),
                },
                Body {
                    m2: 30.0,
                    layers: wall(0.4),
                    near: side(1),
                    far: None,
                },
            ],
            draughts: Vec::new(),
        };
        let drives = [
            Drive {
                source: 0,
                at: At::Beyond(0),
                line: 0,
                times: 1.0,
            },
            Drive {
                source: 1,
                at: At::Beyond(2),
                line: 0,
                times: 1.0,
            },
            Drive {
                source: 2,
                at: At::Fresh(0),
                line: 0,
                times: 1.0,
            },
            Drive {
                source: 3,
                at: At::Air(0),
                line: 1,
                times: 2.0,
            },
        ];
        let held = net.day(&[even(10.0), even(50.0)], &drives, 4).unwrap();
        let at = |q: usize| held.heat[0][q][40];
        // The same rooms as a net of nodes, solved by another program.
        let warm = held.warm[1].unwrap()[40];
        for (got, want) in [(at(0), 87.960_581), (at(1), 72.307_110), (warm, 3.974_721)] {
            assert!((got - want).abs() < 1e-5, "{got} {want}");
        }
        assert!((at(2) - 100.0).abs() < 1e-9 && (at(3) - 100.0).abs() < 1e-9);
        assert!(held.heat[1].iter().flatten().all(|v| *v == 0.0));
    }

    /// What acts at a time comes out late and spread, and none of it is lost over the day.
    #[test]
    fn a_heavy_floor_gives_the_sun_back_later() {
        let floor = Body {
            m2: 20.0,
            layers: vec![
                Layer::of(200.0, 2.0, 2400.0, 880.0),
                // Nothing goes on below it.
                Layer::bare(1e6),
            ],
            near: side(0),
            far: None,
        };
        let light = Body {
            m2: 60.0,
            layers: vec![Layer::bare(1e6)],
            near: side(0),
            far: None,
        };
        let net = Net {
            rooms: vec![cooled(0.0)],
            bodies: vec![floor, light],
            draughts: Vec::new(),
        };
        let mut sun = even(0.0);
        sun[48..56].fill(400.0);
        let on = |b: usize| {
            [Drive {
                source: 0,
                at: At::Near(b),
                line: 0,
                times: 1.0,
            }]
        };
        let sum = |l: &Line| l.iter().sum::<f64>();
        let most = |l: &Line| l.iter().copied().fold(0.0, f64::max);
        let heavy = net.day(&[sun], &on(0), 1).unwrap().heat[0][0];
        let quick = net.day(&[sun], &on(1), 1).unwrap().heat[0][0];
        assert!((sum(&heavy) - 20.0 * sum(&sun)).abs() / (20.0 * sum(&sun)) < 1e-3);
        assert!((sum(&quick) - 60.0 * sum(&sun)).abs() / (60.0 * sum(&sun)) < 1e-3);
        // Of the light one most of it is there at once; of the heavy one a third is.
        assert!(most(&quick) > 0.6 * 60.0 * 400.0, "{}", most(&quick));
        assert!(most(&heavy) < 0.6 * 20.0 * 400.0, "{}", most(&heavy));
        assert!(heavy[80] > 0.05 * 20.0 * 400.0, "{}", heavy[80]);
    }

    /// The air of one room goes into another and takes its warmth along; a room kept warmer than
    /// the house takes less.
    #[test]
    fn draughts_carry_and_a_warmer_room_takes_less() {
        let shell = |room: usize| Body {
            m2: 40.0,
            layers: wall(0.5),
            near: side(room),
            far: None,
        };
        let mut net = Net {
            rooms: vec![cooled(0.0), FREE],
            bodies: vec![shell(0), shell(1)],
            draughts: Vec::new(),
        };
        let out = |b: usize| Drive {
            source: 0,
            at: At::Beyond(b),
            line: 0,
            times: 1.0,
        };
        let warm = |net: &Net| {
            let held = net.day(&[even(10.0)], &[out(0), out(1)], 1).unwrap();
            (held.warm[1].unwrap()[0], held.heat[0][0][0])
        };
        let (alone, heat) = warm(&net);
        assert!((alone - 10.0).abs() < 1e-9, "{alone}");
        // Air of the cool room goes through the other one and does not come back.
        net.draughts = vec![Draught {
            from: 0,
            into: 1,
            w_k: 20.0,
        }];
        let (cooler, same) = warm(&net);
        // Its one face has no other to shine to: it gives its heat to the air alone.
        let shell = 40.0 / (1.0 / 0.5 - 0.13 + 1.0 / 2.7);
        let between = 10.0 * shell / (shell + 20.0);
        assert!(
            (cooler - between).abs() < 1e-9 && (same - heat).abs() < 1e-9,
            "{cooler}"
        );
        // It does come back: the cool room gets the heat of the other one.
        net.draughts.push(Draught {
            from: 1,
            into: 0,
            w_k: 20.0,
        });
        let (both, more) = warm(&net);
        assert!(
            (more - heat - 20.0 * both).abs() < 1e-6,
            "{more} {heat} {both}"
        );
        let kept = Drive {
            source: 1,
            at: At::Kept(0),
            line: 1,
            times: 2.0,
        };
        let held = net
            .day(&[even(10.0), even(1.0)], &[out(0), out(1), kept], 2)
            .unwrap();
        assert!(held.heat[0][1][0] < -30.0, "{}", held.heat[0][1][0]);
    }

    #[test]
    fn a_line_is_the_sum_of_its_swings() {
        let circle = Circle::new();
        let line: Line = std::array::from_fn(|j| {
            if (30..70).contains(&j) {
                300.0 + j as f64
            } else {
                0.0
            }
        });
        let back = circle.line(&circle.swings(&line));
        for (a, b) in line.iter().zip(back) {
            assert!((a - b).abs() < 1e-9);
        }
    }
}
