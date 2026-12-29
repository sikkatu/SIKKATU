// SPDX-License-Identifier: AGPL-3.0-or-later
//! How long each bar of a house is, and of which bars of the shops it is cut (PR 5.3).
//!
//! Most bars may be a little longer than they have to be: an end in a support, a leg, the end of
//! a stirrup. So their lengths are chosen together with the way they are cut: round ones, as few
//! of them as there may be, and such that little of what is bought is left over. A whole house
//! is cut at once, not a beam after a beam: what is left of the bars of the columns goes into
//! the slabs.
//!
//! A bar of the shop is filled as well as it can be, the longest piece first: what sums the
//! others that are left make is found in one go for all of them, as bits of a number.

use std::collections::BTreeMap;

use crate::practice::practice;

/// Bars that are cut alike whatever length is chosen for them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Item {
    pub n: u32,
    /// The least and the most of its length, mm.
    pub from: f64,
    pub to: f64,
    /// Lengths are looked for at such steps.
    pub step: i64,
}

/// So many bars of the shop cut alike.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pattern {
    pub stock: i64,
    pub n: u32,
    /// The lengths of its pieces, the longest first, and how many of each.
    pub pieces: Vec<(i64, u32)>,
}

impl Pattern {
    /// What is left of each bar; a cut takes a little of it.
    pub fn left(&self) -> i64 {
        let used: i64 = self.pieces.iter().map(|(l, n)| l * i64::from(*n)).sum();
        self.stock - used
    }
}

/// The lengths of the items and how they are cut.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub lengths: Vec<i64>,
    pub patterns: Vec<Pattern>,
}

/// Lengths are counted in so many mm, and a cut takes as much.
const UNIT: i64 = 5;

/// The sums a row of bits stands for, moved up by `by` and joined to it.
fn join(had: &[u64], by: usize) -> Vec<u64> {
    let (words, bits) = (by / 64, by % 64);
    let mut out = had.to_vec();
    for i in words..had.len() {
        let low = had[i - words] << bits;
        let high = match bits > 0 && i > words {
            true => had[i - words - 1] >> (64 - bits),
            false => 0,
        };
        out[i] |= low | high;
    }
    out
}

/// The best way to fill `room` with some of the pieces `left`, `(size, count)`, the smaller
/// first: how many of each, the larger the better.
fn fill(left: &[(usize, u32)], room: usize) -> Vec<u32> {
    let mut out = vec![0; left.len()];
    let mut rows: Vec<(usize, u32)> = Vec::new();
    let mut sums: Vec<Vec<u64>> = vec![vec![0; room / 64 + 1]];
    sums[0][0] = 1;
    for (i, (size, count)) in left.iter().enumerate() {
        let mut most = (*count).min((room / size) as u32);
        let mut part = 1;
        while most > 0 {
            let k = part.min(most);
            sums.push(join(&sums[sums.len() - 1], k as usize * size));
            rows.push((i, k));
            (most, part) = (most - k, part * 2);
        }
    }
    let has = |s: &[u64], v: usize| s[v / 64] >> (v % 64) & 1 == 1;
    let last = &sums[sums.len() - 1];
    let Some(mut v) = (0..=room).rev().find(|v| has(last, *v)) else {
        return out;
    };
    for (n, (i, k)) in rows.iter().enumerate().rev() {
        let size = *k as usize * left[*i].0;
        if v >= size && has(&sums[n], v - size) {
            v -= size;
            out[*i] += k;
        }
    }
    out
}

/// Cuts pieces, `(length, count)`, of the bars of the shops.
fn pack(stock: &[i64], pieces: &BTreeMap<i64, u32>) -> Vec<Pattern> {
    let size = |l: i64| ((l + UNIT - 1) / UNIT + 1) as usize;
    let mut left: Vec<(i64, u32)> = pieces.iter().map(|(l, n)| (*l, *n)).collect();
    let mut out: Vec<Pattern> = Vec::new();
    while let Some((longest, count)) = left.pop() {
        let mut rest = left.clone();
        if count > 1 {
            rest.push((longest, count - 1));
        }
        let sizes: Vec<(usize, u32)> = rest.iter().map(|(l, n)| (size(*l), *n)).collect();
        let mut best: Option<(f64, Pattern)> = None;
        let fits = |s: &&i64| **s >= longest;
        let longer = stock
            .iter()
            .filter(fits)
            .chain(stock.last().filter(|s| **s < longest));
        for s in longer {
            let room = size(*s).saturating_sub(size(longest));
            let found = fill(&sizes, room);
            let mut pattern = Pattern {
                stock: *s,
                n: 0,
                pieces: vec![(longest, 1)],
            };
            for ((l, _), n) in rest.iter().zip(&found).rev().filter(|(_, n)| **n > 0) {
                match *l == longest {
                    true => pattern.pieces[0].1 += n,
                    false => pattern.pieces.push((*l, *n)),
                }
            }
            let waste = pattern.left() as f64 / *s as f64;
            if best.as_ref().is_none_or(|b| waste < b.0 - 1e-9) {
                best = Some((waste, pattern));
            }
        }
        let Some((_, mut pattern)) = best else {
            break;
        };
        left.push((longest, count));
        let of = |l: i64| left.iter().find(|p| p.0 == l).map_or(0, |p| p.1);
        let times = pattern.pieces.iter().map(|(l, n)| of(*l) / n);
        pattern.n = times.min().unwrap_or(1).max(1);
        for (l, n) in &pattern.pieces {
            if let Some(p) = left.iter_mut().find(|p| p.0 == *l) {
                p.1 -= (n * pattern.n).min(p.1);
            }
        }
        left.retain(|p| p.1 > 0);
        out.push(pattern);
    }
    out
}

