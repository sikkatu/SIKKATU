// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the slabs of a floor, of a flat roof and a raft must take (PR 5.2), and how much a net
//! of bars does.
//!
//! The analysis gives moments in the middles of the rectangles a slab is cut into and at the
//! faces of what holds it. Bars lie along X and along Y of the plan, so what they must take is
//! the bending moment of their own way with the twisting one added to it, at the bottom and at
//! the top (Wood and Armer): then no moment in any direction between the two is larger than
//! the two nets carry together.
//!
//! A slab is looked at in strips along its bars. A crack opens over several bars, and where one
//! place asks for more than its share its neighbours help: so what is asked is the mean across
//! the bars, over a few thicknesses of the slab and no more than a metre.
//!
//! A slab bends before it falls, and what the bars over a beam cannot take goes to those in the
//! middle of the span, and back. How much of its loads a slab carries in the end is told by the
//! static theorem of plasticity: the moments of the analysis are in balance with the loads, a
//! straight line added to them along a strip between two supports changes nothing in that, and
//! where such lines can be found that no place is asked for more than its bars have, the slab
//! stands ([`Strip::carries`]). Over a beam the lines of both spans are as high; at an edge a
//! line cannot bend the beam more than the loads do; at an opening it is nought.

use sikkatu_model::results::SlabForces;
use sikkatu_model::Real;
use sikkatu_norms::ends::Ends;

use crate::plan::{End, Plan, SAME};

/// The bottom and the top of a slab, as places in the pairs of this module.
pub const BOTTOM: usize = 0;
pub const TOP: usize = 1;

/// What the bars of a face must take where the bending moment along them is between two numbers,
/// above zero where it pulls the bottom, and the twisting one is as large as `twist`.
pub fn asked([least, most]: [f64; 2], twist: f64, face: usize) -> f64 {
    twist + if face == TOP { -least } else { most }
}

/// What the bars of one face along one way must take, N·mm by the millimetre of the width.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Take {
    /// For strength: under all the loads, and under what acts long.
    pub strength: [f64; 2],
    /// The combinations that make them so large.
    pub by: [usize; 2],
    /// Without factors: what acts long, and all.
    pub service: [f64; 2],
    /// All the loads there are, without factors.
    pub plain: f64,
}

impl Take {
    /// Of the rows of the bending moment `m` and of the twisting one `t`, above zero where they
    /// pull the bottom.
    fn of(ends: &Ends, m: &[f64], t: &[f64], face: usize) -> Take {
        let pulls = |(most, least): (f64, f64), twist: (f64, f64)| -> f64 {
            asked([least, most], twist.0.abs().max(twist.1.abs()), face)
        };
        let under = |f: &Vec<f64>| -> f64 {
            let f = std::slice::from_ref(f);
            pulls(ends.under(f, m), ends.under(f, t))
        };
        let mut out = Take {
            strength: [f64::NEG_INFINITY; 2],
            ..Take::default()
        };
        for (k, f) in ends.strength.iter().enumerate() {
            let (v, long) = (under(f), usize::from(ends.strength_long[k]));
            if v > out.strength[long] {
                (out.strength[long], out.by[long]) = (v, ends.strength_at[k]);
            }
        }
        for v in &mut out.strength {
            *v = if v.is_finite() { *v } else { 0.0 };
        }
        let largest = |of: &[Vec<f64>]| of.iter().map(under).reduce(f64::max).unwrap_or(0.0);
        out.service = [largest(&ends.long), largest(&ends.full)];
        out.plain = pulls(ends.plain(m), ends.plain(t));
        out
    }

    /// Of two places the larger of each.
    fn or(self, o: &Take) -> Take {
        let mut out = self;
        for k in 0..2 {
            if o.strength[k] > out.strength[k] {
                (out.strength[k], out.by[k]) = (o.strength[k], o.by[k]);
            }
            out.service[k] = out.service[k].max(o.service[k]);
        }
        out.plain = out.plain.max(o.plain);
        out
    }
}

