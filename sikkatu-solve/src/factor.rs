// SPDX-License-Identifier: AGPL-3.0-or-later
//! The equations of the structure and their solution by the method of Cholesky, front by
//! front: each group of joints ([`crate::order`]) gathers the elements and the remains of the
//! groups below it in a small dense matrix, eliminates its own joints and hands the rest up.
//!
//! The same elimination of a matrix that is not above zero counts what is below it
//! ([`below_zero`]): as many of its own values as there are pivots below zero, by the law of
//! inertia. So one knows how many forms of vibration a structure has under a frequency without
//! looking for them ([`crate::modes`], PR 6.1).
//!
//! Every operation is a plain sum or product of IEEE doubles in a fixed order, so the answer
//! has the same bits on every machine.

use crate::order::{dissect, Group};
use crate::scheme::V3;

/// A square matrix of an element with the numbers of its freedoms.
pub struct Element {
    pub at: Vec<usize>,
    /// By columns; both halves are given.
    pub k: Vec<f64>,
}

/// The freedoms nothing holds: the joint and which of its six.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Loose {
    pub joint: usize,
    pub freedom: usize,
}

/// One group after its elimination.
struct Front {
    /// The unknowns of the group, then those it leaves to the groups above.
    at: Vec<usize>,
    own: usize,
    /// The columns of the group: `own` columns of `at.len()` rows.
    l: Vec<f64>,
}

/// The factor of the matrix of a structure.
pub struct Factor {
    /// The number of an unknown by joint and freedom; `None` where a support holds it.
    pub number: Vec<[Option<usize>; 6]>,
    pub unknowns: usize,
    fronts: Vec<Front>,
}

/// What is left of a stiffness when all it holds has moved away, in shares of what it was:
/// below this nothing holds it but the noise of the sums.
const NOTHING: f64 = 1e-11;
/// Columns taken together.
const BLOCK: usize = 32;

/// The numbers of the unknowns, how many of them there are, and how many pivots were below zero.
type Counted = (Vec<[Option<usize>; 6]>, usize, usize);

impl Factor {
    /// `held` says what the supports hold; `elements` number the freedoms as six for each
    /// joint in turn.
    pub fn new(at: &[V3], held: &[[bool; 6]], elements: &[Element]) -> Result<Factor, Loose> {
        let mut fronts = Vec::new();
        let (number, unknowns, _) = eliminated(at, held, elements, None, &mut |f| fronts.push(f))?;
        Ok(Factor {
            number,
            unknowns,
            fronts,
        })
    }

    /// Solves for one right side, in place.
    pub fn solve(&self, x: &mut [f64]) {
        let mut part = Vec::new();
        for f in &self.fronts {
            let m = f.at.len();
            part.clear();
            part.extend(f.at.iter().map(|&u| x[u]));
            for j in 0..f.own {
                let column = &f.l[j * m..(j + 1) * m];
                let v = part[j] / column[j];
                part[j] = v;
                for (p, l) in part[j + 1..].iter_mut().zip(&column[j + 1..]) {
                    *p -= l * v;
                }
            }
            for (&u, v) in f.at.iter().zip(&part) {
                x[u] = *v;
            }
        }
        for f in self.fronts.iter().rev() {
            let m = f.at.len();
            part.clear();
            part.extend(f.at.iter().map(|&u| x[u]));
            for j in (0..f.own).rev() {
                let column = &f.l[j * m..(j + 1) * m];
                let mut v = part[j];
                for (p, l) in part[j + 1..].iter().zip(&column[j + 1..]) {
                    v -= l * p;
                }
                part[j] = v / column[j];
            }
            for (&u, v) in f.at[..f.own].iter().zip(&part) {
                x[u] = *v;
            }
        }
    }

    /// The numbers kept of the matrix.
    pub fn size(&self) -> usize {
        self.fronts.iter().map(|f| f.l.len()).sum()
    }
}

/// How many of its own values the matrix of `elements` has below zero once `less` is taken from
/// the three shifts of each joint. The error is the freedom at which nothing is left to tell
/// the sign by: the matrix has one of its own values at zero, or too near it.
pub fn below_zero(
    at: &[V3],
    held: &[[bool; 6]],
    elements: &[Element],
    less: &[f64],
) -> Result<usize, Loose> {
    eliminated(at, held, elements, Some(less), &mut |_| {}).map(|(_, _, below)| below)
}

