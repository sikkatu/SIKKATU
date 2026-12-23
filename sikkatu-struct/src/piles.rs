// SPDX-License-Identifier: AGPL-3.0-or-later
//! How long the piles are, how many stand under a column and where.
//!
//! The columns nearest to one borehole make a zone, and all piles of a zone have one
//! length: the site drives one kind of pile, and a mark on the drawing is hard to
//! confuse. Of the lengths that carry every column of the zone on at most `count_max`
//! piles the one with the least length of all piles together is taken, then the one with
//! fewer piles, then the shorter. For one column that is the pair of a number and a
//! length with the least product.

use sikkatu_model::{BhId, Geology};
use sikkatu_norms::country::CatalogPile;
use sikkatu_norms::pile::{allowed, Allowed};
use sikkatu_norms::{report, NormPackage};

use crate::rules::{struct_rules, up};

/// A pile a column may stand on: how long it is and what one carries, kN.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Length {
    pub length_mm: i64,
    pub allow_kn: f64,
}

/// What a column asks of its piles.
#[derive(Clone, Debug, PartialEq)]
pub struct Want {
    /// Its service load, kN.
    pub kn: f64,
    /// The weight of the cap on one, two, three and four piles, kN.
    pub cap_kn: Vec<f64>,
    /// The fewest piles it may stand on.
    pub least: usize,
}

/// Why no length serves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoPile {
    /// No pile that can be had holds anything here.
    NoCapacity,
    /// These columns need more piles than a cap has.
    TooMany(Vec<usize>),
}

/// The length for all of `wants` and the number of piles under each.
pub fn pick(lengths: &[Length], wants: &[Want], max: usize) -> Result<(usize, Vec<usize>), NoPile> {
    let count = |l: &Length, w: &Want| {
        (w.least..=max).find(|&n| {
            let cap = w.cap_kn.get(n - 1).copied().unwrap_or(0.0);
            n as f64 * l.allow_kn + 1e-9 >= w.kn + cap
        })
    };
    // The length of all piles, how many they are, the length of one; which of `lengths`.
    type Best = ((i64, usize, i64), usize, Vec<usize>);
    let mut best: Option<Best> = None;
    for (i, l) in lengths.iter().enumerate() {
        let Some(counts) = wants
            .iter()
            .map(|w| count(l, w))
            .collect::<Option<Vec<usize>>>()
        else {
            continue;
        };
        let all: usize = counts.iter().sum();
        let key = (all as i64 * l.length_mm, all, l.length_mm);
        if best.as_ref().is_none_or(|b| key < b.0) {
            best = Some((key, i, counts));
        }
    }
    if let Some((_, i, counts)) = best {
        return Ok((i, counts));
    }
    let strongest = lengths
        .iter()
        .filter(|l| l.allow_kn > 0.0)
        .max_by(|a, b| a.allow_kn.total_cmp(&b.allow_kn));
    match strongest {
        None => Err(NoPile::NoCapacity),
        Some(l) => Err(NoPile::TooMany(
            (0..wants.len())
                .filter(|&i| count(l, &wants[i]).is_none())
                .collect(),
        )),
    }
}

/// A length a pile of the catalogue may have at a borehole, down to a depth the report
/// knows, with what it carries.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Driven {
    pub length_mm: i64,
    pub tip_mm: i64,
    pub allow: Allowed,
}

/// Every length of `pile` at the borehole `bh` with its head at `head_z`. A tip stands at
/// the depths of the tables of the report; a report without them leaves the steps of the
/// catalogue. The pile is ordered longer by what is cut off its head.
pub(crate) fn lengths(
    norms: &dyn NormPackage,
    g: &Geology,
    bh: &BhId,
    pile: &CatalogPile,
    head_z: i64,
    ratio: f64,
) -> Vec<Driven> {
    let r = &struct_rules().pile;
    let Some(hole) = g.boreholes.iter().find(|b| b.id == *bh) else {
        return Vec::new();
    };
    // Depths under the ground at the borehole.
    let head = hole.ground_z_mm.0 - head_z;
    let longest = pile.jointed_to_mm.min(r.length_max_mm + r.cut_mm);
    let mut tips = report::tips(g, bh, sikkatu_model::PileInstall::Driven);
    if tips.is_empty() {
        let step = pile.step_mm.max(1);
        tips = (0..)
            .map(|i| pile.from_mm + i * step - r.cut_mm)
            .take_while(|l| l + r.cut_mm <= longest)
            .map(|l| head + l)
            .filter(|&t| t <= hole.end_mm.0)
            .collect();
    }
    tips.sort_unstable();
    tips.dedup();
    tips.into_iter()
        .filter_map(|tip_mm| {
            let length_mm = tip_mm - head;
            let ordered = up(length_mm + r.cut_mm, pile.step_mm.max(1));
            if length_mm < r.length_min_mm || ordered < pile.from_mm || ordered > longest {
                return None;
            }
            let all = norms.pile_capacity(&pile.spec, g, bh, head.max(0), tip_mm)?;
            let allow = allowed(&all, ratio)?;
            Some(Driven {
                length_mm,
                tip_mm,
                allow,
            })
        })
        .collect()
}