/// A place of a strip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    /// Along the bars, from the origin of the project, mm.
    pub at: f64,
    /// Half of the way to the next places: what this one stands for.
    pub from: f64,
    pub to: f64,
    /// At the bottom and at the top; the means across the bars once the strips are whole.
    pub take: [Take; 2],
    /// Across the bars, what the mean for strength is taken over, mm.
    pub over: [f64; 2],
}

/// Rectangles of a slab one after another along its bars, from beam to beam, to an edge or to
/// an opening.
#[derive(Clone, Debug, PartialEq)]
pub struct Strip {
    /// Its middle across the bars, and its width, mm.
    pub across: f64,
    pub width: f64,
    pub places: Vec<Place>,
    pub ends: [End; 2],
}

/// The strips of a slab along X or along Y.
#[derive(Clone, Debug, PartialEq)]
pub struct Way {
    pub along_x: bool,
    pub strips: Vec<Strip>,
}

/// The strips of a slab along both ways: `[along X, along Y]`. What is asked is the mean over
/// the first of `wide` across the bars, and what a slab carries in the end over the second.
pub fn ways(s: &SlabForces, ends: &Ends, wide: [f64; 2], plan: &Plan) -> [Way; 2] {
    let column =
        |rows: &[Vec<Real>], k: usize| -> Vec<f64> { rows.iter().map(|r| r[k].0 * 1e3).collect() };
    // Every place: the rectangle it is in, where, and what bars along X and along Y must take.
    struct At {
        cell: [u32; 2],
        at: [f64; 2],
        take: [[Take; 2]; 2],
    }
    let takes = |x: &[f64], y: &[f64], xy: &[f64]| {
        [x, y].map(|m| [BOTTOM, TOP].map(|face| Take::of(ends, m, xy, face)))
    };
    let mut all: Vec<At> = Vec::new();
    let middle = |lines: &[Real], i: u32| (lines[i as usize].0 + lines[i as usize + 1].0) / 2.0;
    for (k, c) in s.cells.iter().enumerate() {
        if s.over.binary_search(&(k as u32)).is_ok() {
            continue;
        }
        all.push(At {
            cell: *c,
            at: [middle(&s.x_mm, c[0]), middle(&s.y_mm, c[1])],
            take: takes(&column(&s.x, k), &column(&s.y, k), &column(&s.xy, k)),
        });
    }
    for (k, q) in s.faces.at.iter().enumerate() {
        let at = [q[0].0, q[1].0];
        let inside = |lines: &[Real], i: u32, v: f64| {
            lines[i as usize].0 <= v && v <= lines[i as usize + 1].0
        };
        let cell = s
            .cells
            .iter()
            .find(|c| inside(&s.x_mm, c[0], at[0]) && inside(&s.y_mm, c[1], at[1]));
        let Some(cell) = cell else { continue };
        let f = &s.faces;
        all.push(At {
            cell: *cell,
            at,
            take: takes(&column(&f.x, k), &column(&f.y, k), &column(&f.xy, k)),
        });
    }
    [0usize, 1].map(|way| {
        let (along, across) = (way, 1 - way);
        let lines = [&s.x_mm, &s.y_mm];
        let mut cells: Vec<[u32; 2]> = s.cells.iter().map(|c| [c[across], c[along]]).collect();
        cells.sort_unstable();
        let mut strips: Vec<Strip> = Vec::new();
        let mut i = 0;
        while i < cells.len() {
            // As many rectangles as follow one another.
            let mut j = i;
            while j + 1 < cells.len() && cells[j + 1] == [cells[j][0], cells[j][1] + 1] {
                j += 1;
            }
            let (row, first, last) = (cells[i][0], cells[i][1], cells[j][1]);
            i = j + 1;
            let at = middle(lines[across], row);
            let edges = [
                lines[along][first as usize].0,
                lines[along][last as usize + 1].0,
            ];
            let mut parts = vec![edges[0]];
            parts.extend(plan.beams(way == 0, at, edges[0], edges[1]));
            parts.push(edges[1]);
            for part in parts.windows(2) {
                let mine = |a: &&At| {
                    let v = a.at[along];
                    a.cell[across] == row && part[0] <= v && v <= part[1]
                };
                let mut sorted: Vec<&At> = all.iter().filter(mine).collect();
                sorted.sort_by(|a, b| a.at[along].total_cmp(&b.at[along]));
                let mut places: Vec<Place> = Vec::new();
                for a in sorted {
                    let (at, take) = (a.at[along], a.take[way]);
                    match places.last_mut().filter(|p| at - p.at <= SAME) {
                        Some(p) => p.take = [0, 1].map(|f| p.take[f].or(&take[f])),
                        None => places.push(Place {
                            at,
                            from: part[0],
                            to: part[1],
                            take,
                            over: [0.0; 2],
                        }),
                    }
                }
                for k in 1..places.len() {
                    let between = (places[k - 1].at + places[k].at) / 2.0;
                    (places[k - 1].to, places[k].from) = (between, between);
                }
                if places.is_empty() {
                    continue;
                }
                let end = |k: usize| plan.end(way == 0, at, part[k], k == 1);
                strips.push(Strip {
                    across: at,
                    width: lines[across][row as usize + 1].0 - lines[across][row as usize].0,
                    ends: [end(0), end(1)],
                    places,
                });
            }
        }
        let mut way = Way {
            along_x: way == 0,
            strips,
        };
        way.level(wide);
        way
    })
}

