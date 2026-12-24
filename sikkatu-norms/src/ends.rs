// SPDX-License-Identifier: AGPL-3.0-or-later
//! How large and how small a number can be under the combinations of a package, from what it
//! is under each load case (PR 4.6).
//!
//! The analysis gives numbers by rows ([`Row`]): a row for a case, or two for a case that may
//! lie on some slabs and not on others, the most and the least any such choice gives.

use sikkatu_model::results::{End, Row};
use sikkatu_model::{CmbId, LoadCase, LoadNature};

use crate::{CaseSpec, Duration, LimitState, NormPackage};

/// The factors of a combination by the cases.
pub type Factors = Vec<f64>;

/// The rows of the analysis by the cases, and the combinations.
pub struct Ends {
    /// Of each case the rows of its most and its least: the same row where it has one.
    pub of: Vec<[usize; 2]>,
    permanent: Vec<bool>,
    /// The combinations for strength, and those of what acts long for sags and cracks.
    pub strength: Vec<Factors>,
    pub long: Vec<Factors>,
    /// Those of all the loads for cracks (PR 5.2).
    pub full: Vec<Factors>,
    /// Which of the combinations for strength have only what acts long.
    pub strength_long: Vec<bool>,
    /// Of each case the share that acts long.
    pub shares: Vec<f64>,
    /// The places of the first two among all the combinations of the package, and the ids
    /// there.
    pub strength_at: Vec<usize>,
    long_at: Vec<usize>,
    pub ids: Vec<CmbId>,
}

impl Ends {
    /// `None` when the rows are not those of the cases.
    pub fn new(cases: &[LoadCase], rows: &[Row], norms: &dyn NormPackage) -> Option<Ends> {
        let row = |c: &LoadCase, end: Option<End>| {
            rows.iter().position(|r| r.case == c.id && r.end == end)
        };
        let of: Option<Vec<[usize; 2]>> = cases
            .iter()
            .map(|c| match row(c, None) {
                Some(i) => Some([i, i]),
                None => Some([row(c, Some(End::Most))?, row(c, Some(End::Least))?]),
            })
            .collect();
        let specs: Vec<CaseSpec> = cases.iter().map(CaseSpec::from).collect();
        let all = norms.combinations(&specs);
        let factors = |state: LimitState, only: Option<Duration>| -> (Vec<usize>, Vec<Factors>) {
            let wanted = all
                .iter()
                .enumerate()
                .filter(|(_, c)| c.state == state && only.is_none_or(|d| c.duration == d));
            wanted
                .map(|(i, c)| {
                    let of = |id| c.terms.iter().find(|t| &t.0 == id).map_or(0.0, |t| t.1);
                    (i, cases.iter().map(|q| of(&q.id)).collect::<Factors>())
                })
                .unzip()
        };
        let (strength_at, strength) = factors(LimitState::Uls, None);
        let (long_at, long) = factors(LimitState::Sls, Some(Duration::Long));
        let lasts = |i: &usize| all[*i].duration == Duration::Long;
        Some(Ends {
            of: of?,
            permanent: cases
                .iter()
                .map(|c| c.nature == LoadNature::Permanent)
                .collect(),
            strength,
            long,
            full: factors(LimitState::Sls, Some(Duration::Full)).1,
            strength_long: strength_at.iter().map(lasts).collect(),
            shares: specs.iter().map(|c| c.long_share).collect(),
            strength_at,
            long_at,
            ids: all.into_iter().map(|c| c.id).collect(),
        })
    }

    /// The most and the least under any of the combinations.
    pub fn under(&self, of: &[Factors], rows: &[f64]) -> (f64, f64) {
        let mut out = (f64::NEG_INFINITY, f64::INFINITY);
        for factors in of {
            let end = |k: usize| -> f64 {
                let each = factors.iter().zip(&self.of);
                each.map(|(f, of)| f * rows[of[k]]).sum()
            };
            out = (out.0.max(end(0)), out.1.min(end(1)));
        }
        out
    }

    /// The most and the least under the combinations for strength, each with the combination
    /// that makes it, by its place among all of the package.
    pub fn worst(&self, rows: &[f64]) -> [(f64, usize); 2] {
        self.worst_of(&self.strength, &self.strength_at, rows)
    }

    /// The most under what acts long, with its combination.
    pub fn worst_long(&self, rows: &[f64]) -> (f64, usize) {
        self.worst_of(&self.long, &self.long_at, rows)[0]
    }

