// SPDX-License-Identifier: AGPL-3.0-or-later
//! The plates where hips, valleys and ridges of timber meet over a house that is no rectangle:
//! on both sides of each of them, from the plates of the next one out to beyond the bolts.

use super::*;
use crate::roof::star::{self, angle, plates, Begins, Meet, Who};

/// One of the members there, from the place they all come from.
struct Ray {
    who: Who,
    /// Its way in the plan, and the one to the left of that.
    way: P3,
    left: P3,
    /// Half of its thickness, and how high it is.
    half: f64,
    high: f64,
    /// The height of its axis over that place, and how that goes up from there.
    axis: f64,
    tan: f64,
}

impl Ray {
    fn steep(&self) -> f64 {
        (1.0 + self.tan * self.tan).sqrt()
    }

    /// So far out, seen from above, so high over its axis and so far to the left.
    fn at(&self, out: f64, up: f64, left: f64) -> P3 {
        let z = self.axis + out * self.tan + up;
        let p = add(scale(self.way, out), scale(self.left, left));
        [p[0], p[1], z]
    }

    /// Which plate of two goes on to the other member: that of the ridge, then those of the
    /// valley, of the hip and of the rafter.
    fn goes_before(&self, other: &Ray, valley: impl Fn(usize) -> bool) -> bool {
        let rank = |w: &Who| match w {
            Who::Ridge(..) => 0,
            Who::Leg(k, _) if valley(*k) => 1,
            Who::Leg(..) => 2,
            Who::Rafter(_) => 3,
        };
        rank(&self.who) <= rank(&other.who)
    }
}

/// Of one ray the plates to the left of it and to the right: where each begins, and up from what
/// height to which one, seen upright.
struct Sides {
    begins: [Begins; 2],
    from: [[f64; 2]; 2],
}

/// The plates of a fix along one ray: from how far under its axis to how far over it, upright, how
/// far out they go, and the bolts through them.
struct Along<'a> {
    low: f64,
    up: f64,
    end: f64,
    bolts: &'a Bolted,
    shelf: Option<Shelf>,
}