impl Take {
    /// Between two places, `part` of the way from this one to the other.
    fn towards(&self, o: &Take, part: f64) -> Take {
        let of = |a: f64, b: f64| a + (b - a) * part;
        let both = |a: [f64; 2], b: [f64; 2]| [of(a[0], b[0]), of(a[1], b[1])];
        Take {
            strength: both(self.strength, o.strength),
            by: if part < 0.5 { self.by } else { o.by },
            service: both(self.service, o.service),
            plain: of(self.plain, o.plain),
        }
    }
}

impl Strip {
    /// What it is asked for at `at`: between two of its places as much as on the way from one
    /// to the other, and none where it does not go.
    fn asked(&self, at: f64) -> Option<[Take; 2]> {
        let (first, last) = (self.places.first()?, self.places.last()?);
        if at < first.from - SAME || at > last.to + SAME {
            return None;
        }
        let k = self.places.partition_point(|p| p.at < at);
        if k == 0 {
            return Some(first.take);
        }
        let Some(b) = self.places.get(k) else {
            return Some(last.take);
        };
        let a = &self.places[k - 1];
        let part = (at - a.at) / (b.at - a.at);
        Some([0, 1].map(|f| a.take[f].towards(&b.take[f], part)))
    }
}

impl Way {
    /// What the strip `s` and those that follow it to both sides without a break are asked for
    /// at `at`, each with its strip.
    fn beside(&self, s: usize, at: f64) -> Vec<(&Strip, [Take; 2])> {
        let mut all: Vec<(&Strip, [Take; 2])> = self
            .strips
            .iter()
            .filter_map(|o| Some((o, o.asked(at)?)))
            .collect();
        all.sort_by(|a, b| a.0.across.total_cmp(&b.0.across));
        let breaks = |w: &[(&Strip, [Take; 2])]| {
            let apart = w[1].0.across - w[0].0.across;
            apart > (w[0].0.width + w[1].0.width) / 2.0 + SAME
        };
        let here = self.strips[s].across;
        let mine = all.partition_point(|a| a.0.across < here - SAME);
        let low = (0..mine)
            .rev()
            .find(|i| breaks(&all[*i..*i + 2]))
            .map_or(0, |i| i + 1);
        let up = (mine..all.len() - 1).find(|i| breaks(&all[*i..*i + 2]));
        all.truncate(up.unwrap_or(all.len() - 1) + 1);
        all.split_off(low)
    }