/// Eliminates group after group; `done` gets each front. With `less` the pivots may be below
/// zero.
fn eliminated(
    at: &[V3],
    held: &[[bool; 6]],
    elements: &[Element],
    less: Option<&[f64]>,
    done: &mut dyn FnMut(Front),
) -> Result<Counted, Loose> {
    let mut near: Vec<Vec<usize>> = vec![Vec::new(); at.len()];
    for e in elements {
        let mut joints: Vec<usize> = e.at.iter().map(|q| q / 6).collect();
        joints.sort_unstable();
        joints.dedup();
        for &a in &joints {
            near[a].extend(joints.iter().filter(|b| **b != a));
        }
    }
    for v in &mut near {
        v.sort_unstable();
        v.dedup();
    }
    let groups = dissect(at, &near);
    let mut number = vec![[None; 6]; at.len()];
    let mut who = Vec::new();
    let mut group_of = vec![0; at.len()];
    for (g, group) in groups.iter().enumerate() {
        for &j in &group.joints {
            group_of[j] = g;
            for c in 0..6 {
                if !held[j][c] {
                    number[j][c] = Some(who.len());
                    who.push(Loose {
                        joint: j,
                        freedom: c,
                    });
                }
            }
        }
    }
    // What each unknown is held by before anything moves.
    let mut whole = vec![0.0f64; who.len()];
    let mut mine: Vec<Vec<&Element>> = vec![Vec::new(); groups.len()];
    for e in elements {
        let n = e.at.len();
        let mut first = groups.len();
        for (i, q) in e.at.iter().enumerate() {
            if let Some(u) = number[q / 6][q % 6] {
                whole[u] += e.k[i * n + i];
                first = first.min(group_of[q / 6]);
            }
        }
        if first < groups.len() {
            mine[first].push(e);
        }
    }
    let borders = borders(&groups, &group_of, &near);
    let mut below = 0;
    // The remains of a group wait for the group above it.
    let mut waiting: Vec<Vec<(Vec<usize>, Vec<f64>)>> = Vec::new();
    waiting.resize_with(groups.len(), Vec::new);
    let mut place = vec![usize::MAX; who.len()];
    for (g, group) in groups.iter().enumerate() {
        let unknowns = |j: &usize| number[*j].iter().flatten().copied().collect::<Vec<_>>();
        let mut rows: Vec<usize> = group.joints.iter().flat_map(unknowns).collect();
        let own = rows.len();
        rows.extend(borders[g].iter().flat_map(unknowns));
        let m = rows.len();
        for (i, &u) in rows.iter().enumerate() {
            place[u] = i;
        }
        let mut a = vec![0.0; m * m];
        for e in &mine[g] {
            let n = e.at.len();
            let to: Vec<Option<usize>> =
                e.at.iter()
                    .map(|q| number[q / 6][q % 6].map(|u| place[u]))
                    .collect();
            for (c, to_c) in to.iter().enumerate() {
                let Some(to_c) = *to_c else { continue };
                for (r, to_r) in to.iter().enumerate() {
                    if let Some(to_r) = *to_r {
                        if to_r >= to_c {
                            a[to_c * m + to_r] += e.k[c * n + r];
                        }
                    }
                }
            }
        }
        for (from, rest) in std::mem::take(&mut waiting[g]) {
            let n = from.len();
            for (c, &u) in from.iter().enumerate() {
                let to_c = place[u];
                for (r, &v) in from.iter().enumerate().skip(c) {
                    let to_r = place[v];
                    let (lo, hi) = (to_c.min(to_r), to_c.max(to_r));
                    a[lo * m + hi] += rest[c * n + r];
                }
            }
        }
        if let Some(less) = less {
            for &j in &group.joints {
                for u in number[j][..3].iter().flatten() {
                    a[place[*u] * (m + 1)] -= less[j];
                }
            }
        }
        below += eliminate(&mut a, m, own, |j| whole[rows[j]], less.is_some())
            .map_err(|j| who[rows[j]])?;
        if let Some(up) = group.above.filter(|_| m > own) {
            let n = m - own;
            let mut rest = vec![0.0; n * n];
            for c in 0..n {
                let from = (own + c) * m + own;
                rest[c * n + c..(c + 1) * n].copy_from_slice(&a[from + c..from + n]);
            }
            waiting[up].push((rows[own..].to_vec(), rest));
        }
        a.truncate(own * m);
        done(Front {
            at: rows,
            own,
            l: a,
        });
    }
    Ok((number, who.len(), below))
}

/// The joints of later groups each group leaves its remains to, in the order of elimination.
fn borders(groups: &[Group], group_of: &[usize], near: &[Vec<usize>]) -> Vec<Vec<usize>> {
    let mut out: Vec<Vec<usize>> = vec![Vec::new(); groups.len()];
    let mut below: Vec<Vec<usize>> = vec![Vec::new(); groups.len()];
    for (g, group) in groups.iter().enumerate() {
        let mut border: Vec<usize> = group
            .joints
            .iter()
            .flat_map(|&j| near[j].iter().copied())
            .chain(std::mem::take(&mut below[g]))
            .filter(|&k| group_of[k] > g)
            .collect();
        border.sort_unstable_by_key(|&k| (group_of[k], k));
        border.dedup();
        if let Some(up) = group.above {
            below[up].extend(&border);
        }
        out[g] = border;
    }
    out
}