/// What a way to cut costs in kilograms of steel, when a metre of the bar weighs `kg_m`.
fn price(patterns: &[Pattern], kg_m: f64) -> f64 {
    let own = &practice().cut;
    let bought: i64 = patterns.iter().map(|p| p.stock * i64::from(p.n)).sum();
    bought as f64 / 1000.0 * kg_m + own.pattern_kg * patterns.len() as f64
}

/// Lengths for bars of one thickness, and how they are cut of the bars `stock` of the shops, the
/// shorter first. `shape(i, length)` is the same for items that are bent alike at that length.
pub fn plan(stock: &[i64], kg_m: f64, items: &[Item], shape: impl Fn(usize, i64) -> u64) -> Plan {
    let own = &practice().cut;
    let ways: Vec<Vec<i64>> = items.iter().map(|i| i.lengths(stock)).collect();
    let mut now: Vec<i64> = ways.iter().map(|w| w[0]).collect();
    let cost = |now: &[i64]| -> (f64, Vec<Pattern>) {
        let mut pieces: BTreeMap<i64, u32> = BTreeMap::new();
        let mut kinds: Vec<(i64, u64)> = Vec::new();
        for (i, l) in now.iter().enumerate() {
            *pieces.entry(*l).or_default() += items[i].n;
            kinds.push((*l, shape(i, *l)));
        }
        kinds.sort_unstable();
        kinds.dedup();
        let patterns = pack(stock, &pieces);
        let all = price(&patterns, kg_m) + own.position_kg * kinds.len() as f64;
        (all, patterns)
    };
    let (mut least, mut patterns) = cost(&now);
    // The heavier first.
    let mut order: Vec<usize> = (0..items.len()).collect();
    let weight = |i: usize| f64::from(items[i].n) * items[i].from;
    order.sort_by(|a, b| weight(*b).total_cmp(&weight(*a)).then(a.cmp(b)));
    let mut tries = own.tries;
    loop {
        let before = least;
        for i in &order {
            for l in &ways[*i] {
                if *l == now[*i] || tries == 0 {
                    continue;
                }
                tries -= 1;
                let mut next = now.clone();
                next[*i] = *l;
                let (all, found) = cost(&next);
                if all < least - 1e-9 {
                    (least, patterns, now) = (all, found, next);
                }
            }
        }
        if tries == 0 || least > before - 0.5 {
            break;
        }
    }
    // One item alone gains nothing by the length of others when more of its own length stay: all of
    // a length together take the one next to it, and there is a position less.
    loop {
        let before = least;
        let mut there = now.clone();
        there.sort_unstable();
        there.dedup();
        for pair in there.windows(2) {
            for (from, to) in [(pair[1], pair[0]), (pair[0], pair[1])] {
                let of = |(l, item): (&i64, &Item)| match *l == from {
                    true => item.may(to).then_some(to),
                    false => Some(*l),
                };
                let next: Option<Vec<i64>> = now.iter().zip(items).map(of).collect();
                let Some(next) = next.filter(|n| *n != now) else {
                    continue;
                };
                let (all, found) = cost(&next);
                if all < least - 1e-9 {
                    (least, patterns, now) = (all, found, next);
                }
            }
        }
        if least > before - 1e-9 {
            break;
        }
    }
    Plan {
        lengths: now,
        patterns,
    }
}

impl Item {
    fn may(&self, l: i64) -> bool {
        l as f64 >= self.from - 0.01 && l as f64 <= self.to + 0.01
    }