    fn worst_of(&self, of: &[Factors], at: &[usize], rows: &[f64]) -> [(f64, usize); 2] {
        let mut out = [(f64::NEG_INFINITY, 0), (f64::INFINITY, 0)];
        for (factors, at) in of.iter().zip(at) {
            let (most, least) = self.under(std::slice::from_ref(factors), rows);
            if most > out[0].0 {
                out[0] = (most, *at);
            }
            if least < out[1].0 {
                out[1] = (least, *at);
            }
        }
        out
    }

    /// The same under all the loads without factors: what lies there always, and of the rest
    /// what makes the number larger, or smaller.
    pub fn plain(&self, rows: &[f64]) -> (f64, f64) {
        let mut out = (0.0, 0.0);
        for (always, [most, least]) in self.permanent.iter().zip(&self.of) {
            let (hi, lo) = (rows[*most], rows[*least]);
            out.0 += if *always { hi } else { hi.max(0.0) };
            out.1 += if *always { lo } else { lo.min(0.0) };
        }
        out
    }

    /// Of each case all of it, wherever it may lie.
    pub fn whole(&self, rows: &[f64]) -> Vec<f64> {
        let of = self.of.iter();
        of.map(|[most, least]| match most == least {
            true => rows[*most],
            false => rows[*most] + rows[*least],
        })
        .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sikkatu_model::{LcId, Real};

    fn case(id: u64, nature: LoadNature, gamma: f64, long: f64) -> LoadCase {
        LoadCase {
            id: LcId::new(id),
            nature,
            gamma_f: Real(gamma),
            long_share: Real(long),
            name: String::new(),
            source: String::new(),
            values: Vec::new(),
            loads: Vec::new(),
            total_kn: Real(0.0),
            total_t: Real(0.0),
            origin: None,
        }
    }

    /// The weight, people who may be on some slabs only, and snow: by hand with the factors of
    /// SP 20 (1.1 and 1.2 for the loads, 0.9 for the second of two short ones).
    #[test]
    fn the_worst_names_its_combination() {
        let cases = [
            case(1, LoadNature::Permanent, 1.1, 1.0),
            case(2, LoadNature::Short, 1.2, 0.35),
            case(3, LoadNature::Short, 1.4, 0.5),
        ];
        let row = |id: u64, end: Option<End>| Row {
            case: LcId::new(id),
            end,
        };
        let rows = [
            row(1, None),
            row(2, Some(End::Most)),
            row(2, Some(End::Least)),
            row(3, None),
        ];
        let norms = crate::package("sp-ru").unwrap();
        let ends = Ends::new(&cases, &rows, norms).unwrap();
        // 10 of weight; people give +4 or -3; snow gives 2.
        let here = [10.0, 4.0, -3.0, 2.0];
        let [(most, above), (least, below)] = ends.worst(&here);
        assert!((most - (11.0 + 4.8 + 0.9 * 2.8)).abs() < 1e-12, "{most}");
        assert!((least - (11.0 - 3.6)).abs() < 1e-12, "{least}");
        assert_eq!((most, least), ends.under(&ends.strength, &here));
        let specs: Vec<CaseSpec> = cases.iter().map(CaseSpec::from).collect();
        let all = norms.combinations(&specs);
        let terms = |i: usize| -> Vec<f64> { all[i].terms.iter().map(|t| t.1).collect() };
        assert_eq!(terms(above), [1.1, 1.2, 1.26]);
        assert_eq!(terms(below), [1.1, 1.2]);
        assert!([above, below]
            .iter()
            .all(|i| all[*i].state == LimitState::Uls));
        // What acts long: 0.35 of the people, half of the snow, 0.95 of the second.
        let (most, at) = ends.worst_long(&here);
        assert!((most - (10.0 + 1.4 + 0.95)).abs() < 1e-12, "{most}");
        assert_eq!((most, all[at].state), (12.35, LimitState::Sls));
        assert_eq!(
            (all[at].duration, &ends.ids[at]),
            (Duration::Long, &all[at].id)
        );
        assert_eq!(most, ends.under(&ends.long, &here).0);
        // With little of the people the snow comes first.
        assert_ne!(ends.worst_long(&[10.0, 0.4, 0.0, 2.0]).1, at);
        assert_eq!(ends.whole(&here), [10.0, 1.0, 2.0]);
        assert_eq!(ends.plain(&here), (16.0, 7.0));
        // Rows of other cases are no rows of these.
        assert!(Ends::new(&cases, &rows[..2], norms).is_none());
    }
}