    /// Makes what every place is asked for the mean across the bars round it, as wide at the
    /// edges of the slab as elsewhere: for strength over the first of `wide`, for what the slab
    /// carries in the end over the second.
    fn level(&mut self, wide: [f64; 2]) {
        let mut out = Vec::new();
        for (s, strip) in self.strips.iter().enumerate() {
            let of = |p: &Place| {
                let all = self.beside(s, p.at);
                let (first, last) = (all[0].0, all[all.len() - 1].0);
                let from = first.across - first.width / 2.0;
                let to = last.across + last.width / 2.0;
                // The part of the strips that lies so far to both sides of this place, and how much
                // of each of them that is.
                let within = |wide: f64| -> ([f64; 2], Vec<(f64, [Take; 2])>) {
                    let half = wide.min(to - from) / 2.0;
                    let middle = strip.across.clamp(from + half, to - half);
                    let part = [middle - half, middle + half];
                    let of = |(o, take): &(&Strip, [Take; 2])| {
                        let low = part[0].max(o.across - o.width / 2.0);
                        let high = part[1].min(o.across + o.width / 2.0);
                        (high - low > SAME).then_some((high - low, *take))
                    };
                    (part, all.iter().filter_map(of).collect())
                };
                let ((over, round), (_, whole)) = (within(wide[0]), within(wide[1]));
                let mean = |of: &[(f64, [Take; 2])], value: &dyn Fn(&Take) -> f64, face: usize| {
                    let width: f64 = of.iter().map(|a| a.0).sum();
                    let sum: f64 = of.iter().map(|a| a.0 * value(&a.1[face])).sum();
                    sum / width
                };
                let take = [0, 1].map(|f| Take {
                    strength: [0, 1].map(|k| mean(&round, &|t| t.strength[k], f)),
                    service: [0, 1].map(|k| mean(&round, &|t| t.service[k], f)),
                    plain: mean(&whole, &|t| t.plain, f),
                    by: p.take[f].by,
                });
                Place { take, over, ..*p }
            };
            out.push(strip.places.iter().map(of).collect::<Vec<_>>());
        }
        for (s, places) in self.strips.iter_mut().zip(out) {
            s.places = places;
        }
    }
}

/// What a face of a slab takes with its bars, N·mm by the millimetre.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Able {
    /// For strength: under all the loads, and under what acts long.
    pub strength: [f64; 2],
    /// The moments that open a crack as wide as the code allows: what acts long, and all.
    pub crack: [f64; 2],
}

impl Able {
    /// How much of the strength is used, and of the width of a crack.
    pub fn used(&self, t: &Take) -> [f64; 2] {
        let of = |asked: &[f64; 2], able: &[f64; 2]| {
            let each = asked.iter().zip(able).map(|(m, c)| m.max(0.0) / c);
            each.fold(0.0, f64::max)
        };
        [of(&t.strength, &self.strength), of(&t.service, &self.crack)]
    }
}

/// The least and the largest that something may be.
pub type Within = [f64; 2];

/// Anything.
pub const ANY: Within = [f64::NEG_INFINITY, f64::INFINITY];

/// How high the line added to the moments of a strip may be at a place, `part` of the way from
/// the first end of the strip to the other.
struct Bound {
    part: f64,
    height: Within,
}

/// How high a line may be at its two ends when it goes through all of `bounds` and has ends
/// within `ends`; none when there is no such line.
fn line(bounds: &[Bound], ends: [Within; 2]) -> Option<[Within; 2]> {
    let [mut first, last] = ends;
    // At its second end the line is at `(height − (1 − part)·first)/part`: under the least of
    // these and over the largest, whatever its first end.
    let slope = |b: &Bound| (1.0 - b.part) / b.part;
    let through = |b: &Bound, k: usize, first: f64| (b.height[k] / b.part) - slope(b) * first;
    let own = [Bound {
        part: 1.0,
        height: last,
    }];
    let all = || bounds.iter().chain(&own);
    for low in all().filter(|b| b.height[0].is_finite()) {
        for high in all().filter(|b| b.height[1].is_finite()) {
            // through(low, 0) ≤ through(high, 1)
            let turns = slope(low) - slope(high);
            let short = low.height[0] / low.part - high.height[1] / high.part;
            if turns.abs() < 1e-12 {
                if short > 1e-6 {
                    return None;
                }
            } else if turns > 0.0 {
                first[0] = first[0].max(short / turns);
            } else {
                first[1] = first[1].min(short / turns);
            }
        }
    }
    if first[0] > first[1] + 1e-6 {
        return None;
    }
    // Both fall as the first end rises.
    let end = |k: usize, first: f64| -> f64 {
        let of = all().map(|b| (b, through(b, k, first)));
        let of = of.filter(|(b, _)| b.height[k].is_finite()).map(|v| v.1);
        match k {
            0 => of.fold(f64::NEG_INFINITY, f64::max),
            _ => of.fold(f64::INFINITY, f64::min),
        }
    };
    Some([first, [end(0, first[1]), end(1, first[0])]])
}