/// The axes of `n` piles `spacing` apart round their middle: the first of the pair lies
/// along the first coordinate, the third pile of three on the side of the second.
pub(crate) fn group(n: usize, spacing: i64) -> Vec<(i64, i64)> {
    let half = spacing / 2;
    match n {
        0 | 1 => vec![(0, 0)],
        2 => vec![(-half, 0), (half, 0)],
        3 => {
            // A triangle with sides no shorter than the spacing.
            let h = up((spacing as f64 * 3f64.sqrt() / 2.0).ceil() as i64, 10);
            vec![(-half, -h / 3), (half, -h / 3), (0, h - h / 3)]
        }
        _ => vec![(-half, -half), (half, -half), (-half, half), (half, half)],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn want(kn: f64) -> Want {
        Want {
            kn,
            cap_kn: Vec::new(),
            least: 1,
        }
    }

    #[test]
    fn piles_of_a_group_keep_their_distance() {
        for spacing in [550, 700, 900, 1050, 1200] {
            for n in 1..=4 {
                let g = group(n, spacing);
                assert_eq!(g.len(), n);
                for (i, a) in g.iter().enumerate() {
                    for b in &g[..i] {
                        let (dx, dy) = (a.0 - b.0, a.1 - b.1);
                        assert!(dx * dx + dy * dy >= spacing * spacing, "{n} at {spacing}");
                    }
                }
                let mid: i64 = g.iter().map(|q| q.1).sum();
                assert!(mid.abs() <= 3, "{n} at {spacing}: {mid}");
            }
        }
    }

    /// Two columns of a zone get one length; the weight of the cap counts, and a column
    /// that may not stand on one pile gets two.
    #[test]
    fn a_zone_has_one_length() {
        let lengths = [
            Length {
                length_mm: 6000,
                allow_kn: 200.0,
            },
            Length {
                length_mm: 9000,
                allow_kn: 410.0,
            },
        ];
        // 390 kN: 2 x 6 m = 12 or 1 x 9 m = 9; 150 kN: 1 x 6 or 1 x 9.
        assert_eq!(pick(&lengths, &[want(390.0)], 4), Ok((1, vec![1])));
        assert_eq!(pick(&lengths, &[want(150.0)], 4), Ok((0, vec![1])));
        // Together 2 + 1 piles of 6 m or 1 + 1 of 9 m: 18 m both, fewer piles win.
        assert_eq!(
            pick(&lengths, &[want(390.0), want(150.0)], 4),
            Ok((1, vec![1, 1]))
        );
        let mut w = want(390.0);
        w.cap_kn = vec![30.0, 5.0, 5.0, 5.0];
        assert_eq!(pick(&lengths, &[w], 4), Ok((0, vec![2])));
        let mut w = want(100.0);
        w.least = 2;
        assert_eq!(pick(&lengths, &[w], 4), Ok((0, vec![2])));
        assert_eq!(
            pick(&lengths, &[want(100.0), want(1700.0)], 4),
            Err(NoPile::TooMany(vec![1]))
        );
        let none = [Length {
            length_mm: 6000,
            allow_kn: 0.0,
        }];
        assert_eq!(pick(&none, &[want(1.0)], 4), Err(NoPile::NoCapacity));
        assert_eq!(pick(&[], &[want(1.0)], 4), Err(NoPile::NoCapacity));
    }

    /// `tests/pile/sel01.json` to `sel07.json`: a load and what a pile carries by its
    /// length, the piles taken, worked out by hand; the two refusals.
    #[test]
    fn pile_selection() {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Case {
            what: String,
            catalog: Catalog,
            #[serde(rename = "q_allow_kN")]
            q_allow_kn: std::collections::BTreeMap<String, f64>,
            #[serde(rename = "load_kN")]
            load_kn: f64,
            expected: Expected,
        }
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Catalog {
            lengths_mm: Vec<i64>,
            max_length_mm: i64,
        }
        #[derive(serde::Deserialize)]
        #[serde(untagged, deny_unknown_fields)]
        enum Expected {
            Piles { length_mm: i64, n: usize },
            Error { error: String },
        }
        let mut counts = Vec::new();
        for i in 1..=7 {
            let path = format!(
                "{}/../tests/pile/sel{i:02}.json",
                env!("CARGO_MANIFEST_DIR")
            );
            let text = std::fs::read_to_string(path).unwrap();
            let c: Case = serde_json::from_str(&text).unwrap();
            let lengths: Vec<Length> = c
                .catalog
                .lengths_mm
                .iter()
                .filter(|l| **l <= c.catalog.max_length_mm)
                .map(|&length_mm| Length {
                    length_mm,
                    allow_kn: c.q_allow_kn[&length_mm.to_string()],
                })
                .collect();
            let got = pick(&lengths, &[want(c.load_kn)], struct_rules().pile.count_max);
            match (got, c.expected) {
                (Ok((k, under)), Expected::Piles { length_mm, n }) => {
                    let got = (lengths[k].length_mm, under);
                    assert_eq!(got, (length_mm, vec![n]), "sel{i:02}: {}", c.what);
                    counts.push(n);
                }
                (Err(NoPile::NoCapacity), Expected::Error { error }) => {
                    assert_eq!(error, "pile-no-capacity", "sel{i:02}");
                }
                (Err(NoPile::TooMany(_)), Expected::Error { error }) => {
                    assert_eq!(error, "pile-cap-too-big", "sel{i:02}");
                }
                (got, _) => panic!("sel{i:02}: {got:?}"),
            }
        }
        assert_eq!(counts, [1, 2, 3, 4, 4]);
    }
}
