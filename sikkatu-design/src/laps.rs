// SPDX-License-Identifier: AGPL-3.0-or-later
//! Where a bar is lapped that is longer than any the shops have (PR 5.3).
//!
//! Of two bars side by side one is cut into the same pieces as the other and turned end for end:
//! their laps are then in two places, as far from the two ends of the line, and the pieces are of
//! two kinds and not of four. The two places are looked for together: where the bars are needed
//! the least, and where little of the bars of the shops is left over.

use crate::practice::{kg_m, practice};

/// Where the pieces of a bar end: the first one goes to `ends[0]`, every next one begins `lap`
/// before the end of the one before it.
#[derive(Clone, Debug, PartialEq)]
pub struct Pieces {
    pub ends: Vec<f64>,
    pub lap: f64,
}

/// A bar that is too long.
pub struct TooLong<'t> {
    pub d: i64,
    /// From where to where it goes, and how much longer it is at each of its ends than that:
    /// what is bent there.
    pub from: f64,
    pub to: f64,
    pub extra: [f64; 2],
    pub lap: f64,
    /// The middles of two laps in one place are nearer to each other than this.
    pub place: f64,
    /// How long the bars of the shops are, the shorter first.
    pub stock: &'t [i64],
}

/// What a lap costs that is not to be there.
pub const NEVER: f64 = 100.0;

impl TooLong<'_> {
    /// The best pieces; `wrong` says what is wrong with a lap from one place to another, in
    /// kilograms of steel.
    pub fn pieces(&self, wrong: impl Fn(f64, f64) -> f64) -> Pieces {
        let own = &practice().bars;
        let (from, to, lap) = (self.from, self.to, self.lap);
        let stock: Vec<f64> = self.stock.iter().map(|v| *v as f64).collect();
        let most = stock[stock.len() - 1];
        // What is bought for a piece when the rest of the bar is cut into others like it.
        let bought = |piece: f64| {
            let of = stock.iter().filter(|s| **s >= piece);
            of.map(|s| s / (s / piece).floor())
                .fold(f64::INFINITY, f64::min)
        };
        // What is bent at the one end of this bar is at the other end of the one beside it: where
        // one of them has more, that piece is so much longer there.
        let [a, b] = self.extra;
        let more = [(b - a).max(0.0), (a - b).max(0.0)];
        let mut best: Option<(f64, Vec<f64>)> = None;
        let mut first = most;
        while first > 2.0 * lap {
            if first + more[0] > most {
                first -= own.round_mm;
                continue;
            }
            let mut ends = vec![from + first - self.extra[0]];
            let rest = |ends: &[f64]| to + self.extra[1] - (ends[ends.len() - 1] - lap);
            while rest(&ends) > most && ends.len() < 9 {
                ends.push(ends[ends.len() - 1] - lap + most);
            }
            let last = rest(&ends);
            if last + more[1] <= most && last >= 2.0 * lap {
                let count = ends.len() as f64;
                let long = bought(first) + (count - 1.0) * most + bought(last);
                let mut price = kg_m(self.d as f64) * long / 1000.0 + count * own.lap_kg;
                for e in &ends {
                    price += wrong(e - lap, *e) + wrong(from + to - e, from + to - e + lap);
                    let middle = |e: f64| e - lap / 2.0;
                    let near = |o: &f64| (from + to - middle(*o) - middle(*e)).abs() < self.place;
                    price += if ends.iter().any(near) { NEVER } else { 0.0 };
                }
                if best.as_ref().is_none_or(|b| price < b.0) {
                    best = Some((price, ends));
                }
            }
            first -= own.round_mm;
        }
        let ends = best.map_or_else(|| vec![(from + to + lap) / 2.0], |b| b.1);
        Pieces { ends, lap }
    }
}

impl Pieces {
    pub fn count(&self) -> usize {
        self.ends.len() + 1
    }

