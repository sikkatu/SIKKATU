// SPDX-License-Identifier: AGPL-3.0-or-later
//! The strength of a section under a force along the element and moments about both axes, by
//! the deformation model of the codes: plane sections stay plane, the stress of concrete and
//! of steel follows from its strain by a diagram, concrete carries no pull, and the section
//! holds as long as neither the edge of the concrete is shortened nor a bar stretched more
//! than the code allows.
//!
//! Signs: a thrust and a shortening are above zero. `mx` is the sum of the stresses times
//! `y`, `my` times `x`: the side the moment points to is the compressed one, so `mx` above
//! zero presses the top of a section and `my` its right side. All about the origin of the
//! [`Shape`].
//!
//! The stresses of a plane of strains add up exactly ([`crate::shape`]): the diagram of
//! concrete is two straight lines, that is the sum of `E·max(ε, 0)` and
//! `−E·max(ε − ε₁, 0)`, and each of the two is the integral of a plane over the part of the
//! section where it is above zero. What the stiffness is made of falls out of the same
//! numbers, so [`Section::answer`] finds the plane of strains for given forces by the method
//! of Newton in a few steps.
//!
//! The limit is looked for in two ways. [`Section::used`] lets all the forces grow together
//! until the section fails and says how much of that is there already. [`Section::most`]
//! keeps the thrust and turns to the largest moment towards a side; it goes along the planes
//! of strains at which the section fails: from every bar at its largest strain, over the
//! edge of the concrete at its own, to the whole section shortened evenly.

use sikkatu_norms::{Duration, NormPackage};

use crate::shape::{Moments, Shape};

/// Concrete as the diagram of two lines has it, MPa and strains.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Concrete {
    pub rb: f64,
    /// Where the stress stops to grow.
    pub eps_red: f64,
    /// The most all of it is shortened by, and the most its edge is.
    pub eps_even: f64,
    pub eps_edge: f64,
}

/// Steel that yields: its strength when pulled and when pressed, its modulus, MPa, and the
/// most it is stretched by.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Steel {
    pub rs: f64,
    pub rsc: f64,
    pub es: f64,
    pub eps_ult: f64,
}

/// Concrete and steel of a class as the package has them under loads of a duration; concrete
/// that was `upright` when it was cast is weaker. None for a class the package has not.
pub fn materials(
    norms: &dyn NormPackage,
    concrete: &str,
    rebar: &str,
    duration: Duration,
    upright: bool,
) -> Option<(Concrete, Steel)> {
    let (c, r, s) = (
        norms.concrete(concrete)?,
        norms.rebar(rebar)?,
        norms.sections(),
    );
    let long = duration == Duration::Long;
    let weaker = if long { s.long } else { 1.0 } * if upright { s.upright } else { 1.0 };
    Some((
        Concrete {
            rb: c.rb_mpa * weaker,
            eps_red: s.eps_b1_red,
            eps_even: s.eps_b0,
            eps_edge: s.eps_b2,
        },
        Steel {
            rs: r.rs_mpa,
            rsc: if long {
                r.rsc_long_mpa
            } else {
                r.rsc_short_mpa
            },
            es: r.es_mpa,
            eps_ult: s.eps_s,
        },
    ))
}

/// Forces on a section: N and N·mm.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Forces {
    pub n: f64,
    pub mx: f64,
    pub my: f64,
}

impl Forces {
    /// Of kilonewtons and metres.
    pub fn kn(n: f64, mx: f64, my: f64) -> Forces {
        Forces {
            n: n * 1e3,
            mx: mx * 1e6,
            my: my * 1e6,
        }
    }
}

/// The strains of a section: `axial + by_y·y + by_x·x`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Strains {
    pub axial: f64,
    pub by_y: f64,
    pub by_x: f64,
}

/// What gives up first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fails {
    /// The edge of the concrete is crushed.
    Concrete,
    /// A bar is stretched too far.
    Steel,
}

/// How the section stands under its forces.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct State {
    pub strains: Strains,
    /// The shortening of the edge most pressed, and the most the code allows it.
    pub edge: f64,
    pub edge_most: f64,
    /// The stretch of the bar most pulled, zero when none is.
    pub bar: f64,
    /// How deep the compressed zone is, square to the neutral axis, mm: zero when there is
    /// none, no more than the section.
    pub zone_mm: f64,
}