/// Eliminates the first `own` of the `m` unknowns of a symmetric matrix kept by its lower
/// half, by columns, and says how many of the pivots were below zero: `any` lets them be. A
/// column is over the root of the size of its pivot and has its sign, which goes with it into
/// every column after it. The error is the unknown that nothing holds.
fn eliminate(
    a: &mut [f64],
    m: usize,
    own: usize,
    whole: impl Fn(usize) -> f64,
    any: bool,
) -> Result<usize, usize> {
    let mut below = 0;
    let mut from = 0;
    while from < own {
        let to = (from + BLOCK).min(own);
        let mut signs = [1.0; BLOCK];
        let (_, rest) = a.split_at_mut(from * m);
        let (block, after) = rest.split_at_mut((to - from) * m);
        for j in from..to {
            let (done, open) = block.split_at_mut((j + 1 - from) * m);
            let column = &mut done[(j - from) * m..];
            let left = if any { column[j].abs() } else { column[j] };
            if left.is_nan() || left <= whole(j) * NOTHING {
                return Err(j);
            }
            let sign = if column[j] < 0.0 { -1.0 } else { 1.0 };
            signs[j - from] = sign;
            below += usize::from(sign < 0.0);
            let root = sign * left.sqrt();
            for v in &mut column[j..] {
                *v /= root;
            }
            for (i, next) in open.chunks_exact_mut(m).enumerate() {
                let c = j + 1 + i;
                let f = sign * column[c];
                for (v, l) in next[c..].iter_mut().zip(&column[c..]) {
                    *v -= f * l;
                }
            }
        }
        // The columns after the block take its columns four at a time.
        for (i, next) in after.chunks_exact_mut(m).enumerate() {
            let c = to + i;
            let next = &mut next[c..];
            let mut fours = block.chunks_exact(4 * m);
            for (four, s) in (&mut fours).zip(signs.as_chunks::<4>().0) {
                let (l0, four) = four.split_at(m);
                let (l1, four) = four.split_at(m);
                let (l2, l3) = four.split_at(m);
                let (f0, f1, f2, f3) = (s[0] * l0[c], s[1] * l1[c], s[2] * l2[c], s[3] * l3[c]);
                let rows = l0[c..]
                    .iter()
                    .zip(&l1[c..])
                    .zip(l2[c..].iter().zip(&l3[c..]));
                for (v, ((a, b), (d, e))) in next.iter_mut().zip(rows) {
                    *v -= f0 * a + f1 * b + f2 * d + f3 * e;
                }
            }
            let last = (to - from) / 4 * 4;
            for (l, s) in fours.remainder().chunks_exact(m).zip(&signs[last..]) {
                let f = s * l[c];
                for (v, l) in next.iter_mut().zip(&l[c..]) {
                    *v -= f * l;
                }
            }
        }
        from = to;
    }
    Ok(below)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A chain of springs along X between `n` joints, the first tied to the ground.
    fn chain(n: usize, k: f64) -> (Vec<V3>, Vec<[bool; 6]>, Vec<Element>) {
        let at = (0..n).map(|i| [i as f64, 0.0, 0.0]).collect();
        let held = (0..n)
            .map(|i| [i == 0, true, true, true, true, true])
            .collect();
        let elements = (1..n)
            .map(|i| Element {
                at: vec![6 * (i - 1), 6 * i],
                k: vec![k, -k, -k, k],
            })
            .collect();
        (at, held, elements)
    }

    #[test]
    fn a_chain_of_springs() {
        let (at, held, elements) = chain(200, 3.0);
        let f = Factor::new(&at, &held, &elements).unwrap();
        assert_eq!(f.unknowns, 199);
        let mut x = vec![0.0; 199];
        x[f.number[199][0].unwrap()] = 6.0;
        f.solve(&mut x);
        for i in 1..200 {
            let u = x[f.number[i][0].unwrap()];
            assert!((u - 2.0 * i as f64).abs() < 1e-9, "joint {i}: {u}");
        }
    }

    /// The own values of such a chain of `n` joints that move are known:
    /// 4 k sin²((2i - 1) π / (2 (2n + 1))). Between every two of them as many are counted below
    /// as there are.
    #[test]
    fn the_own_values_of_a_chain_are_counted() {
        let (n, k) = (60, 3.0);
        let (at, held, elements) = chain(n + 1, k);
        let own = |i: usize| {
            let s = libm::sin((2 * i - 1) as f64 * std::f64::consts::PI / (4 * n + 2) as f64);
            4.0 * k * s * s
        };
        let count = |v: f64| below_zero(&at, &held, &elements, &vec![v; n + 1]);
        assert_eq!(count(0.5 * own(1)), Ok(0));
        for i in 1..n {
            assert_eq!(count((own(i) + own(i + 1)) / 2.0), Ok(i));
        }
        assert_eq!(count(4.0 * k), Ok(n));
        // On one of them there is nothing to tell by.
        let (at, held, elements) = chain(2, k);
        let e = below_zero(&at, &held, &elements, &[k; 2]).unwrap_err();
        assert_eq!((e.joint, e.freedom), (1, 0));
    }

    #[test]
    fn what_nothing_holds_has_a_name() {
        let (at, mut held, elements) = chain(30, 3.0);
        held[0][0] = false;
        let e = Factor::new(&at, &held, &elements).err().unwrap();
        assert_eq!(e.freedom, 0);
        held[0][0] = true;
        held[7][2] = false;
        let e = Factor::new(&at, &held, &elements).err().unwrap();
        assert_eq!((e.joint, e.freedom), (7, 2));
    }

    /// Against the elimination without groups, on a full matrix.
    #[test]
    fn groups_give_what_the_whole_matrix_gives() {
        let n = 40;
        let at: Vec<V3> = (0..n)
            .map(|i| [(i % 8) as f64, (i / 8) as f64, 0.0])
            .collect();
        let held = vec![[false, false, true, true, true, true]; n];
        let mut elements = Vec::new();
        for i in 0..n {
            for j in [i + 1, i + 8] {
                if j >= n || (j == i + 1 && i % 8 == 7) {
                    continue;
                }
                let v = 1.0 + ((i * 7 + j * 3) % 5) as f64;
                let b = [v, 0.3 * v, -v, -0.3 * v];
                let k = b
                    .iter()
                    .flat_map(|x| b.iter().map(move |y| x * y / v))
                    .collect();
                elements.push(Element {
                    at: vec![6 * i, 6 * i + 1, 6 * j, 6 * j + 1],
                    k,
                });
            }
            let mut k = vec![0.0; 4];
            (k[0], k[3]) = (0.5, 0.7);
            elements.push(Element {
                at: vec![6 * i, 6 * i + 1],
                k,
            });
        }
        let f = Factor::new(&at, &held, &elements).unwrap();
        let mut a = vec![0.0; 80 * 80];
        for e in &elements {
            let u: Vec<usize> = e.at.iter().map(|q| 2 * (q / 6) + q % 6).collect();
            for (c, uc) in u.iter().enumerate() {
                for (r, ur) in u.iter().enumerate() {
                    a[uc * 80 + ur] += e.k[c * u.len() + r];
                }
            }
        }
        let whole = a.clone();
        assert_eq!(
            eliminate(&mut a, 80, 80, |j| whole[j * 80 + j], false),
            Ok(0)
        );
        // With a part of the diagonal taken away, some of the pivots are below zero: as many in
        // groups, in blocks and one by one.
        let mut seen = Vec::new();
        for v in [0.1, 0.9, 2.3, 4.1, 7.7, 13.0, 90.0] {
            let mut b = whole.clone();
            (0..80).for_each(|j| b[j * 81] -= v);
            let mut c = b.clone();
            let mut one = 0;
            for j in 0..80 {
                let column = c[j * 80..(j + 1) * 80].to_vec();
                one += usize::from(column[j] < 0.0);
                for i in j + 1..80 {
                    for (r, l) in column.iter().enumerate().skip(i) {
                        c[i * 80 + r] -= column[i] * l / column[j];
                    }
                }
            }
            let blocks = eliminate(&mut b, 80, 80, |j| whole[j * 80 + j], true);
            let groups = below_zero(&at, &held, &elements, &vec![v; n]);
            assert_eq!((blocks, groups), (Ok(one), Ok(one)), "{v}");
            seen.push(one);
        }
        assert!(seen.windows(2).all(|w| w[0] < w[1]), "{seen:?}");
        assert_eq!((seen[0], seen[6]), (0, 80));
        let load = |i: usize| ((i * 13) % 7) as f64 - 2.0;
        let mut x: Vec<f64> = vec![0.0; 80];
        for i in 0..80 {
            x[f.number[i / 2][i % 2].unwrap()] = load(i);
        }
        f.solve(&mut x);
        // The residual by the whole matrix.
        for r in 0..80 {
            let ax: f64 = (0..80)
                .map(|c| whole[c * 80 + r] * x[f.number[c / 2][c % 2].unwrap()])
                .sum();
            assert!((ax - load(r)).abs() < 1e-10, "row {r}: {ax}");
        }
    }
}