    /// The lengths it may have: round ones, the shortest first, then parts of a whole bar and
    /// the shortest of all.
    fn lengths(&self, stock: &[i64]) -> Vec<i64> {
        let up = |step: i64| (self.from / step as f64 - 1e-6).ceil() as i64 * step;
        let mut out: Vec<i64> = (0..40).map(|i| up(self.step) + i * self.step).collect();
        for s in stock {
            out.extend((1..=8).map(|k| (s - UNIT * (k - 1)) / k / UNIT * UNIT));
        }
        out.push(up(10));
        out.push(up(UNIT));
        out.retain(|l| self.may(*l));
        if out.is_empty() {
            out.push(self.from.ceil() as i64);
        }
        out.dedup();
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pieces(of: &[(i64, u32)]) -> BTreeMap<i64, u32> {
        of.iter().copied().collect()
    }

    /// Seven pieces of 3 m, two of 2.5 and four of 1.2 fill three bars of 10 m but for the last.
    #[test]
    fn bars_are_filled() {
        let p = pack(&[10_000], &pieces(&[(3000, 7), (2400, 2), (1100, 4)]));
        let all = |l: i64| -> u32 {
            let of = p
                .iter()
                .flat_map(|q| q.pieces.iter().map(move |r| (r.0, r.1 * q.n)));
            of.filter(|r| r.0 == l).map(|r| r.1).sum()
        };
        assert_eq!([all(3000), all(2400), all(1100)], [7, 2, 4]);
        assert_eq!(p.iter().map(|q| q.n).sum::<u32>(), 4);
        // A cut takes 5 mm: two halves of a bar are a little shorter.
        let p = pack(&[10_000], &pieces(&[(5000, 2)]));
        assert_eq!(p.iter().map(|q| q.n).sum::<u32>(), 2);
        let p = pack(&[10_000], &pieces(&[(4995, 2)]));
        assert_eq!(p.iter().map(|q| q.n).sum::<u32>(), 1);
        // A whole one needs no cut; of two kinds of bars the one that fits is taken.
        let p = pack(&[10_000, 12_000], &pieces(&[(10_000, 3), (12_000, 1)]));
        assert_eq!(
            p.iter()
                .map(|q| (q.stock, q.n, q.left()))
                .collect::<Vec<_>>(),
            [(12_000, 1, 0), (10_000, 3, 0)]
        );
    }

    /// Five pieces of 6, 5, 4, 3 and 2 m of bars of 12 m, by hand: two bars, of which 1 m and 3 m
    /// are left, a sixth of what is bought.
    #[test]
    fn cutlist_hand_case() {
        let five = pieces(&[(6000, 1), (5000, 1), (4000, 1), (3000, 1), (2000, 1)]);
        let p = pack(&[12_000], &five);
        let left: Vec<i64> = p.iter().map(Pattern::left).collect();
        assert_eq!((p.len(), &left[..]), (2, &[1000, 3000][..]), "{p:?}");
        assert!(p.iter().all(|q| q.n == 1));
        let waste = left.iter().sum::<i64>() as f64 / 24_000.0 * 100.0;
        assert!((waste - 16.7).abs() < 0.05, "{waste}");
    }

    /// Bars that may be 3.22 to 3.4 m long become 3.33 m: a third of a bar.
    #[test]
    fn a_length_that_leaves_nothing() {
        let item = |n: u32, from: f64, to: f64| Item {
            n,
            from,
            to,
            step: 50,
        };
        let items = [item(30, 3220.0, 3400.0), item(10, 9700.0, 9800.0)];
        let p = plan(&[10_000], 0.888, &items, |_, _| 0);
        assert_eq!(p.lengths[0], 3250);
        let bought: u32 = p.patterns.iter().map(|q| q.n).sum();
        assert_eq!(bought, 20);
        // Two items that may be of one length are one position.
        let items = [item(3, 1210.0, 1420.0), item(2, 1330.0, 1500.0)];
        let p = plan(&[10_000], 0.888, &items, |_, _| 0);
        assert_eq!(p.lengths[0], p.lengths[1]);
        // So are two that can only go there together.
        let items = [(1010.0, 1060.0), (1010.0, 1060.0), (1060.0, 1090.0)];
        let items = items.map(|(from, to)| item(2, from, to));
        let p = plan(&[10_000], 0.888, &items, |_, _| 0);
        assert_eq!(p.lengths, [1060; 3]);
        // Unless they are bent in another way.
        let items = [item(3, 1210.0, 1420.0), item(2, 1330.0, 1500.0)];
        let p = plan(&[10_000], 0.888, &items, |i, _| i as u64);
        assert_eq!(p.lengths, [1250, 1350]);
    }
}