impl Strip {
    /// How long it is between its ends.
    fn long(&self) -> f64 {
        let ends = (self.places.first(), self.places.last());
        ends.0.zip(ends.1).map_or(0.0, |(a, b)| b.to - a.from)
    }

    /// How high the line may be at each of its places when the loads are there so many times and
    /// its bars take `able`, the bottom and the top, N·mm by the millimetre.
    fn bounds(&self, able: &[[f64; 2]], times: f64) -> Vec<Bound> {
        let Some(from) = self.places.first().map(|p| p.from) else {
            return Vec::new();
        };
        let part = |p: &Place| ((p.at - from) / self.long()).clamp(1e-9, 1.0);
        let one = |(p, able): (&Place, &[f64; 2])| Bound {
            part: part(p),
            height: [
                times * p.take[TOP].plain - able[TOP],
                able[BOTTOM] - times * p.take[BOTTOM].plain,
            ],
        };
        let mut out: Vec<Bound> = self.places.iter().zip(able).map(one).collect();
        let near = [self.places.first(), self.places.last()];
        for (end, near) in self.ends.iter().zip(near) {
            // It takes away from the moment at the edge, and no more than all of it.
            if let (End::Stops, Some(p)) = (end, near) {
                let most = -times * p.take[BOTTOM].plain.min(0.0);
                out.push(Bound {
                    part: part(p),
                    height: [0.0, most],
                });
            }
        }
        out
    }

    /// How high the line may be at its ends where the strip itself says so: at an opening it is
    /// nought and turns only as far as the bars of the edge bear, `turns`, N by the millimetre.
    /// `beyond` says the same of the spans over the beams at both ends.
    fn ends(&self, beyond: [Within; 2], turns: f64) -> [Within; 2] {
        let own = [0usize, 1].map(|k| match self.ends[k] {
            End::Goes => beyond[k],
            End::Stops => ANY,
            End::Hangs | End::Well | End::Bare => [0.0; 2],
        });
        [0usize, 1].map(|k| {
            let far = match self.ends[1 - k] {
                End::Bare => 0.0,
                End::Well => turns * self.long(),
                _ => f64::INFINITY,
            };
            [own[k][0].max(-far), own[k][1].min(far)]
        })
    }

    /// How high the line may be at the end `k` of the strip when the loads are there once; none
    /// when the strip does not carry them.
    pub fn reaches(
        &self,
        able: &[[f64; 2]],
        beyond: [Within; 2],
        turns: f64,
        k: usize,
    ) -> Option<Within> {
        let ends = self.ends(beyond, turns);
        line(&self.bounds(able, 1.0), ends).map(|e| e[k])
    }

    /// Whether the strip carries all the loads so many times.
    pub fn stands(&self, able: &[[f64; 2]], beyond: [Within; 2], turns: f64, times: f64) -> bool {
        line(&self.bounds(able, times), self.ends(beyond, turns)).is_some()
    }

    /// How many times all the loads the strip carries when its bars take `able` at each of its
    /// places, the bottom and the top: with the best line added to its moments.
    pub fn carries(&self, able: &[[f64; 2]], beyond: [Within; 2], turns: f64) -> f64 {
        let stands = |times: f64| self.stands(able, beyond, turns, times);
        // What it carries with nothing on it, it carries: between that and too much.
        let (mut a, mut b) = (0.0, MOST);
        if stands(b) {
            return b;
        }
        for _ in 0..40 {
            let m = (a + b) / 2.0;
            if stands(m) {
                a = m;
            } else {
                b = m;
            }
        }
        a
    }
}

