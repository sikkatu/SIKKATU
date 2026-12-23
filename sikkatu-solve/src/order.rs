// SPDX-License-Identifier: AGPL-3.0-or-later
//! The order in which the joints are eliminated: the structure is cut in two again and again
//! by few joints, and the joints of a cut come after both of its sides. The storeys of a
//! house touch only at the columns and a floor is as wide as it is, so the matrices stay
//! small, and a house is solved in a moment.

use crate::scheme::V3;

/// A group of joints eliminated together. The groups stand in the order of elimination: what
/// a group touches is itself, groups before it and the groups it hangs from.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub joints: Vec<usize>,
    /// The next cut up.
    pub above: Option<usize>,
}

/// Groups of so few joints are not cut any more.
const SMALL: usize = 10;
/// Neither side of a cut is less than this share of the joints, if any cut leaves so much.
const FAIR: usize = 5;

/// The groups for joints at `at`, where `near[j]` are the joints an element joins to `j`.
pub fn dissect(at: &[V3], near: &[Vec<usize>]) -> Vec<Group> {
    let mut groups = Vec::new();
    let mut inside = vec![usize::MAX; at.len()];
    let mut stamp = 0;
    let all: Vec<usize> = (0..at.len()).collect();
    let mut cutter = Cutter {
        at,
        near,
        inside: &mut inside,
        stamp: &mut stamp,
        groups: &mut groups,
    };
    if !at.is_empty() {
        cutter.cut(all);
    }
    groups
}

struct Cutter<'a> {
    at: &'a [V3],
    near: &'a [Vec<usize>],
    /// The number of the part a joint was last seen in.
    inside: &'a mut [usize],
    stamp: &'a mut usize,
    groups: &'a mut Vec<Group>,
}