impl State {
    /// The strains against what the code allows, the larger of the two: over one, the section
    /// does not hold.
    fn strained(&self, eps_s: f64) -> f64 {
        (self.edge / self.edge_most).max(self.bar / eps_s)
    }
}

/// The largest moment a section takes towards a side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Most {
    pub forces: Forces,
    /// The length of the moment, N·mm.
    pub m: f64,
    pub state: State,
    pub fails: Fails,
}

/// A section of its materials.
#[derive(Clone, Debug)]
pub struct Section {
    shape: Shape,
    concrete: Concrete,
    steel: Steel,
    /// The farthest a corner or a bar lies from an axis, mm: lengths are measured by it, so
    /// that the unknowns are strains and the equations are forces.
    unit: f64,
    /// The same shape by that measure.
    small: Shape,
    /// The force the section would take pressed evenly, N: the measure of an error.
    whole: f64,
}

type V3 = [f64; 3];
type M3 = [[f64; 3]; 3];

fn dot(a: &V3, b: &V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The solution of `k·x = f`, `k` symmetric and not below zero; None when it is flat.
fn solve(k: &M3, f: &V3) -> Option<V3> {
    let d0 = k[0][0];
    if d0 <= 0.0 {
        return None;
    }
    let (l10, l20) = (k[1][0] / d0, k[2][0] / d0);
    let d1 = k[1][1] - l10 * k[1][0];
    if d1 <= 0.0 {
        return None;
    }
    let a21 = k[2][1] - l20 * k[1][0];
    let l21 = a21 / d1;
    let d2 = k[2][2] - l20 * k[2][0] - l21 * a21;
    if d2 <= 0.0 {
        return None;
    }
    let y0 = f[0];
    let y1 = f[1] - l10 * y0;
    let y2 = f[2] - l20 * y0 - l21 * y1;
    let x2 = y2 / d2;
    let x1 = y1 / d1 - l21 * x2;
    Some([y0 / d0 - l10 * x1 - l20 * x2, x1, x2])
}

/// The root of `f`, which rises from below zero at `a` to above zero at `b`: Chandrupatla's
/// way, a parabola through the last three places where they lie on one, else the middle. A
/// value without an end is above zero.
fn root(a: f64, b: f64, f: impl Fn(f64) -> f64) -> f64 {
    let (mut x1, mut x2) = (a, b);
    let (mut f1, mut f2) = (f(a), f(b));
    if f1 >= 0.0 {
        return a;
    }
    if f2 <= 0.0 {
        return b;
    }
    let mut t = 0.5;
    loop {
        let x = x1 + t * (x2 - x1);
        let fx = f(x);
        let (x3, f3);
        if (fx < 0.0) == (f1 < 0.0) {
            (x3, f3) = (x1, f1);
        } else {
            (x3, f3) = (x2, f2);
            (x2, f2) = (x1, f1);
        }
        (x1, f1) = (x, fx);
        let (best, least) = if f1.abs() < f2.abs() {
            (x1, f1)
        } else {
            (x2, f2)
        };
        let near = 4.0 * f64::EPSILON * best.abs() + 1e-300;
        let gap = (x2 - x1).abs();
        if least == 0.0 || gap <= 2.0 * near {
            return best;
        }
        let (xi, phi) = ((x1 - x2) / (x3 - x2), (f1 - f2) / (f3 - f2));
        t = if phi * phi < xi && (1.0 - phi) * (1.0 - phi) < 1.0 - xi {
            f1 / (f2 - f1) * f3 / (f2 - f3)
                + (x3 - x1) / (x2 - x1) * f1 / (f3 - f1) * f2 / (f3 - f2)
        } else {
            0.5
        };
        let edge = near / gap;
        t = t.clamp(edge, 1.0 - edge);
    }
}

impl Section {
    pub fn new(shape: Shape, concrete: Concrete, steel: Steel) -> Section {
        let far = |v: f64, w: f64| v.max(w.abs());
        let unit = shape
            .contour()
            .iter()
            .flatten()
            .copied()
            .chain(shape.bars().iter().flat_map(|b| [b.x, b.y]))
            .fold(0.0, far);
        let mut bars = shape.bars().to_vec();
        for b in &mut bars {
            (b.x, b.y) = (b.x / unit, b.y / unit);
        }
        let contour = shape.contour().iter();
        let contour = contour.map(|p| [p[0] / unit, p[1] / unit]).collect();
        let small = Shape::new(contour, bars).expect("a shape stays one when it is measured");
        let whole = concrete.rb * shape.area() + steel.rs.max(steel.rsc) * shape.steel();
        Section {
            shape,
            concrete,
            steel,
            unit,
            small,
            whole,
        }
    }

    pub fn shape(&self) -> &Shape {
        &self.shape
    }

    fn by_unit(&self, f: &Forces) -> V3 {
        [f.n, f.mx / self.unit, f.my / self.unit]
    }

    fn forces(&self, v: &V3) -> Forces {
        Forces {
            n: v[0],
            mx: v[1] * self.unit,
            my: v[2] * self.unit,
        }
    }

    fn strains(&self, q: &V3) -> Strains {
        Strains {
            axial: q[0],
            by_y: q[1] / self.unit,
            by_x: q[2] / self.unit,
        }
    }

    /// The stress of a bar at a strain and how fast it grows there, MPa.
    fn bar_stress(&self, eps: f64) -> (f64, f64) {
        let s = self.steel.es * eps;
        if s >= self.steel.rsc {
            (self.steel.rsc, 0.0)
        } else if s <= -self.steel.rs {
            (-self.steel.rs, 0.0)
        } else {
            (s, self.steel.es)
        }
    }

    /// What the stresses add up to at the strains `q`, and the stiffness there.
    fn sums(&self, q: &V3) -> (V3, M3) {
        let (mut f, mut k) = ([0.0; 3], [[0.0; 3]; 3]);
        let area = self.unit * self.unit;
        let e = self.concrete.rb / self.concrete.eps_red * area;
        for (from, grows) in [(0.0, e), (self.concrete.eps_red, -e)] {
            let m = Moments::where_over(self.small.contour(), |p| {
                q[0] + q[1] * p[1] + q[2] * p[0] - from
            });
            self.add(&mut f, &mut k, &m, q, from, grows);
        }
        for b in self.small.bars() {
            let (s, e) = self.bar_stress(q[0] + q[1] * b.y + q[2] * b.x);
            let at = [1.0, b.y, b.x];
            for i in 0..3 {
                f[i] += s * b.area * at[i];
                for j in 0..3 {
                    k[i][j] += e * b.area * at[i] * at[j];
                }
            }
        }
        (f, k)
    }

    /// Adds the integral of `grows·(ε − from)` over the part of the moments `m`.
    fn add(&self, f: &mut V3, k: &mut M3, m: &Moments, q: &V3, from: f64, grows: f64) {
        let of = [[m.a, m.y, m.x], [m.y, m.yy, m.xy], [m.x, m.xy, m.xx]];
        let q = [q[0] - from, q[1], q[2]];
        for i in 0..3 {
            f[i] += grows * dot(&of[i], &q);
            for j in 0..3 {
                k[i][j] += grows * of[i][j];
            }
        }
    }

    /// The forces the stresses of these strains add up to.
    pub fn resists(&self, s: &Strains) -> Forces {
        let q = [s.axial, s.by_y * self.unit, s.by_x * self.unit];
        self.forces(&self.sums(&q).0)
    }

    /// The strains under the forces `f`, or none when no strains carry them. `from` is a
    /// guess.
    fn balance(&self, f: &V3, from: Option<V3>) -> Option<V3> {
        let small = 1e-12 * self.whole;
        if f.iter().all(|v| v.abs() <= small) {
            return Some([0.0; 3]);
        }
        // Whole concrete to begin with.
        let mut q = from.or_else(|| {
            let (mut none, mut k) = ([0.0; 3], [[0.0; 3]; 3]);
            let e = self.concrete.rb / self.concrete.eps_red * self.unit * self.unit;
            let all = Moments::of(self.small.contour());
            self.add(&mut none, &mut k, &all, &[0.0; 3], 0.0, e);
            for b in self.small.bars() {
                let at = [1.0, b.y, b.x];
                for i in 0..3 {
                    for j in 0..3 {
                        k[i][j] += self.steel.es * b.area * at[i] * at[j];
                    }
                }
            }
            solve(&k, f)
        })?;
        let less = |a: &V3| [a[0] - f[0], a[1] - f[1], a[2] - f[2]];
        // Strains this large are past any limit: the forces are more than the section takes.
        let lost = 50.0 * self.concrete.eps_edge.max(self.steel.eps_ult);
        let (sum, mut k) = self.sums(&q);
        let mut r = less(&sum);
        for _ in 0..80 {
            if r.iter().all(|v| v.abs() <= small) {
                return Some(q);
            }
            // Where nothing grows any more a step is long: the strains run away.
            let soft = 1e-9 * self.whole / self.concrete.eps_edge;
            for (i, row) in k.iter_mut().enumerate() {
                row[i] += soft;
            }
            let step = solve(&k, &[-r[0], -r[1], -r[2]])?;
            let falls = dot(&r, &step);
            // The work of the forces is convex along the step: a step too far is seen by the
            // slope there, and the place where the slope is flat is looked for.
            let (mut a, mut b, mut t) = (0.0f64, f64::INFINITY, 1.0f64);
            let (mut slope_a, mut slope_b) = (falls, 0.0f64);
            let mut next = q;
            for _ in 0..30 {
                next = [q[0] + t * step[0], q[1] + t * step[1], q[2] + t * step[2]];
                let (sum, stiff) = self.sums(&next);
                r = less(&sum);
                k = stiff;
                let slope = dot(&r, &step);
                if slope.abs() <= 0.5 * falls.abs() || t >= 1.0 && slope <= 0.0 {
                    break;
                }
                if slope > 0.0 {
                    (b, slope_b) = (t, slope);
                } else {
                    (a, slope_a) = (t, slope);
                }
                t = if b.is_finite() {
                    let x = (a * slope_b - b * slope_a) / (slope_b - slope_a);
                    x.clamp(a + 0.1 * (b - a), b - 0.1 * (b - a))
                } else {
                    2.0 * t
                };
            }
            q = next;
            if q.iter().any(|v| v.is_nan() || v.abs() > lost) {
                return None;
            }
        }
        // No nearer than this: at the very limit, where the strains are not settled by the
        // forces.
        (r.iter().all(|v| v.abs() <= 1e-7 * self.whole)).then_some(q)
    }

    /// How the section stands at the strains `q`.
    fn state(&self, q: &V3) -> State {
        let c = &self.concrete;
        let at = |x: f64, y: f64| q[0] + q[1] * y + q[2] * x;
        let ends = |it: &mut dyn Iterator<Item = f64>| {
            it.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| {
                (a.min(v), b.max(v))
            })
        };
        let (low, high) = ends(&mut self.small.contour().iter().map(|p| at(p[0], p[1])));
        let pulled = self.small.bars().iter().map(|b| at(b.x, b.y));
        let bar = pulled.fold(0.0f64, |a, v| a.max(-v));
        let edge_most = if low > 0.0 && high > 0.0 {
            c.eps_edge - (c.eps_edge - c.eps_even) * (low / high)
        } else {
            c.eps_edge
        };
        let steep = (q[1] * q[1] + q[2] * q[2]).sqrt();
        let zone = if high <= 0.0 {
            0.0
        } else {
            // Of a section shortened evenly all of it, whichever way it is looked at.
            let deep = if steep > 0.0 {
                (high - low.max(0.0)) / steep
            } else {
                0.0
            };
            if low >= 0.0 && steep <= 1e-12 {
                f64::INFINITY
            } else {
                deep
            }
        };
        let across = if zone.is_finite() {
            zone * self.unit
        } else {
            let (a, b) = ends(&mut self.shape.contour().iter().map(|p| p[1]));
            b - a
        };
        State {
            strains: self.strains(q),
            edge: high.max(0.0),
            edge_most,
            bar,
            zone_mm: across,
        }
    }

    /// How the section stands under the forces; none when no strains carry them. It may be
    /// strained more than the code allows: [`Section::holds`] says whether it is.
    pub fn answer(&self, f: &Forces) -> Option<State> {
        let q = self.balance(&self.by_unit(f), None)?;
        Some(self.state(&q))
    }

    /// Whether the section holds under the forces.
    pub fn holds(&self, f: &Forces) -> bool {
        let state = self.answer(f);
        state.is_some_and(|s| s.strained(self.steel.eps_ult) <= 1.0 + 1e-9)
    }

    /// How much of the strength of the section the forces take: they would have to grow, all
    /// together, `1 / used` times to break it.
    pub fn used(&self, f: &Forces) -> f64 {
        let f = self.by_unit(f);
        if f.iter().all(|v| v.abs() <= 1e-12 * self.whole) {
            return 0.0;
        }
        let near = std::cell::Cell::new(None::<V3>);
        // How far the strains are over what is allowed when the forces grow `k` times.
        let over = |k: f64| {
            let g = [f[0] * k, f[1] * k, f[2] * k];
            let q = near
                .get()
                .and_then(|q| self.balance(&g, Some(q)))
                .or_else(|| self.balance(&g, None));
            match q {
                Some(q) => {
                    near.set(Some(q));
                    self.state(&q).strained(self.steel.eps_ult) - 1.0
                }
                None => f64::INFINITY,
            }
        };
        let (mut a, mut b) = (0.0, 1.0);
        while over(b) < 0.0 {
            (a, b) = (b, 2.0 * b);
            if b > 1e9 {
                return 0.0;
            }
        }
        let k = root(a, b, |k| if k == 0.0 { -1.0 } else { over(k) });
        1.0 / k
    }

    /// The strains at which the section fails when it is pressed towards the unit vector
    /// `to`, from every bar at its largest stretch (`0`) over the edge of the concrete at
    /// its own (`1` to `2`) to all of it shortened evenly (`3`), and what gives up there.
    fn failing(&self, to: [f64; 2], u: f64) -> (V3, Fails) {
        let c = &self.concrete;
        let along = |x: f64, y: f64| x * to[0] + y * to[1];
        let (mut low, mut high) = (f64::INFINITY, f64::NEG_INFINITY);
        for p in self.small.contour() {
            let s = along(p[0], p[1]);
            (low, high) = (low.min(s), high.max(s));
        }
        let bars = self.small.bars().iter().map(|b| along(b.x, b.y));
        let bar = bars.fold(f64::INFINITY, f64::min).min(high);
        let plane = |axial: f64, steep: f64| [axial, steep * to[1], steep * to[0]];
        // Through the edge at `edge` and the opposite one at `other`.
        let between = |edge: f64, other: f64| {
            let steep = (edge - other) / (high - low);
            plane(edge - steep * high, steep)
        };
        let has_bar = bar < high - 1e-9 * (high - low);
        // The opposite edge when both the concrete and the farthest bar are at their limits.
        let both = if has_bar {
            let steep = (c.eps_edge + self.steel.eps_ult) / (high - bar);
            c.eps_edge - steep * (high - low)
        } else {
            // No bar to pull: a crack as deep as it may be.
            -1e6 * c.eps_edge
        };
        if u <= 1.0 {
            if !has_bar {
                return (between(c.eps_edge, both), Fails::Concrete);
            }
            let edge = -self.steel.eps_ult + u.max(0.0) * (c.eps_edge + self.steel.eps_ult);
            let steep = (edge + self.steel.eps_ult) / (high - bar);
            return (plane(edge - steep * high, steep), Fails::Steel);
        }
        if u <= 2.0 {
            return (between(c.eps_edge, both * (2.0 - u)), Fails::Concrete);
        }
        let part = (u - 2.0).min(1.0);
        let edge = c.eps_edge - (c.eps_edge - c.eps_even) * part;
        (between(edge, edge * part), Fails::Concrete)
    }

    /// The least and the most force along the element the section takes, N: a pull is below
    /// zero.
    pub fn along(&self) -> (f64, f64) {
        let pull = -self.steel.rs * self.shape.steel();
        let q = [self.concrete.eps_even, 0.0, 0.0];
        (pull, self.sums(&q).0[0])
    }

    /// The largest moment towards the side `side` (a vector of any length) the section takes
    /// with the thrust `n`, N; none when it does not take the thrust, or when its bars lie so
    /// much to one side that no moment that way goes with it.
    pub fn most(&self, n: f64, side: [f64; 2]) -> Option<Most> {
        let long = (side[0] * side[0] + side[1] * side[1]).sqrt();
        if !(long > 0.0 && long.is_finite()) {
            return None;
        }
        let side = [side[0] / long, side[1] / long];
        let (least, most) = self.along();
        let slack = 1e-9 * self.whole;
        if !(n >= least - slack && n <= most + slack) {
            return None;
        }
        // Pressed towards `to`: the failing strains with this thrust, and the moments, `x`
        // then `y`.
        let at = |to: [f64; 2]| {
            let u = root(0.0, 3.0, |u| self.sums(&self.failing(to, u).0).0[0] - n);
            let (q, fails) = self.failing(to, u);
            let f = self.sums(&q).0;
            (q, fails, [f[2], f[1]])
        };
        // How far the moment turns away from `side` when the section is pressed towards a
        // direction `turn` from it.
        let turned = |turn: f64| {
            let (s, c) = (libm::sin(turn), libm::cos(turn));
            [side[0] * c - side[1] * s, side[0] * s + side[1] * c]
        };
        let off = |m: [f64; 2]| {
            let (across, along) = (
                side[0] * m[1] - side[1] * m[0],
                side[0] * m[0] + side[1] * m[1],
            );
            libm::atan2(across, along)
        };
        let zero = 1e-12 * self.whole;
        let straight = at(side);
        let level = |m: [f64; 2]| (m[0] * m[0] + m[1] * m[1]).sqrt() <= zero;
        let first = if level(straight.2) {
            0.0
        } else {
            off(straight.2)
        };
        let (q, fails, m) = if first.abs() <= 1e-13 {
            straight
        } else {
            let quarter = core::f64::consts::FRAC_PI_2;
            let (a, b) = if first > 0.0 {
                (-quarter, 0.0)
            } else {
                (0.0, quarter)
            };
            let turn = root(a, b, |t| off(at(turned(t)).2));
            at(turned(turn))
        };
        let along = side[0] * m[0] + side[1] * m[1];
        let across = side[0] * m[1] - side[1] * m[0];
        if along < -zero || across.abs() > 1e-6 * self.whole {
            return None;
        }
        Some(Most {
            forces: Forces {
                n,
                mx: m[1] * self.unit,
                my: m[0] * self.unit,
            },
            m: along.max(0.0) * self.unit,
            state: self.state(&q),
            fails,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shape::Bar;

    const B25: Concrete = Concrete {
        rb: 14.5,
        eps_red: 0.0015,
        eps_even: 0.002,
        eps_edge: 0.0035,
    };
    const A500: Steel = Steel {
        rs: 435.0,
        rsc: 400.0,
        es: 200_000.0,
        eps_ult: 0.025,
    };

    fn bar(d: f64, x: f64, y: f64) -> Bar {
        Bar {
            x,
            y,
            area: core::f64::consts::FRAC_PI_4 * d * d,
        }
    }

    fn near(a: f64, b: f64, by: f64) {
        assert!((a - b).abs() <= by * a.abs().max(b.abs()), "{a} is not {b}");
    }

    const UP: [f64; 2] = [0.0, 1.0];

    /// A beam with bars below, by hand: the compressed zone is a rectangle and a triangle.
    #[test]
    fn a_beam_by_hand() {
        let (b, h0) = (300.0, 460.0);
        let bars: Vec<Bar> = [-100.0, 0.0, 100.0]
            .iter()
            .map(|x| bar(16.0, *x, -210.0))
            .collect();
        let shape = Shape::rect(b, 500.0, bars).unwrap();
        let force = 435.0 * shape.steel();
        let s = Section::new(shape, B25, A500);
        // The steel yields and the edge of the concrete fails.
        let share = B25.eps_red / B25.eps_edge;
        let x = force / (B25.rb * b * (1.0 - share / 2.0));
        let (full, slope) = (x * (1.0 - share), x * share);
        let by_hand =
            B25.rb * b * (full * (h0 - full / 2.0) + slope / 2.0 * (h0 - full - slope / 3.0));
        let m = s.most(0.0, UP).unwrap();
        near(m.m, by_hand, 1e-9);
        near(m.state.zone_mm, x, 1e-9);
        assert_eq!(m.fails, Fails::Concrete);
        assert!(m.state.bar > 435.0 / 200_000.0 && m.state.bar < 0.025);
        // The other way there is nothing to pull but the concrete.
        assert!(s.most(0.0, [0.0, -1.0]).unwrap().m < 0.1 * by_hand);
        near(
            s.used(&Forces::kn(0.0, by_hand / 1e6 / 2.0, 0.0)),
            0.5,
            1e-8,
        );
    }

    /// Few bars: they are at their largest stretch before the concrete is crushed.
    #[test]
    fn a_slab_with_few_bars_by_hand() {
        let (b, h0) = (1000.0, 170.0);
        let bars: Vec<Bar> = (0..5)
            .map(|i| bar(8.0, -400.0 + 200.0 * f64::from(i), -70.0))
            .collect();
        let shape = Shape::rect(b, 200.0, bars).unwrap();
        let force = 435.0 * shape.steel();
        let s = Section::new(shape, B25, A500);
        let m = s.most(0.0, UP).unwrap();
        assert_eq!(m.fails, Fails::Steel);
        near(m.state.bar, 0.025, 1e-9);
        // The edge at `e`: the zone is `h0·e / (e + 0.025)`, its force that of the bars.
        let e = m.state.edge;
        assert!(e < 0.0035);
        let x = h0 * e / (e + 0.025);
        let slope = x * (B25.eps_red / e).min(1.0);
        let top = B25.rb * (e / B25.eps_red).min(1.0);
        near(b * top * (x - slope / 2.0), force, 1e-9);
        near(m.state.zone_mm, x, 1e-9);
    }

    /// A column pressed evenly, and pulled.
    #[test]
    fn a_column_along_its_axis() {
        let c = 160.0;
        let bars = [(-c, -c), (c, -c), (c, c), (-c, c)].map(|(x, y)| bar(20.0, x, y));
        let s = Section::new(Shape::rect(400.0, 400.0, bars.to_vec()).unwrap(), B25, A500);
        let steel = 4.0 * 100.0 * core::f64::consts::PI;
        let (pull, press) = s.along();
        near(press, 14.5 * 160_000.0 + 400.0 * steel, 1e-12);
        near(pull, -435.0 * steel, 1e-12);
        near(s.used(&Forces::kn(press / 2e3, 0.0, 0.0)), 0.5, 1e-7);
        near(s.used(&Forces::kn(pull / 1e3, 0.0, 0.0)), 1.0, 1e-7);
        assert!(s.most(press, UP).unwrap().m < 1e-6 * press * 400.0);
        assert!(s.most(1.01 * press, UP).is_none());
        assert!(!s.holds(&Forces::kn(1.01 * press / 1e3, 0.0, 0.0)));
    }

    /// The two ways to the limit meet: with the moment of [`Section::most`] all is used, just
    /// under it the section holds and just over it does not.
    #[test]
    fn the_two_ways_meet() {
        let bars = vec![
            bar(20.0, -260.0, -260.0),
            bar(20.0, 260.0, -260.0),
            bar(25.0, 260.0, -40.0),
            bar(16.0, -40.0, 260.0),
            bar(20.0, -260.0, 260.0),
        ];
        let l = vec![
            [-300.0, -300.0],
            [300.0, -300.0],
            [300.0, 0.0],
            [0.0, 0.0],
            [0.0, 300.0],
            [-300.0, 300.0],
        ];
        let s = Section::new(Shape::new(l, bars).unwrap(), B25, A500);
        for n in [0.0, 400e3, 1200e3, 2200e3] {
            for turn in 0..12 {
                let a = f64::from(turn) * core::f64::consts::PI / 6.0;
                let side = [libm::cos(a), libm::sin(a)];
                let m = s.most(n, side).unwrap();
                let f = |k: f64| Forces {
                    n,
                    mx: m.forces.mx * k,
                    my: m.forces.my * k,
                };
                assert!(s.holds(&f(1.0 - 1e-6)), "{n} {turn}");
                assert!(!s.holds(&f(1.0 + 1e-6)), "{n} {turn}");
                near(s.used(&f(1.0)), 1.0, 1e-6);
                assert!((m.forces.my - m.m * side[0]).abs() < 1e-6 * m.m);
                assert!((m.forces.mx - m.m * side[1]).abs() < 1e-6 * m.m);
            }
        }
    }

    /// The strains found for some forces give those forces back.
    #[test]
    fn the_answer_balances_the_forces() {
        let bars: Vec<Bar> = [(-110.0, -210.0), (110.0, -210.0), (0.0, 210.0)]
            .iter()
            .map(|(x, y)| bar(20.0, *x, *y))
            .collect();
        let s = Section::new(Shape::rect(300.0, 500.0, bars).unwrap(), B25, A500);
        for f in [
            Forces::kn(0.0, 60.0, 0.0),
            Forces::kn(700.0, 60.0, -20.0),
            Forces::kn(-150.0, 10.0, 5.0),
            Forces::kn(1500.0, 0.0, 0.0),
        ] {
            let state = s.answer(&f).unwrap();
            let back = s.resists(&state.strains);
            for (a, b) in [(back.n, f.n), (back.mx / 250.0, f.mx / 250.0)] {
                assert!((a - b).abs() < 1.0, "{a} is not {b}");
            }
            assert!(s.used(&f) < 1.0);
        }
    }
}