/// More times its loads than this are as good as this many.
const MOST: f64 = 10.0;

#[cfg(test)]
mod tests {
    use super::*;

    /// Whatever the way across it a slab is cut, its two nets take the moment there when each
    /// takes its own and the twisting one (Wood, Armer).
    #[test]
    fn wood_armer() {
        let all = [-9.0, -4.0, 0.0, 3.0, 11.0];
        for k in 0..all.len() * all.len() * all.len() {
            let n = all.len();
            let [x, y, t] = [k % n, k / n % n, k / n / n].map(|i| all[i]);
            let of = |m: f64, face: usize| asked([m, m], f64::abs(t), face).max(0.0);
            for i in 0..180 {
                let (s, c) = libm::sincos(f64::from(i).to_radians());
                let bends = x * c * c + y * s * s + 2.0 * t * s * c;
                let bottom = of(x, BOTTOM) * c * c + of(y, BOTTOM) * s * s;
                let top = of(x, TOP) * c * c + of(y, TOP) * s * s;
                assert!(
                    -top - 1e-9 <= bends && bends <= bottom + 1e-9,
                    "{x} {y} {t} at {i}"
                );
            }
        }
    }

    /// A strip `LONG` under an even load that bends it by `ends` at its ends, N·mm by the
    /// millimetre, above zero where the bottom is pulled.
    const LONG: f64 = 4000.0;

    fn strip(load: f64, ends: [f64; 2], kinds: [End; 2]) -> Strip {
        const N: usize = 400;
        let at = |i: usize| LONG * i as f64 / N as f64;
        let place = |i: usize| {
            let x = at(i);
            let m = load * x * (LONG - x) / 2.0 + ends[0] + (ends[1] - ends[0]) * x / LONG;
            let of = |plain: f64| Take {
                plain,
                ..Take::default()
            };
            Place {
                at: x,
                from: x,
                to: x,
                take: [of(m), of(-m)],
                over: [0.0; 2],
            }
        };
        Strip {
            across: 0.0,
            width: 300.0,
            places: (0..=N).map(place).collect(),
            ends: kinds,
        }
    }

    fn near(got: f64, want: f64) {
        assert!((got / want - 1.0).abs() < 2e-3, "{got}, not {want}");
    }

    /// Against what the theory of plastic hinges gives a strip whose bars take 10 kN·m by the
    /// metre at both faces: between two more spans, at an edge, over an overhang and at an
    /// opening.
    #[test]
    fn a_strip_falls_as_by_hand() {
        let (q, c) = (0.008, 10e3);
        let whole = q * LONG * LONG;
        let clamped = [-whole / 12.0; 2];
        let both = [[c, c]; 401];
        // Three hinges: 16·C/(q·L²), however the moments of the analysis lie.
        let of =
            |ends: [f64; 2], kinds: [End; 2]| strip(q, ends, kinds).carries(&both, [ANY; 2], 0.0);
        near(of(clamped, [End::Goes; 2]), 16.0 * c / whole);
        near(of([-3e3, -9e3], [End::Goes; 2]), 16.0 * c / whole);
        // At an edge the beam takes no more than the loads bend it: with nothing there one hinge
        // fewer, 11.66·C/(q·L²).
        near(of([0.0, -9e3], [End::Stops, End::Goes]), 11.657 * c / whole);
        // Both ends free to turn: 8·C/(q·L²).
        near(of([0.0; 2], [End::Stops; 2]), 8.0 * c / whole);
        // An overhang keeps its moment, and so does an edge without a beam: nothing can help the
        // weakest place.
        near(of([-9e3, -9e3], [End::Hangs; 2]), c / 9e3);
        near(of([-9e3, -7e3], [End::Bare, End::Goes]), c / 9e3);
        // At an opening the bars of its edge bear a little: a line that turns so much.
        let slack = strip(q, [0.0, -4e3], [End::Well, End::Goes]);
        let stiff = |turns: f64| slack.carries(&both, [ANY; 2], turns);
        assert!(stiff(0.0) < stiff(1.0) && stiff(1.0) < stiff(2.0));
        near(stiff(1e9), 11.657 * c / whole);
        // With weaker bars at the top less, and nothing without any.
        let of =
            |able: [f64; 2]| strip(q, clamped, [End::Goes; 2]).carries(&[able; 401], [ANY; 2], 0.0);
        near(of([c, c / 2.0]), 12.0 * c / whole);
        assert!(of([0.0, 0.0]) < 1e-9);
        // What the span beyond a beam lets be there: with no more than the moments of the
        // analysis over both beams, 12·C/(q·L²), and between the two in between.
        let of = |more: f64| {
            let beyond = [[-more, more]; 2];
            strip(q, clamped, [End::Goes; 2]).carries(&both, beyond, 0.0)
        };
        near(of(0.0), 12.0 * c / whole);
        assert!(of(0.0) < of(1e3) && of(1e3) < of(5e3));
        near(of(1e6), 16.0 * c / whole);
    }