impl Cutter<'_> {
    /// Puts the groups of `part` and returns the last of them.
    fn cut(&mut self, part: Vec<usize>) -> usize {
        if part.len() > SMALL {
            if let Some((left, right, middle)) = self.best(&part) {
                let below: Vec<usize> = [left, right]
                    .into_iter()
                    .filter(|p| !p.is_empty())
                    .map(|p| self.cut(p))
                    .collect();
                let me = self.push(middle);
                for g in below {
                    self.groups[g].above = Some(me);
                }
                return me;
            }
        }
        self.push(part)
    }

    fn push(&mut self, joints: Vec<usize>) -> usize {
        self.groups.push(Group {
            joints,
            above: None,
        });
        self.groups.len() - 1
    }

    /// The cut across one of the axes with the fewest joints for the smaller of its sides.
    fn best(&mut self, part: &[usize]) -> Option<(Vec<usize>, Vec<usize>, Vec<usize>)> {
        *self.stamp += 1;
        let stamp = *self.stamp;
        for &j in part {
            self.inside[j] = stamp;
        }
        let n = part.len();
        // By rank: a fair cut before an unfair one, then the least joints for its size.
        let mut best: Option<((bool, f64), usize, f64)> = None;
        for axis in 0..3 {
            let place = |j: usize| self.at[j][axis];
            let mut lines: Vec<f64> = part.iter().map(|&j| place(j)).collect();
            lines.sort_by(f64::total_cmp);
            lines.dedup();
            if lines.len() < 2 {
                continue;
            }
            let line = |v: f64| lines.partition_point(|x| *x < v);
            // Up to each line: the joints there, and those of them that touch what is beyond.
            let mut count = vec![0usize; lines.len() + 1];
            let mut touch = vec![0i64; lines.len() + 1];
            for &j in part {
                let from = line(place(j));
                count[from] += 1;
                let far = self.near[j]
                    .iter()
                    .filter(|&&k| self.inside[k] == stamp)
                    .map(|&k| line(place(k)))
                    .max()
                    .unwrap_or(from);
                if far > from {
                    touch[from] += 1;
                    touch[far] -= 1;
                }
            }
            let (mut left, mut middle) = (0usize, 0i64);
            for i in 0..lines.len() - 1 {
                left += count[i];
                middle += touch[i];
                let m = middle.max(0) as usize;
                let small = (left - m).min(n - left);
                if small == 0 {
                    continue;
                }
                let rank = (small * FAIR < n, (m + 1) as f64 / small as f64);
                let better = best
                    .is_none_or(|(r, _, _)| rank.0.cmp(&r.0).then(rank.1.total_cmp(&r.1)).is_lt());
                if better {
                    best = Some((rank, axis, lines[i]));
                }
            }
        }
        let (_, axis, upto) = best?;
        let place = |j: usize| self.at[j][axis];
        let (mut left, mut right, mut middle) = (Vec::new(), Vec::new(), Vec::new());
        for &j in part {
            let beyond = |k: &&usize| self.inside[**k] == stamp && place(**k) > upto;
            if place(j) > upto {
                right.push(j);
            } else if self.near[j].iter().any(|k| beyond(&k)) {
                middle.push(j);
            } else {
                left.push(j);
            }
        }
        // Two parts that do not touch at all: any joint may stand between them.
        if middle.is_empty() {
            middle.push(right.pop()?);
        }
        Some((left, right, middle))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A floor of `n` by `n` joints, each touching the eight around it.
    fn floor(n: usize) -> (Vec<V3>, Vec<Vec<usize>>) {
        let at = (0..n * n)
            .map(|k| [(k % n) as f64, (k / n) as f64, 0.0])
            .collect();
        let near = (0..n * n)
            .map(|k| {
                let (x, y) = ((k % n) as i64, (k / n) as i64);
                let mut v = Vec::new();
                for (dx, dy) in (-1..=1).flat_map(|a| (-1..=1).map(move |b| (a, b))) {
                    let (a, b) = (x + dx, y + dy);
                    let inside = (0..n as i64).contains(&a) && (0..n as i64).contains(&b);
                    if inside && (dx, dy) != (0, 0) {
                        v.push(b as usize * n + a as usize);
                    }
                }
                v
            })
            .collect();
        (at, near)
    }

    fn holds(at: &[V3], near: &[Vec<usize>]) -> Vec<Group> {
        let groups = dissect(at, near);
        let mut of = vec![usize::MAX; at.len()];
        for (g, group) in groups.iter().enumerate() {
            assert!(
                group.above.is_none_or(|a| a > g),
                "a cut comes after its sides"
            );
            for &j in &group.joints {
                assert_eq!(of[j], usize::MAX, "joint {j} twice");
                of[j] = g;
            }
        }
        assert!(of.iter().all(|g| *g != usize::MAX), "a joint left out");
        // What a joint touches is in its group or on the way up from the earlier of the two.
        for (j, near) in near.iter().enumerate() {
            for &k in near {
                let (low, high) = (of[j].min(of[k]), of[j].max(of[k]));
                let mut g = low;
                while g < high {
                    g = groups[g].above.expect("the way up ends too early");
                }
                assert_eq!(g, high, "joints {j} and {k}");
            }
        }
        groups
    }

    #[test]
    fn a_floor_is_cut_by_its_lines() {
        let (at, near) = floor(20);
        let groups = holds(&at, &near);
        assert_eq!(groups.last().unwrap().joints.len(), 20);
        let (at, near) = floor(3);
        assert_eq!(holds(&at, &near).len(), 1);
        assert!(dissect(&[], &[]).is_empty());
    }

    #[test]
    fn storeys_are_cut_at_the_columns() {
        let n = 12;
        let (mut at, mut near) = floor(n);
        let (above, others) = floor(n);
        at.extend(above.iter().map(|p| [p[0], p[1], 3.0]));
        near.extend(others.iter().map(|v| v.iter().map(|k| k + n * n).collect()));
        let corners = [0, n - 1, n * n - 1, n * (n - 1)];
        for c in corners {
            near[c].push(c + n * n);
            near[c + n * n].push(c);
        }
        let groups = holds(&at, &near);
        let mut top = groups.last().unwrap().joints.clone();
        top.sort();
        let mut want = corners.to_vec();
        want.sort();
        assert_eq!(top, want);
    }

    #[test]
    fn parts_that_do_not_touch() {
        let at: Vec<V3> = (0..40).map(|k| [k as f64, 0.0, 0.0]).collect();
        holds(&at, &vec![Vec::new(); 40]);
    }
}