    /// From where to where the piece `i` of a bar goes that goes `from` one place `to` another,
    /// and which of its ends are ends of the bar; of a bar turned end for end when `turned`.
    pub fn piece(&self, i: usize, [from, to]: [f64; 2], turned: bool) -> ([f64; 2], [bool; 2]) {
        let last = self.ends.len();
        let a = if i == 0 {
            from
        } else {
            self.ends[i - 1] - self.lap
        };
        let b = if i == last { to } else { self.ends[i] };
        match turned {
            false => ([a, b], [i == 0, i == last]),
            true => ([from + to - b, from + to - a], [i == last, i == 0]),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A bar of 13.2 m of bars of 10 and of 12 m, needed near its two ends: two pieces, lapped
    /// in the middle part, the one of the other bar turned end for end.
    #[test]
    fn two_pieces_turned_end_for_end() {
        let bar = TooLong {
            d: 12,
            from: 0.0,
            to: 13_200.0,
            extra: [150.0, 150.0],
            lap: 500.0,
            place: 650.0,
            stock: &[10_000, 12_000],
        };
        let far = |a: f64, b: f64| {
            if a > 2000.0 && b < 11_200.0 {
                0.0
            } else {
                NEVER
            }
        };
        let p = bar.pieces(far);
        assert_eq!(p.count(), 2);
        let ends = [bar.from, bar.to];
        let (a, b) = (p.piece(0, ends, false), p.piece(1, ends, false));
        assert_eq!((a.1, b.1), ([true, false], [false, true]));
        assert_eq!(a.0[1] - b.0[0], 500.0);
        let whole = a.0[1] - a.0[0] + b.0[1] - b.0[0] + 300.0;
        assert_eq!(whole, 13_200.0 + 500.0 + 300.0);
        // Nothing of the bars of the shops is left over but what cannot be helped.
        assert!([a.0, b.0].iter().all(|u| u[1] - u[0] + 150.0 <= 12_000.0));
        let (c, d) = (p.piece(0, ends, true), p.piece(1, ends, true));
        assert_eq!(c.0, [13_200.0 - a.0[1], 13_200.0]);
        assert_eq!(d.0, [0.0, 13_200.0 - b.0[0]]);
        assert!(far(b.0[0], a.0[1]) + far(c.0[0], d.0[1]) == 0.0);
        // Longer than two bars: three pieces, and no two laps in one place.
        let long = TooLong {
            to: 26_000.0,
            ..bar
        };
        let p = long.pieces(|_, _| 0.0);
        assert_eq!(p.count(), 3);
        let middles = |turned: bool| -> Vec<f64> {
            let of = |i| p.piece(i, [0.0, 26_000.0], turned).0;
            (1..3)
                .map(|i| {
                    if turned {
                        of(i)[1] - 250.0
                    } else {
                        of(i)[0] + 250.0
                    }
                })
                .collect()
        };
        for a in middles(false) {
            assert!(middles(true).iter().all(|b| (a - b).abs() >= 650.0));
        }
    }

    /// A bar of 14.4 m that is bent at one of its ends only: turned end for end it has the bent
    /// one on its other piece, and that too is no longer than a bar of the shops (PR 5.7).
    #[test]
    fn bent_at_one_end_only() {
        for extra in [[0.0, 88.0], [88.0, 0.0]] {
            let bar = TooLong {
                d: 10,
                from: 0.0,
                to: 14_445.0,
                extra,
                lap: 500.0,
                place: 650.0,
                stock: &[11_700],
            };
            let p = bar.pieces(|_, _| 0.0);
            for (i, turned) in [(0, false), (1, false), (0, true), (1, true)] {
                let (u, tips) = p.piece(i, [bar.from, bar.to], turned);
                let bent = |k: usize| if tips[k] { extra[k] } else { 0.0 };
                let long = u[1] - u[0] + bent(0) + bent(1);
                assert!(long <= 11_700.0, "{long}");
            }
        }
    }
}
