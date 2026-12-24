// SPDX-License-Identifier: AGPL-3.0-or-later
//! Few kinds for many parts (PR 5.2). A house where every column has bars of its own takes a
//! little less steel and far more care: each kind is one more drawing, one more bundle on the
//! site and one more way to mix them up. So every kind has a price, and what is looked for is
//! the least of all: of the parts and of the kinds together.

/// The most kinds every choice of which is tried.
const TRIED: usize = 4;

/// For every item one of the options so that the prices of the items and `each` for every
/// option in use are the least together. `costs` has for every item the price of each option,
/// none where the option does not fit it. None when an item fits no option.
///
/// Of up to four kinds the choice is the best there is: all are tried.
pub fn fewest(costs: &[Vec<Option<f64>>], each: f64) -> Option<Vec<usize>> {
    let options = costs.iter().map(Vec::len).max().unwrap_or(0);
    let price = |i: usize, k: usize| costs[i].get(k).copied().flatten();
    if (0..costs.len()).any(|i| (0..options).all(|k| price(i, k).is_none())) {
        return None;
    }
    // Each item with the cheapest option of a set, and what all of it costs.
    let with = |set: &[usize]| -> Option<(f64, Vec<usize>)> {
        let mut total = each * set.len() as f64;
        let mut to = Vec::with_capacity(costs.len());
        for i in 0..costs.len() {
            let mut best: Option<(f64, usize)> = None;
            for &k in set {
                if let Some(c) = price(i, k).filter(|c| best.is_none_or(|b| *c < b.0)) {
                    best = Some((c, k));
                }
            }
            let (c, k) = best?;
            total += c;
            to.push(k);
        }
        Some((total, to))
    };
    // Every item its own best, and then kinds are given up one by one while it pays: the way
    // out when four kinds are too few.
    let mut set: Vec<usize> = (0..options)
        .filter(|&k| {
            (0..costs.len()).any(|i| {
                let own = price(i, k);
                own.is_some() && (0..options).all(|o| price(i, o).is_none_or(|c| own <= Some(c)))
            })
        })
        .collect();
    let mut best = with(&set)?;
    loop {
        let fewer = (0..set.len()).filter_map(|j| {
            let less: Vec<usize> = (0..set.len()).filter(|i| *i != j).map(|i| set[i]).collect();
            with(&less).map(|w| (w, less))
        });
        let next = fewer.min_by(|a, b| a.0 .0.total_cmp(&b.0 .0));
        match next.filter(|n| n.0 .0 <= best.0) {
            Some((w, less)) => (best, set) = (w, less),
            None => break,
        }
    }
    // All the sets of up to four.
    let mut stack: Vec<Vec<usize>> = (0..options).map(|k| vec![k]).collect();
    while let Some(s) = stack.pop() {
        if let Some(w) = with(&s) {
            // Of two that cost the same, the one of fewer kinds, then the first.
            let kinds = |to: &Vec<usize>| {
                let mut k = to.clone();
                k.sort_unstable();
                k.dedup();
                k
            };
            let (now, had) = (kinds(&w.1), kinds(&best.1));
            if (w.0, now.len(), &now) < (best.0, had.len(), &had) {
                best = w;
            }
        }
        if s.len() < TRIED {
            let from = s[s.len() - 1] + 1;
            stack.extend((from..options).map(|k| s.iter().chain([&k]).copied().collect()));
        }
    }
    Some(best.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Three light columns and one heavy: two kinds pay when a kind is cheap, one when it is
    /// dear.
    #[test]
    fn a_kind_pays_or_does_not() {
        let light = vec![Some(10.0), Some(16.0)];
        let heavy = vec![None, Some(16.0)];
        let all = [light.clone(), light.clone(), light, heavy];
        assert_eq!(fewest(&all, 5.0), Some(vec![0, 0, 0, 1]));
        assert_eq!(fewest(&all, 30.0), Some(vec![1, 1, 1, 1]));
        assert_eq!(fewest(&all[..3], 30.0), Some(vec![0, 0, 0]));
        assert_eq!(fewest(&[vec![None, None]], 1.0), None);
        assert_eq!(fewest(&[], 1.0), Some(vec![]));
    }

    /// Six items that each need their own: more than four kinds, and still an answer.
    #[test]
    fn more_kinds_than_are_tried() {
        let own = |i: usize| (0..6).map(|k| (k == i).then_some(1.0)).collect::<Vec<_>>();
        let all: Vec<_> = (0..6).map(own).collect();
        assert_eq!(fewest(&all, 9.0), Some(vec![0, 1, 2, 3, 4, 5]));
    }

    /// No other choice costs less, whatever the prices.
    #[test]
    fn the_least_of_all() {
        let mut seed = 7u64;
        let mut next = || {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            (seed >> 33) as f64 / (1u64 << 31) as f64
        };
        for _ in 0..60 {
            let costs: Vec<Vec<Option<f64>>> = (0..5)
                .map(|_| {
                    (0..4)
                        .map(|k| (k == 3 || next() > 0.3).then(&mut next))
                        .collect()
                })
                .collect();
            let of = |to: &[usize]| -> Option<f64> {
                let mut kinds = to.to_vec();
                kinds.sort_unstable();
                kinds.dedup();
                let sum: Option<f64> = to.iter().zip(&costs).map(|(k, c)| c[*k]).sum();
                sum.map(|s| s + 0.4 * kinds.len() as f64)
            };
            let found = of(&fewest(&costs, 0.4).unwrap()).unwrap();
            for code in 0..1024usize {
                let to: Vec<usize> = (0..5).map(|i| code >> (2 * i) & 3).collect();
                assert!(of(&to).is_none_or(|c| c >= found - 1e-12), "{to:?}");
            }
        }
    }
}