    /// Two spans over a beam share the height of the line over it: how high it may be there for
    /// the one is what the other counts on.
    #[test]
    fn spans_help_each_other() {
        let (q, c) = (0.008, 12e3);
        let whole = q * LONG * LONG;
        // The analysis of two equal spans: an eighth over the beam.
        let over = whole / 8.0;
        let left = strip(q, [0.0, -over], [End::Stops, End::Goes]);
        let right = strip(q, [-over, 0.0], [End::Goes, End::Stops]);
        let both = [[c, c]; 401];
        // The line has to rise where the moment over the beam is more than its bars take, and
        // rises until the span takes no more: it takes `under` when the end of the span far from
        // the beam bears with the root of `2·q·under`.
        let highest = |under: f64| over - (q * LONG / 2.0 - f64::sqrt(2.0 * q * under)) * LONG;
        let lets = right.reaches(&both, [ANY; 2], 0.0, 0).unwrap();
        near(lets[0], over - c);
        near(lets[1], highest(c));
        near(left.carries(&both, [ANY, lets], 0.0), 11.657 * c / whole);
        // A neighbour with less at its bottom lets it rise less.
        let less = 0.9 * c;
        let lets = right.reaches(&[[less, c]; 401], [ANY; 2], 0.0, 0).unwrap();
        near(lets[1], highest(less));
        near(
            left.carries(&both, [ANY, lets], 0.0),
            (c + highest(less)) / over,
        );
        // One that falls says nothing.
        assert_eq!(right.reaches(&[[c / 2.0, c]; 401], [ANY; 2], 0.0, 0), None);
    }

    /// Strips side by side share what one of them is asked for, as wide at an edge of the slab as
    /// in its middle, and not over an opening.
    #[test]
    fn neighbours_share() {
        let one = |k: usize, asks: f64| {
            let mut s = strip(0.0, [asks; 2], [End::Goes; 2]);
            s.across = 150.0 + 300.0 * k as f64;
            for p in &mut s.places {
                p.take[BOTTOM].strength = [asks; 2];
            }
            s
        };
        let mut way = Way {
            along_x: true,
            strips: (0..8)
                .map(|k| one(k, if k == 0 || k == 5 { 9.0 } else { 0.0 }))
                .collect(),
        };
        // An opening between the fourth and the fifth.
        way.strips.remove(3);
        way.level([900.0, 900.0]);
        let of = |k: usize| {
            let p = &way.strips[k].places[7];
            (p.take[BOTTOM].strength[0], p.over)
        };
        assert_eq!(of(0), (3.0, [0.0, 900.0]));
        assert_eq!(of(2), (3.0, [0.0, 900.0]));
        assert_eq!(of(3), (3.0, [1200.0, 2100.0]));
        assert_eq!(of(4), (3.0, [1200.0, 2100.0]));
        assert_eq!(of(6), (3.0, [1500.0, 2400.0]));
    }
}
