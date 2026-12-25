// SPDX-License-Identifier: AGPL-3.0-or-later
//! Driven piles by the tables of SP 24 (PR 4.1, `data/norms/sp-ru/piles.json`).
//!
//! The design capacity by the soil is `Fd = gR R A + u sum(gf f h)`: `R` by the depth of
//! the tip and the soil under it, `f` by the depth of the middle of each part of the
//! shaft, none longer than 2 m. Depths go from the natural ground. The head may be loaded
//! by `Fd / (gcg gn)` less the design weight of the pile.
//!
//! The tip needs a soil that may hold it (no loose sand, no clay with `IL` above 0.6) and
//! has to enter it deep enough; what lies up to three sides under the tip holds too, so
//! the least `R` of the soils around the tip counts. Friction begins under the lowest
//! weak soil the pile passes: above it the ground may settle and hang on the pile.
//!
//! Sideways the soil is a bed whose stiffness grows with depth, `K z b`. The head of a
//! pile in it moves by the solution of `w'''' + x w = 0`, which a power series gives
//! without a table.

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::cite::{Cite, Number};
use crate::ground::{ClayKind, Density, Ground, Row, SandSize, Stratum};
use crate::pile::{PileSide, SoilCapacity};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct TipTable {
    #[allow(dead_code)]
    source: Cite,
    depth_m: Vec<f64>,
    il: Vec<f64>,
    clay: Vec<Vec<f64>>,
    sand: BTreeMap<SandSize, Vec<f64>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ShaftTable {
    #[allow(dead_code)]
    source: Cite,
    depth_m: Vec<f64>,
    il: Vec<f64>,
    clay: Vec<Vec<f64>>,
    /// The column of `IL` a sand of a size takes.
    sand_il: BTreeMap<SandSize, f64>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Dense {
    tip_coarse: f64,
    tip_fine: f64,
    tip_max_kpa: f64,
    shaft: f64,
    #[allow(dead_code)]
    source: Cite,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct LowVoid {
    shaft: f64,
    e_loam: f64,
    e_clay: f64,
    #[allow(dead_code)]
    source: Cite,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Leader {
    tip: f64,
    shaft: f64,
    #[allow(dead_code)]
    source: Cite,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Check {
    gamma_c: f64,
    gamma_cg: f64,
    gamma_n: f64,
    #[allow(dead_code)]
    source: Cite,
}

/// How deep the tip enters the soil that holds it, m, and how deep a pile stands in the
/// ground where the earth shakes.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Into {
    firm_m: f64,
    other_m: f64,
    firm_il: f64,
    pub(crate) seismic_m: f64,
    #[allow(dead_code)]
    source: Cite,
}

/// A straight line between points.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ByIl {
    il: Vec<f64>,
    k: Vec<f64>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ByVoid {
    e: Vec<f64>,
    k: Vec<f64>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Bed {
    #[allow(dead_code)]
    source: Cite,
    clay: ByIl,
    sandy_loam: ByIl,
    sand: BTreeMap<SandSize, ByVoid>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct BedDepth {
    sides: f64,
    plus_m: f64,
    #[allow(dead_code)]
    source: Cite,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Width {
    small_sides: f64,
    small_plus_m: f64,
    large_from_m: f64,
    large_plus_m: f64,
    #[allow(dead_code)]
    source: Cite,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Body {
    slender: Vec<f64>,
    phi: Vec<f64>,
    pub(crate) gamma_b1: f64,
    pub(crate) weight_kn_m3: f64,
    #[allow(dead_code)]
    source: Cite,
}

/// `piles.json`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PileRules {
    #[allow(dead_code)]
    note: String,
    tip: TipTable,
    shaft: ShaftTable,
    sublayer_max_m: Number,
    dense: Dense,
    low_void: LowVoid,
    leader: Leader,
    check: Check,
    tip_il_max: Number,
    pub(crate) into: Into,
    below_sides: Number,
    pub(crate) spacing_sides: Number,
    k: Bed,
    k_depth: BedDepth,
    width: Width,
    pub(crate) body: Body,
}

/// The value at `x` on straight lines between the points, the ends beyond them.
fn line(xs: &[f64], ys: &[f64], x: f64) -> f64 {
    let last = xs.len() - 1;
    if x <= xs[0] {
        return ys[0];
    }
    if x >= xs[last] {
        return ys[last];
    }
    let i = xs.iter().rposition(|&a| a <= x).unwrap_or(0);
    ys[i] + (ys[i + 1] - ys[i]) * (x - xs[i]) / (xs[i + 1] - xs[i])
}

/// The fifth root of a positive number, by the method of Newton.
fn fifth_root(v: f64) -> f64 {
    let mut x = if v > 1.0 { v } else { 1.0 };
    for _ in 0..200 {
        let p = x * x * x * x;
        let next = (4.0 * x + v / p) / 5.0;
        if next >= x {
            break;
        }
        x = next;
    }
    x
}

/// The terms of the series below: at 4 the last ones are far under the last bit.
const TERMS: usize = 24;

/// A pile longer than this in the reduced length moves and bends as one of it.
const LONG: f64 = 4.0;

/// The second and the third derivative, at the reduced depth `x`, of the four solutions of
/// `w'''' = -x w` that begin at the head with 1, x, x²/2 and x³/6: a pile in a bed that grows
/// with depth.
fn curves(x: f64) -> [[f64; 2]; 4] {
    let powers: Vec<f64> = std::iter::successors(Some(1.0), |p| Some(p * x))
        .take(5 * TERMS + 4)
        .collect();
    // Each next term is five powers further.
    let of = |k: usize, first: f64| {
        let (mut a, mut out) = (first, [0.0; 2]);
        for n in (k..).step_by(5).take(TERMS) {
            let m = n as f64;
            if n >= 2 {
                out[0] += a * m * (m - 1.0) * powers[n - 2];
            }
            if n >= 3 {
                out[1] += a * m * (m - 1.0) * (m - 2.0) * powers[n - 3];
            }
            a /= -(m + 5.0) * (m + 4.0) * (m + 3.0) * (m + 2.0);
        }
        out
    };
    [of(0, 1.0), of(1, 1.0), of(2, 0.5), of(3, 1.0 / 6.0)]
}

/// The shift and the turn of the head of a pile of the reduced length `len`, its tip free,
/// under a unit force there and under a unit moment.
fn heads(len: f64) -> [[f64; 2]; 2] {
    // At the head `m = w''`, `q = w'''`; at the tip both are 0.
    let [a, b, c, d] = curves(len.min(LONG));
    let det = a[0] * b[1] - b[0] * a[1];
    let solve = |r: [f64; 2]| {
        [
            (b[0] * r[1] - r[0] * b[1]) / det,
            (a[1] * r[0] - a[0] * r[1]) / det,
        ]
    };
    [solve(d), solve(c)]
}

/// How the head of a pile of the reduced length `len` moves in a bed that grows with
/// depth, its tip free: the shift by a unit force, the turn by it (and the shift by a unit
/// moment), the turn by a unit moment.
pub(crate) fn head(len: f64) -> (f64, f64, f64) {
    let [by_force, by_moment] = heads(len);
    (by_force[0].abs(), by_force[1].abs(), by_moment[1].abs())
}

/// The largest moment along a pile of the reduced length `len` whose head bears the reduced
/// force `q` and the moment `m`, and the reduced depth it is at.
pub(crate) fn bent(len: f64, q: f64, m: f64) -> (f64, f64) {
    let len = len.min(LONG);
    let [by_force, by_moment] = heads(len);
    let [shift, turn] = [0, 1].map(|k| q * by_force[k] + m * by_moment[k]);
    let at = |x: f64| -> f64 {
        let [a, b, c, d] = curves(x);
        (shift * a[0] + turn * b[0] + m * c[0] + q * d[0]).abs()
    };
    const PARTS: usize = 80;
    let step = len / PARTS as f64;
    let all = (0..=PARTS).map(|i| i as f64 * step);
    let near = all.fold(0.0, |b, x| if at(x) > at(b) { x } else { b });
    // The peak is between the places beside the largest of them.
    let (mut a, mut b) = ((near - step).max(0.0), (near + step).min(len));
    for _ in 0..40 {
        let (u, v) = (a + (b - a) / 3.0, b - (b - a) / 3.0);
        if at(u) < at(v) {
            a = u;
        } else {
            b = v;
        }
    }
    let x = (a + b) / 2.0;
    if at(x) > at(near) {
        (at(x), x)
    } else {
        (at(near), near)
    }
}

impl PileRules {
    /// The tables whole: as many values as rows and columns.
    pub(crate) fn whole(&self) -> Result<(), String> {
        let t = &self.tip;
        let s = &self.shaft;
        let grown = |x: &[f64]| x.len() > 1 && x.windows(2).all(|w| w[0] < w[1]);
        let sizes = |n: usize| n == 5;
        let ok = grown(&t.depth_m)
            && grown(&t.il)
            && grown(&s.depth_m)
            && grown(&s.il)
            && t.clay.len() == t.depth_m.len()
            && t.clay.iter().all(|r| r.len() == t.il.len())
            && sizes(t.sand.len())
            && t.sand.values().all(|r| r.len() == t.depth_m.len())
            && s.clay.len() == s.depth_m.len()
            && s.clay.iter().all(|r| r.len() == s.il.len())
            && sizes(s.sand_il.len())
            && sizes(self.k.sand.len())
            && self
                .k
                .sand
                .values()
                .all(|v| grown(&v.e) && v.e.len() == v.k.len())
            && [&self.k.clay, &self.k.sandy_loam]
                .iter()
                .all(|v| grown(&v.il) && v.il.len() == v.k.len())
            && grown(&self.body.slender)
            && self.body.slender.len() == self.body.phi.len();
        if ok {
            Ok(())
        } else {
            Err("piles.json: a table with a row or a column missing".into())
        }
    }

    /// Whether a tip may stand on this row.
    fn holds_tip(&self, r: &Row) -> bool {
        match r {
            Row::Clay { il, .. } => *il <= self.tip_il_max.v,
            Row::Sand { density, .. } => *density != Density::Loose,
        }
    }

    /// `R` of a row at a depth, kPa: a clay softer than the table by its last column, a
    /// loose sand as a silty one.
    fn tip_row(&self, r: &Row, depth_m: f64) -> f64 {
        let t = &self.tip;
        match r {
            Row::Clay { il, .. } => {
                let col: Vec<f64> = t.clay.iter().map(|row| line(&t.il, row, *il)).collect();
                line(&t.depth_m, &col, depth_m)
            }
            Row::Sand { size, density } => {
                let size = match density {
                    Density::Loose => SandSize::Silty,
                    _ => *size,
                };
                let v = line(&t.depth_m, &t.sand[&size], depth_m);
                match density {
                    Density::Dense => {
                        let more = if size <= SandSize::Medium {
                            self.dense.tip_coarse
                        } else {
                            self.dense.tip_fine
                        };
                        (v * more).min(self.dense.tip_max_kpa)
                    }
                    _ => v,
                }
            }
        }
    }

    /// The column of the table of friction a row takes, as `IL`.
    pub(crate) fn shaft_column(&self, r: &Row) -> f64 {
        let s = &self.shaft;
        let (first, last) = (s.il[0], s.il[s.il.len() - 1]);
        match r {
            Row::Clay { il, .. } => il.clamp(first, last),
            Row::Sand { size, density } => {
                let own = s.sand_il[size];
                match density {
                    // A loose sand rubs as one a step finer.
                    Density::Loose => s.il.iter().copied().find(|x| *x > own).unwrap_or(last),
                    _ => own,
                }
            }
        }
    }

    /// `f` of a row at a depth, kPa.
    fn shaft_row(&self, r: &Row, depth_m: f64, e: Option<f64>) -> f64 {
        let s = &self.shaft;
        let il = self.shaft_column(r);
        let col: Vec<f64> = s.clay.iter().map(|row| line(&s.il, row, il)).collect();
        let f = line(&s.depth_m, &col, depth_m);
        match r {
            Row::Sand {
                density: Density::Dense,
                ..
            } => f * self.dense.shaft,
            Row::Clay { kind, .. } => {
                let low = match kind {
                    ClayKind::Clay => self.low_void.e_clay,
                    _ => self.low_void.e_loam,
                };
                if e.is_some_and(|e| e < low) {
                    f * self.low_void.shaft
                } else {
                    f
                }
            }
            _ => f,
        }
    }

    /// The least of the rows of a soil.
    fn least(rows: &[Row], v: impl Fn(&Row) -> f64) -> f64 {
        rows.iter().map(v).fold(f64::INFINITY, f64::min)
    }

    /// The resistance under a tip `tip_mm` deep: the outer `None` when the report does not
    /// say what is there, the inner one when no tip may stand there.
    fn tip(&self, ground: &[Stratum], side_mm: i64, tip_mm: i64) -> Option<Option<f64>> {
        let at = ground
            .iter()
            .find(|s| s.top_mm < tip_mm && tip_mm <= s.bottom_mm)?;
        let rows = match &at.ground {
            Ground::Unknown => return None,
            Ground::Weak => return Some(None),
            Ground::Firm { rows, .. } => rows,
        };
        let depth = tip_mm as f64 / 1000.0;
        if depth < self.tip.depth_m[0] || !rows.iter().all(|r| self.holds_tip(r)) {
            return Some(None);
        }
        let firm = |r: &Row| match r {
            Row::Clay { il, .. } => *il <= self.into.firm_il,
            Row::Sand { size, .. } => *size <= SandSize::Coarse,
        };
        let into_m = if rows.iter().all(firm) {
            self.into.firm_m
        } else {
            self.into.other_m
        };
        let above = tip_mm - (into_m * 1000.0) as i64;
        let below = tip_mm + (self.below_sides.v * side_mm as f64) as i64;
        let mut least = Self::least(rows, |r| self.tip_row(r, depth));
        for s in ground {
            let over = s.bottom_mm > above && s.bottom_mm < tip_mm;
            let under = s.top_mm >= tip_mm && s.top_mm < below;
            if !(over || under) {
                continue;
            }
            match &s.ground {
                Ground::Weak => return Some(None),
                Ground::Unknown if over => return None,
                Ground::Unknown => {}
                Ground::Firm { rows, .. } => {
                    if over && !rows.iter().all(|r| self.holds_tip(r)) {
                        return Some(None);
                    }
                    least = least.min(Self::least(rows, |r| self.tip_row(r, depth)));
                }
            }
        }
        Some(Some(least))
    }

    /// The friction along the shaft from `head_mm` to `tip_mm`, kN per metre of perimeter.
    fn shaft(&self, ground: &[Stratum], head_mm: i64, tip_mm: i64) -> f64 {
        let from = ground
            .iter()
            .filter(|s| s.ground == Ground::Weak && s.top_mm < tip_mm)
            .map(|s| s.bottom_mm)
            .max()
            .unwrap_or(0)
            .max(head_mm);
        let mut sum = 0.0;
        for s in ground {
            let (a, b) = (s.top_mm.max(from), s.bottom_mm.min(tip_mm));
            let Ground::Firm {
                rows,
                e,
                e_measured,
            } = &s.ground
            else {
                continue;
            };
            if b <= a {
                continue;
            }
            let e = e.filter(|_| *e_measured);
            let h = (b - a) as f64 / 1000.0;
            let parts = (h / self.sublayer_max_m.v).ceil();
            let each = h / parts;
            for i in 0..parts as i64 {
                let depth = a as f64 / 1000.0 + each * (i as f64 + 0.5);
                sum += each * Self::least(rows, |r| self.shaft_row(r, depth, e));
            }
        }
        sum
    }

    /// The capacity by the soil of a square pile; `None` when the report does not say what
    /// is under the tip. `weight_factor` turns the weight into its design value.
    pub(crate) fn soil(
        &self,
        ground: &[Stratum],
        side_mm: i64,
        (head_mm, tip_mm): (i64, i64),
        leader: bool,
        weight_factor: f64,
    ) -> Option<SoilCapacity> {
        let tip_kpa = self.tip(ground, side_mm, tip_mm)?;
        let side = side_mm as f64 / 1000.0;
        let (g_tip, g_shaft) = if leader {
            (self.leader.tip, self.leader.shaft)
        } else {
            (1.0, 1.0)
        };
        let tip_kn = g_tip * tip_kpa.unwrap_or(0.0) * side * side;
        let shaft_kn = g_shaft * 4.0 * side * self.shaft(ground, head_mm, tip_mm);
        let long = (tip_mm - head_mm).max(0) as f64 / 1000.0;
        let weight_kn = weight_factor * self.body.weight_kn_m3 * side * side * long;
        let c = &self.check;
        let design_kn = match tip_kpa {
            Some(_) => {
                let fd = c.gamma_c * (tip_kn + shaft_kn);
                (fd / (c.gamma_cg * c.gamma_n) - weight_kn).max(0.0)
            }
            None => 0.0,
        };
        Some(SoilCapacity {
            tip_kpa,
            tip_kn,
            shaft_kn,
            weight_kn,
            design_kn,
            whole: ground.iter().all(|s| {
                s.ground != Ground::Unknown || s.bottom_mm <= head_mm || s.top_mm >= tip_mm
            }),
        })
    }

    /// `K` of a row, kN/m4: where the void ratio of a sand is not known, the smaller.
    fn bed_row(&self, r: &Row, e: Option<f64>) -> f64 {
        match r {
            Row::Clay { kind, il, .. } => {
                let t = match kind {
                    ClayKind::SandyLoam => &self.k.sandy_loam,
                    _ => &self.k.clay,
                };
                line(&t.il, &t.k, *il)
            }
            Row::Sand { size, .. } => {
                let t = &self.k.sand[size];
                line(&t.e, &t.k, e.unwrap_or(f64::INFINITY))
            }
        }
    }

    /// How a pile whose concrete has the modulus `eb_mpa` stands sideways, its head
    /// hinged. Weak soil under the head holds nothing; soil the report does not name is
    /// taken as the softest of the table. `None` when the whole pile is in weak soil.
    pub(crate) fn side(
        &self,
        ground: &[Stratum],
        side_mm: i64,
        (head_mm, tip_mm): (i64, i64),
        eb_mpa: f64,
    ) -> Option<PileSide> {
        let d = side_mm as f64 / 1000.0;
        let softest = self.k.clay.k[self.k.clay.k.len() - 1];
        let mut top = head_mm;
        for s in ground {
            if s.ground == Ground::Weak && s.top_mm <= top && s.bottom_mm > top {
                top = s.bottom_mm;
            }
        }
        if top >= tip_mm {
            return None;
        }
        let deep = self.k_depth.sides * d + self.k_depth.plus_m;
        // The share of the weight 2 (deep - z) / deep² above a depth z under the head.
        let share = |mm: i64| {
            let z = ((mm - top) as f64 / 1000.0).clamp(0.0, deep) / deep;
            z * (2.0 - z)
        };
        let mut k = 0.0;
        let mut covered = 0.0;
        for s in ground {
            let part = share(s.bottom_mm) - share(s.top_mm);
            let own = match &s.ground {
                Ground::Weak => 0.0,
                Ground::Unknown => softest,
                Ground::Firm { rows, e, .. } => Self::least(rows, |r| self.bed_row(r, *e)),
            };
            k += own * part;
            covered += part;
        }
        // Under the last stratum the borehole knows nothing.
        k += softest * (1.0 - covered).max(0.0);
        if k <= 0.0 {
            return None;
        }
        let w = &self.width;
        let width_m = if d >= w.large_from_m {
            d + w.large_plus_m
        } else {
            w.small_sides * d + w.small_plus_m
        };
        let ei = eb_mpa * 1000.0 * d * d * d * d / 12.0;
        let alpha = fifth_root(k * width_m / ei);
        let free = (top - head_mm) as f64 / 1000.0;
        let long = (tip_mm - top) as f64 / 1000.0;
        let (hh, hm, mm) = head(alpha * long);
        let shift = hh / (alpha * alpha * alpha * ei)
            + 2.0 * free * hm / (alpha * alpha * ei)
            + free * free * mm / (alpha * ei)
            + free * free * free / (3.0 * ei);
        Some(PileSide {
            k_kn_m4: k,
            width_m,
            alpha_per_m: alpha,
            free_m: free,
            fixed_m: free + (2.0 / alpha).min(long),
            long_m: long,
            head_kn_per_mm: 1.0 / shift / 1000.0,
        })
    }

    /// The factor of buckling for a length and a side; `None` where the table ends.
    pub(crate) fn buckling(&self, long_m: f64, side_mm: i64) -> Option<f64> {
        let slender = long_m * 1000.0 / side_mm as f64;
        let b = &self.body;
        (slender <= b.slender[b.slender.len() - 1]).then(|| line(&b.slender, &b.phi, slender))
    }

    /// The columns of the two tables a row takes, for the reference rows: under the tip
    /// `IL` within the table or the sand, along the shaft `IL`.
    pub(crate) fn columns(&self, r: &Row) -> (Option<f64>, f64) {
        let tip = match r {
            Row::Clay { il, .. } if self.holds_tip(r) => Some(il.max(self.tip.il[0])),
            _ => None,
        };
        (tip, self.shaft_column(r))
    }
}

#[cfg(test)]
mod tests {
    use super::{bent, fifth_root, head, line};

    fn near(a: f64, b: f64, share: f64) {
        assert!((a - b).abs() <= share * b, "{a} against {b}");
    }

    /// A long pile by the tables of the old codes (2.441, 1.621, 1.751); a short one is
    /// rigid and turns as the balance of forces says: 18 / x², 24 / x³, 36 / x⁴.
    #[test]
    fn the_head_moves_as_the_tables_and_the_balance_say() {
        let (hh, hm, mm) = head(4.0);
        near(hh, 2.441, 1e-3);
        near(hm, 1.621, 1e-3);
        near(mm, 1.751, 1e-3);
        assert_eq!(head(9.0), head(4.0));
        let x: f64 = 0.5;
        let (hh, hm, mm) = head(x);
        near(hh, 18.0 / (x * x), 1e-3);
        near(hm, 24.0 / (x * x * x), 1e-3);
        near(mm, 36.0 / (x * x * x * x), 1e-3);
    }

    /// The moments by the balance of the forces: along a long pile 0.77 of the force at its
    /// head by the unit of length, 1.3 deep, as the tables have it; along a rigid one, whose
    /// soil presses with 6 x (3 - 4 x) of the force at the share x of its length, as the sum of
    /// that says; a moment at the head is the largest there.
    #[test]
    fn a_pile_bends_as_the_tables_and_the_balance_say() {
        let (most, at) = bent(4.0, 1.0, 0.0);
        near(most, 0.77, 5e-3);
        near(at, 1.32, 2e-2);
        assert_eq!(bent(9.0, 1.0, 0.0), (most, at));
        let len: f64 = 0.4;
        let (mut shear, mut m, mut peak) = (1.0, 0.0, 0.0f64);
        for i in 0..100_000 {
            let x = (f64::from(i) + 0.5) * 1e-5;
            shear -= 6.0 * x * (3.0 - 4.0 * x) * 1e-5;
            m += shear * 1e-5;
            peak = peak.max(m);
        }
        near(bent(len, 1.0, 0.0).0, peak * len, 2e-3);
        assert_eq!(bent(4.0, 0.0, 1.0), (1.0, 0.0));
        // Both together are more than either, and less than their sum.
        let both = bent(4.0, 1.0, 1.0).0;
        assert!(both > 1.0 && both < 1.77, "{both}");
    }

    #[test]
    fn roots_and_lines() {
        near(fifth_root(243.0), 3.0, 1e-12);
        near(fifth_root(0.00032), 0.2, 1e-12);
        let (xs, ys) = ([1.0, 2.0, 4.0], [10.0, 20.0, 0.0]);
        for (x, y) in [
            (0.0, 10.0),
            (1.5, 15.0),
            (2.0, 20.0),
            (3.0, 10.0),
            (9.0, 0.0),
        ] {
            assert_eq!(line(&xs, &ys, x), y);
        }
    }
}