impl Details<'_> {
    /// What meets at a place, in the axes of a joint, against the clock.
    fn rays(&self, m: &Meet, axes: Axes) -> Option<Vec<Ray>> {
        let s = self.place.s;
        let net = self.place.net;
        let [u, v] = axes.x();
        let local = |w: [f64; 2]| [w[0] * u + w[1] * v, w[1] * u - w[0] * v, 0.0];
        let here = axes.local([m.at[0], m.at[1], 0.0]);
        let mut out = Vec::new();
        for (who, way) in &m.all {
            let mine = |c: &Cut| {
                let (Some(n), Some(q)) = (c.stick, c.piece) else {
                    return false;
                };
                let x = &net.sticks[n];
                let last = q.to + 1 == x.nodes.len();
                match who {
                    Who::Leg(k, upper) => {
                        let end = if *upper { last } else { q.from == 0 };
                        LEGS.contains(&c.kind) && x.on == *k && end
                    }
                    Who::Ridge(r, far) => {
                        let top = &s.ridges[*r];
                        let (end, at) = if *far {
                            (top.hi, x.at.last())
                        } else {
                            (top.lo, x.at.first())
                        };
                        let there = at.is_some_and(|at| (at - end).abs() < 1.0);
                        c.kind == PartKind::Ridge && x.on == *r && there
                    }
                    Who::Rafter(i) => n == *i && last,
                }
            };
            let cut = self.cuts.iter().position(mine)?;
            let c = &self.cuts[cut];
            let tan = s.faces[0].tan;
            let tan = match who {
                Who::Leg(_, true) => -along_hip(tan),
                Who::Leg(_, false) => along_hip(tan),
                Who::Ridge(..) => 0.0,
                Who::Rafter(_) => -tan,
            };
            let way = local(*way);
            // From the nearer one of its ends to that place.
            let ends = [c.member.a, c.member.b].map(|p| {
                let p = axes.local(p.map(|v| v as f64));
                let d = [p[0] - here[0], p[1] - here[1]];
                (d[0] * way[0] + d[1] * way[1], p[2])
            });
            let near = if ends[0].0.abs() < ends[1].0.abs() {
                ends[0]
            } else {
                ends[1]
            };
            let high = c.made.h_mm;
            let steep = (1.0 + tan * tan).sqrt();
            out.push(Ray {
                who: *who,
                way,
                left: [-way[1], way[0], 0.0],
                half: c.made.b_mm * f64::from(c.made.n) / 2.0,
                high,
                axis: near.1 - near.0 * tan + high / 2.0 * steep,
                tan,
            });
        }
        Some(out)
    }

    /// What of a joint is on one of its rays; the plates of a short hip are higher than those of
    /// the others.
    fn along<'b>(&self, r: &Ray, deep: f64, fix: &'b Fix) -> Option<Along<'b>> {
        let Fix::Bent {
            hip,
            high_mm,
            long_mm,
            shelf,
            ridge,
            short,
            ..
        } = fix
        else {
            return None;
        };
        // Over the axis of a member as high as they have to be under it too, where there is no
        // shelf; the shelf is right under the wood, or over it.
        let over = shelf.map_or(high_mm / 2.0, |s| high_mm - deep - s.t_mm);
        if let Who::Ridge(..) = r.who {
            let on = ridge.as_ref()?;
            let half = (on.bolts.rows_mm / 2.0 + steel_edge(on.bolts.d_mm)).max(over);
            let (mut low, mut up) = (-half, half);
            match on.shelf {
                Some(s) if s.on_hips => low = -r.high / 2.0 - s.t_mm,
                Some(s) => up = r.high / 2.0 + s.t_mm,
                None => {}
            }
            return Some(Along {
                low,
                up,
                end: on.long_mm,
                bolts: &on.bolts,
                shelf: on.shelf,
            });
        }
        let steep = r.steep();
        let is_short = matches!(r.who, Who::Leg(k, _) if star::short(self.place.s, k));
        let (low, up) = match (shelf, short.filter(|_| is_short)) {
            (_, Some(h)) => {
                let low = -r.high / 2.0 - h.shelf.t_mm;
                (low, low + h.high_mm)
            }
            (Some(s), _) if s.on_hips => (-over, r.high / 2.0 + s.t_mm),
            (Some(s), _) => (-r.high / 2.0 - s.t_mm, over),
            _ => (-over, over),
        };
        Some(Along {
            low: low * steep,
            up: up * steep,
            end: long_mm / steep,
            bolts: hip,
            shelf: *shelf,
        })
    }

    /// Where the plates on both sides of every ray begin, and the seams between them.
    fn sides(&self, j: &mut Joint3, rays: &[Ray], own: &[Along], t: f64) -> Vec<Sides> {
        let valley = |k: usize| self.place.s.creases[k].valley;
        let leg = rules().steel.foot.leg_mm;
        let none = Begins {
            inner: 0.0,
            skew: 0.0,
        };
        let mut out: Vec<Sides> = rays
            .iter()
            .map(|_| Sides {
                begins: [none; 2],
                from: [[0.0; 2]; 2],
            })
            .collect();
        for a in 0..rays.len() {
            let b = (a + 1) % rays.len();
            let (x, y) = (&rays[a], &rays[b]);
            let flat = |r: &Ray| [r.way[0], r.way[1]];
            let turn = angle(flat(x), flat(y));
            let on = x.goes_before(y, valley);
            let both = plates(turn, [x.half, y.half], t, on);
            // How high each of them is there.
            let high = |r: &Ray, o: &Along, b: &Begins| {
                let z = r.axis + b.inner * r.tan;
                [z + o.low, z + o.up]
            };
            let mut z = [high(x, &own[a], &both[0]), high(y, &own[b], &both[1])];
            // The one that goes on is as high there as the other one.
            let (first, second) = if on { (0, 1) } else { (1, 0) };
            z[first] = [z[first][0].min(z[second][0]), z[first][1].max(z[second][1])];
            (out[a].begins[0], out[a].from[0]) = (both[0], z[0]);
            (out[b].begins[1], out[b].from[1]) = (both[1], z[1]);
            // Up the corner between them, on the outer sides.
            let (r, side, b) = if on {
                (y, -1.0, both[1])
            } else {
                (x, 1.0, both[0])
            };
            let at = b.inner + b.skew;
            let p = r.at(at, 0.0, side * (r.half + t));
            let [low, up] = z[second];
            j.seam(leg, [p[0], p[1], low], [p[0], p[1], up]);
        }
        out
    }

    /// The plates, the bolts and the shelves of all that meets at a place, but for a hip that is
    /// too short for its own.
    fn hub(&self, j: &mut Joint3, m: &Meet, axes: Axes, fix: &Fix) -> Option<()> {
        let s = self.place.s;
        let Fix::Bent { t_mm: t, short, .. } = fix else {
            return None;
        };
        let rays = self.rays(m, axes)?;
        let here = axes.local([m.at[0], m.at[1], 0.0]);
        let at = [here[0], here[1], 0.0];
        let deep = rays.iter().filter(|r| match r.who {
            Who::Ridge(..) => false,
            Who::Leg(k, _) => !star::short(s, k),
            Who::Rafter(_) => true,
        });
        let deep = deep.map(|r| r.high / 2.0).fold(0.0, f64::max);
        let own: Option<Vec<Along>> = rays.iter().map(|r| self.along(r, deep, fix)).collect();
        let own = own?;
        let mut part = Joint3::new();
        let sides = self.sides(&mut part, &rays, &own, *t);
        for ((r, o), side) in rays.iter().zip(&own).zip(&sides) {
            let is_short = matches!(r.who, Who::Leg(k, _) if star::short(s, k));
            if let (true, Some(h)) = (is_short, short) {
                // Once: from its lower end.
                if let Who::Leg(k, false) = r.who {
                    self.short_hip(&mut part, r, k, side, h, *t, axes)?;
                }
                continue;
            }
            for (k, way) in [(0, 1.0), (1, -1.0)] {
                let (b, z) = (side.begins[k], side.from[k]);
                let begin = |z: f64| {
                    let p = r.at(b.inner, 0.0, way * r.half);
                    [p[0], p[1], z]
                };
                let end = |up: f64| r.at(o.end, up, way * r.half);
                let face = [begin(z[0]), end(o.low), end(o.up), begin(z[1])];
                let by = add(scale(r.left, way * t), scale(r.way, b.skew));
                part.thing(What::Bent, Some(*t), &face, [by[0], by[1], b.skew * r.tan]);
            }
            let steep = r.steep();
            for [x, z] in places(o.bolts) {
                let (out, up) = (x / steep, z * steep);
                let half = r.half + t;
                part.bolt(o.bolts.d_mm, r.at(out, up, half), r.at(out, up, -half));
            }
            let Some(h) = o.shelf else { continue };
            // Between the two plates, where both of them are, and beyond the cut of the wood.
            let from = side.begins.iter().map(|b| b.inner + b.skew.max(0.0));
            let from = from.fold(0.0, f64::max) + 5.0;
            let from = match r.who {
                Who::Leg(k, _) if m.star(s) => {
                    let leg = if s.creases[k].valley {
                        PartKind::Valley
                    } else {
                        PartKind::Hip
                    };
                    from.max(self.place.cut_at_star(leg) + 5.0)
                }
                _ => from,
            };
            let far = from + h.long_mm / steep;
            // Over the hips where the ridge hangs on them, and then under that; else the other way.
            let over = h.on_hips != matches!(r.who, Who::Ridge(..));
            let on = if over { 1.0 } else { -1.0 };
            self.on_shelf(&mut part, r, [from, far], on, h.t_mm);
        }
        // From that place to the middle of the joint.
        for p in part.things.iter_mut().flat_map(|t| &mut t.face) {
            *p = tenth(add(*p, at));
        }
        for p in part.pins.iter_mut().flat_map(|p| [&mut p.a, &mut p.b]) {
            *p = tenth(add(*p, at));
        }
        for p in part.seams.iter_mut().flat_map(|p| [&mut p.a, &mut p.b]) {
            *p = tenth(add(*p, at));
        }
        j.things.extend(part.things);
        j.pins.extend(part.pins);
        j.seams.extend(part.seams);
        Some(())
    }

    /// A shelf between the plates on the sides of a sloping member, from so far out to so far:
    /// right over it or right under it.
    fn on_shelf(&self, j: &mut Joint3, r: &Ray, [from, far]: [f64; 2], on: f64, t: f64) {
        let leg = rules().steel.foot.leg_mm;
        let steep = r.steep();
        let z = on * r.high / 2.0 * steep;
        let face = [
            r.at(from, z, r.half),
            r.at(far, z, r.half),
            r.at(far, z, -r.half),
            r.at(from, z, -r.half),
        ];
        let out = -r.tan / steep;
        let by = [r.way[0] * out, r.way[1] * out, 1.0 / steep];
        j.thing(What::Shelf, Some(t), &face, scale(by, on * t));
        for y in [r.half, -r.half] {
            j.seam(leg, r.at(from, z, y), r.at(far, z, y));
        }
    }

    /// The plates of a hip that go on from those at its lower end to those at the upper one.
    #[allow(clippy::too_many_arguments)]
    fn short_hip(
        &self,
        j: &mut Joint3,
        r: &Ray,
        k: usize,
        side: &Sides,
        h: &ShortHip,
        t: f64,
        axes: Axes,
    ) -> Option<()> {
        let c = &self.place.s.creases[k];
        let long = (c.to - c.from) * SQRT_2;
        let steep = r.steep();
        // What there is at its other end.
        let top = along_crease(c, c.to);
        let near = |m: &&Meet| (m.at[0] - top[0]).abs() + (m.at[1] - top[1]).abs() < 1.0;
        let all = star::meets(self.place.s, self.place.net);
        let other = all.iter().find(near)?;
        let rays = self.rays(other, axes)?;
        let i = rays.iter().position(|x| x.who == Who::Leg(k, true))?;
        let valley = |k: usize| self.place.s.creases[k].valley;
        let count = rays.len();
        let flat = |r: &Ray| [r.way[0], r.way[1]];
        let to = |a: usize, b: usize| {
            let turn = angle(flat(&rays[a]), flat(&rays[b]));
            let on = rays[a].goes_before(&rays[b], valley);
            plates(turn, [rays[a].half, rays[b].half], t, on)
        };
        // Seen from there its left side is the right one.
        let [left, _] = to(i, (i + 1) % count);
        let [_, right] = to((i + count - 1) % count, i);
        let (low, up) = (
            -r.high / 2.0 - h.shelf.t_mm,
            h.high_mm - r.high / 2.0 - h.shelf.t_mm,
        );
        for (k, way, end) in [(0, 1.0, right), (1, -1.0, left)] {
            let (b, z) = (side.begins[k], side.from[k]);
            let over = (b.skew + end.skew).max(0.0);
            let far = long - end.inner - over;
            let begin = |up: f64, least: f64, by: &dyn Fn(f64, f64) -> f64| {
                let p = r.at(b.inner, up * steep, way * r.half);
                [p[0], p[1], by(p[2], least)]
            };
            let end = |up: f64| r.at(far, up * steep, way * r.half);
            let face = [
                begin(low, z[0], &f64::min),
                end(low),
                end(up),
                begin(up, z[1], &f64::max),
            ];
            let by = add(scale(r.left, way * h.t_mm), scale(r.way, b.skew));
            j.thing(
                What::Bent,
                Some(h.t_mm),
                &face,
                [by[0], by[1], b.skew * r.tan],
            );
        }
        let mid = h.at_mm / steep;
        if h.n > 0 {
            for z in [h.rows_mm / 2.0, -h.rows_mm / 2.0] {
                let half = r.half + h.t_mm;
                j.bolt(
                    h.d_mm,
                    r.at(mid, z * steep, half),
                    r.at(mid, z * steep, -half),
                );
            }
        }
        if h.shelf.long_mm > 0.0 {
            let wide = h.shelf.long_mm / 2.0 / steep;
            self.on_shelf(j, r, [mid - wide, mid + wide], -1.0, h.shelf.t_mm);
        }
        Some(())
    }

    /// The places of the house of that kind: tops of valleys, or the others.
    fn places_of(&self, star: bool) -> Vec<Meet> {
        let s = self.place.s;
        let mut all = star::meets(s, self.place.net);
        all.retain(|m| m.star(s) == star);
        for m in all.iter_mut().filter(|_| !star) {
            // What comes up right to the end of a ridge between two hips is no part of it.
            m.all.retain(|(w, _)| !matches!(w, Who::Rafter(_)));
        }
        all
    }

    fn fix_of(&self, star: bool) -> Option<Fix> {
        let of = star.then_some(PartKind::Valley);
        let held = self.place.own(JointKind::HipTop, of).iter();
        held.copied().find(|f| matches!(f, Fix::Bent { .. }))
    }

    /// The top of a valley of timber, with the place at the other end of a short hip there; or that
    /// of two hips, where it is not drawn with such a valley.
    pub(super) fn plates_at(&self, star: bool) -> Option<Detail> {
        let s = self.place.s;
        let all = self.places_of(star);
        let m = if star {
            all.iter().find(|m| m.short(s).is_some()).or(all.first())?
        } else {
            all.iter().find(|m| m.short(s).is_none())?
        };
        let first = m.ridges().next();
        let f = &s.faces[0];
        let turn = first.map_or(0, |(r, far)| match (s.ridges[r].along_x, far) {
            (true, false) => 0,
            (true, true) => 180,
            (false, false) => 90,
            (false, true) => 270,
        });
        let deep = m.legs().next().map_or(0.0, |(k, upper)| {
            let c = &s.creases[k];
            if upper {
                c.to
            } else {
                c.from
            }
        });
        let top = self.place.under(f, deep);
        let axes = Axes {
            at: [m.at[0], m.at[1], top].map(|v| v.round() as i64),
            turn,
        };
        let mut j = Joint3::new();
        self.hub(&mut j, m, axes, &self.fix_of(star)?)?;
        let mut rafters: Vec<usize> = m.rafters().collect();
        if let Some(k) = m.short(s) {
            let others = self.places_of(!star);
            let has = |o: &&Meet| o.legs().any(|(i, _)| i == k);
            let other = others.iter().find(has)?;
            self.hub(&mut j, other, axes, &self.fix_of(!star)?)?;
            rafters.extend(other.rafters());
        }
        // As far as the plates go, and a little farther.
        let points = j.things.iter().flat_map(|t| &t.face);
        let far =
            |way: &dyn Fn(&P3) -> f64| points.clone().map(way).fold(0.0, f64::max) as i64 + 90;
        let side = far(&|p| p[1].abs());
        let reach = [far(&|p| -p[0]), far(&|p| p[0]), side, 600];
        let kinds = [PartKind::Hip, PartKind::Valley, PartKind::Ridge];
        let of = star.then_some(PartKind::Valley);
        let mut d = self.detail((JointKind::HipTop, of), axes, reach, &kinds, j);
        let own = |c: &Cut| c.stick.is_some_and(|n| rafters.contains(&n));
        let own = (0..self.cuts.len()).filter(|i| own(&self.cuts[*i]));
        d.members.extend(own.map(|i| self.order[i]));
        d.members.sort_unstable();
        d.members.dedup();
        Some(d)
    }
}
