// SPDX-License-Identifier: AGPL-3.0-or-later
//! What lies on the rafters where the plane of a section goes through it: the covering from one
//! edge of the roof to the other over every slope between them, the battens under it, and the
//! boards along the slopes that end at a gable.

use sikkatu_model::rafters::{batten_places, Member, Part, PartKind, Way};
use sikkatu_model::roof::{slopes_of, Slope};

use super::cuts::Section;
use super::house::{side, House};
use super::plan::holds;
use crate::paper::{Ink, Paper, P2};

/// A slope that rises less than this along the paper goes across it.
const LEVEL: f64 = 0.005;

/// A slope with the rafters that lie on it.
struct Laid {
    slope: Slope,
    /// Their lower ends and their upper ones by the way it rises along the paper, from the lowest
    /// one to the highest one.
    ends: Option<P2>,
    /// How high the upper sides of the rafters are over it.
    over: Option<f64>,
}

/// The same, the paper along the axis `k` of the plan.
fn laid(h: &House, slope: Slope, k: usize) -> Laid {
    let own = |p: PartKind| matches!(p, PartKind::Rafter | PartKind::Jack | PartKind::Edge);
    let ring: Vec<P2> = slope.ring().iter().map(|q| [q[0], q[1]]).collect();
    let mid = |m: &Member| [0, 1, 2].map(|c| (m.a[c] + m.b[c]) as f64 / 2.0);
    let on = |m: &Member| holds(&ring, [mid(m)[0], mid(m)[1]]);
    let members: Vec<(&Member, &Part)> =
        h.members().filter(|(m, q)| own(q.kind) && on(m)).collect();
    let over = members.iter().map(|(m, q)| {
        let [x, y, z] = mid(m);
        z + q.made.h_mm * Way::of(m).steep() - slope.z(x, y)
    });
    let over = over.sum::<f64>() / members.len() as f64;
    let up = slope.rise[k].signum();
    let ends = members.iter().fold(None, |all: Option<P2>, (m, _)| {
        let [a, b] = [m.a, m.b].map(|q| q[k] as f64 * up);
        let [lo, hi] = all.unwrap_or([a, b]);
        Some([lo.min(a), hi.max(b)])
    });
    Laid {
        over: (!members.is_empty()).then_some(over),
        slope,
        ends,
    }
}

impl Section<'_, '_> {
    /// The covering, the battens and the boards by a gable.
    pub fn covering(&mut self, p: &mut Paper) {
        let part = |k: PartKind| self.h.f.parts.iter().find(|q| q.kind == k);
        let Some(batten) = part(PartKind::Batten) else {
            return;
        };
        let (broad, high) = (batten.made.b_mm, batten.made.h_mm);
        // Along the paper, and across it.
        let (k, n) = if self.c.along_x { (0, 1) } else { (1, 0) };
        let at = self.c.at;
        let edge = self.c.roof(self.h);
        let all: Vec<Laid> = slopes_of(self.h.roof)
            .into_iter()
            .map(|s| laid(self.h, s, k))
            .collect();
        // A slope with no rafter of its own is as high over the roof as the others.
        let flat = all.iter().filter_map(|l| Some(l.over? / l.slope.long()));
        let (count, sum) = flat.fold((0.0, 0.0), |(n, s), v| (n + 1.0, s + v));
        for l in all.iter().filter(|_| count > 0.0) {
            let (s, steep) = (&l.slope, l.slope.long());
            let ring = s.ring();
            let across = ring.iter().enumerate().filter_map(|(i, a)| {
                let b = ring[(i + 1) % ring.len()];
                let through = (a[n] > at) != (b[n] > at);
                through.then(|| a[k] + (b[k] - a[k]) * (at - a[n]) / (b[n] - a[n]))
            });
            let mut across: Vec<f64> = across.collect();
            across.sort_by(f64::total_cmp);
            // The upper side of the rafters there.
            let top = |u: f64| {
                let q = if k == 0 { [u, at] } else { [at, u] };
                s.z(q[0], q[1]) + l.over.unwrap_or(sum / count * steep)
            };
            for c in across.chunks(2) {
                let &[lo, hi] = c else { continue };
                // Under one part of the roof with the section.
                if hi - lo < 1.0 || hi < edge[0] + 1.0 || lo > edge[1] - 1.0 {
                    continue;
                }
                let on = |u: f64, z: f64| [u, top(u) + z * steep];
                if s.rise[k].abs() < LEVEL {
                    let ring = [on(lo, 0.0), on(hi, 0.0), on(hi, high), on(lo, high)];
                    p.path(&ring, true, "BATTEN", Ink::Seen);
                    // Along a gable.
                    for (x, out) in [(lo, -1.0), (hi, 1.0)] {
                        let ends = edge.iter().any(|e| (e - x).abs() < 1.0);
                        let Some(b) = part(PartKind::Barge).filter(|_| ends) else {
                            continue;
                        };
                        let [_, over] = on(x, high);
                        let (far, low) = (x + out * side(&b.made), over - b.made.h_mm);
                        let ring = [[x, low], [far, low], [far, over], [x, over]];
                        p.path(&ring, true, "TIMBER", Ink::Seen);
                    }
                } else if let Some([from, to]) = l.ends {
                    let up = s.rise[k].signum();
                    let step = self.h.f.batten_step_mm as f64;
                    for b in batten_places((to - from) * steep, step, broad) {
                        let [u, v] = [b, b + broad].map(|b| (from + b / steep) * up);
                        if u.min(v) < lo - 1.0 || u.max(v) > hi + 1.0 {
                            continue;
                        }
                        let ring = [on(u, 0.0), on(v, 0.0), on(v, high), on(u, high)];
                        p.path(&ring, true, "BATTEN", Ink::Seen);
                    }
                }
                for z in [high, high + 0.6 * p.scale] {
                    let (a, b) = (on(lo, z), on(hi, z));
                    p.line(a, b, "ROOF", Ink::Seen);
                    self.taken.line(a, b);
                }
            }
        }
    }
}
