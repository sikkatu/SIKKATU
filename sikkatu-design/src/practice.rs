// SPDX-License-Identifier: AGPL-3.0-or-later
//! How bars are chosen among all that the code allows (`data/rebar.json`, PR 5.2): what the
//! shops of the country sell, how few diameters a house does with, what an hour of the one who
//! ties them costs. The numbers are our own; those of the code stand in
//! [`sikkatu_norms::details`].

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::Deserialize;
use sikkatu_norms::country::Country;
use sikkatu_norms::details::Details;
use sikkatu_norms::NormPackage;

use crate::rod::radius;

/// The density of steel, kg/m³.
const STEEL: f64 = 7850.0;

/// The area of a bar, mm².
pub fn area(d: f64) -> f64 {
    core::f64::consts::FRAC_PI_4 * d * d
}

/// The mass of a metre of a bar, kg.
pub fn kg_m(d: f64) -> f64 {
    STEEL * 1e-6 * area(d)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Main {
    pub least_mm: i64,
    pub apart_mm: i64,
    pub kinds: usize,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spacer {
    pub frame: f64,
    pub ground: f64,
    pub between: f64,
    /// How many times thicker a bar with ribs is than its number says.
    pub ribs: f64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ends {
    pub least_pct: f64,
    pub most_pct: f64,
    /// The least between two bars at a side: those of the beams go between them.
    pub gap_mm: f64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OfBeam {
    pub most_pct: f64,
    /// The farthest two stirrups stand, in diameters of the bars they hold.
    pub tie_bars: f64,
    /// A load this many times larger bends a beam before it shears it.
    pub warns: f64,
}

/// What it costs a house to have more of something, in kilograms of steel.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Kinds {
    pub diameter: f64,
    /// Another cage of columns, another pair of steps of stirrups.
    pub column: f64,
    pub ties: f64,
    /// A bar of a column over the four in its corners, a mark more in a beam, a second row.
    pub bar: f64,
    pub piece: f64,
    pub row: f64,
    /// Bars of the nets that look like the bars of the frame and are thinner.
    pub alike: f64,
    /// A place where one more bar goes between every two of a net.
    pub place: f64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Least {
    pub least_mm: i64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mistake {
    pub down_mm: f64,
    /// What is left of the strength of concrete.
    pub concrete: f64,
    /// How far from its place a pile has gone down.
    pub pile_mm: f64,
}

/// The caps of piles.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Caps {
    /// The bars of a basket are no farther apart than this, and its rings; no nearer than
    /// `gap_mm`: concrete has to pass.
    pub step_mm: f64,
    pub gap_mm: f64,
    /// The arm between the bars and the pressed concrete, in depths.
    pub arm: f64,
    /// How far to each side of a pile the bars hold what it brings, in its sides.
    pub band: f64,
    /// How much of the force of a pile pulls the concrete over it apart where it spreads.
    pub splits: f64,
    /// The two numbers of the strength of a cap against its column and against a pile that go
    /// through it, and the steepest crack, in depths.
    pub column: [f64; 2],
    pub pile: [f64; 2],
    pub steep: f64,
    /// How many times what is allowed a pile may take when the piles stand aside of their
    /// places, and how many it bears before it gives way.
    pub over: f64,
    pub bears: f64,
    /// How far from its place a pile may go down before a code takes it for a bad one: the frame
    /// is reinforced for no more than that.
    pub strays_mm: f64,
    pub round_mm: f64,
}

/// How bars are bent and laid.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lengths {
    /// The first stirrup from the face of a support.
    pub first_mm: f64,
    /// The end of a stirrup past its bend, in its diameters, and the least of it.
    pub hook_bars: f64,
    pub hook_least_bars: f64,
    pub hook_least_mm: f64,
    /// The least a bar goes on past a right bend, in its diameters and in mm.
    pub leg_bars: f64,
    pub leg_mm: f64,
    /// A bar that goes down into a beam stops so far over the stirrups under its lower bars.
    pub over_mm: f64,
    /// What lengths are cut to.
    pub round_mm: f64,
    /// How far from its place a bar may be laid to pass another one.
    pub aside_mm: f64,
    /// A bar of a column stands no higher than this over the foundation it stands in.
    pub column_mm: f64,
    /// A bar is lapped where no more than this share of it is needed.
    pub needed: f64,
    /// What a lap costs beside its steel, in kilograms of it.
    pub lap_kg: f64,
}

/// How lengths are chosen, and how bars are cut.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cutting {
    /// What lengths are cut to, and those of stirrups.
    pub round_mm: i64,
    pub fine_mm: i64,
    /// What one position more costs, and one more way to cut a bar, in kilograms of steel.
    pub position_kg: f64,
    pub pattern_kg: f64,
    /// How many ways to cut the bars of one thickness are looked at.
    pub tries: u32,
}

/// The nets of slabs and rafts.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Nets {
    /// A thinner net is trodden into the concrete whatever it stands on.
    pub least_mm: i64,
    pub steps_mm: Vec<i64>,
    /// What is asked of the bars is the mean over so many thicknesses of the slab, and no more
    /// than so wide.
    pub depths: f64,
    pub wide_mm: f64,
    /// A slab does not fall by one strip of it: what it carries in the end is the mean over so
    /// wide.
    pub falls_mm: f64,
    /// How far apart the chairs of the top net may stand, by the thickness of its bars.
    chairs: Vec<[f64; 2]>,
    pub chair_kg: f64,
    /// What the edge of an opening bears of a slab that has lost its bars, N by the millimetre.
    pub turns: f64,
    /// The least of a net of a raft, % of `b·h0`: concrete that thick cracks as it cools.
    pub raft_pct: f64,
    /// How far into its supports a flight goes on being bent.
    pub bearing_mm: f64,
    /// The floor on the ground: how thick it is, and its net, % of all of it.
    pub ground_mm: f64,
    pub ground_pct: f64,
    pub ground_over_mm: f64,
}

impl Nets {
    /// How wide across the bars what is asked of a slab `h` thick is levelled, mm.
    pub fn wide(&self, h: f64) -> f64 {
        (self.depths * h).min(self.wide_mm)
    }

    pub fn chairs_mm(&self, d: i64) -> f64 {
        let fits = self.chairs.iter().filter(|c| c[0] <= d as f64);
        fits.map(|c| c[1]).fold(self.chairs[0][1], f64::max)
    }
}

/// The parapet of a terrace: what bends its foot, and how its bars lie.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Parapets {
    /// The wind of the windiest region, how much more its gusts are, and what a wall that stands
    /// alone makes of it; its factor.
    pub wind_kpa: f64,
    pub gusts: f64,
    pub shape: f64,
    pub wind_gamma: f64,
    /// Those who lean on its top, and their factor.
    pub people_kn_m: f64,
    pub people_gamma: f64,
    /// Of the second of two loads that do not last.
    pub second: f64,
    /// Between its upright bars, and between those along it.
    pub steps_mm: Vec<i64>,
    pub along_mm: f64,
    /// The first of these over the slab, and the last under its top.
    pub first_mm: f64,
    pub top_mm: f64,
    /// How far from its middle a net may go to pass the bars of the beam.
    pub aside_mm: f64,
    /// One thicker than this has two nets.
    pub twice_mm: f64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Sold {
    main_mm: Vec<i64>,
    net_mm: Vec<i64>,
    stirrup_mm: Vec<i64>,
    stock_mm: Vec<i64>,
}

/// `data/rebar.json`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Practice {
    #[allow(dead_code)]
    note: String,
    pub main: Main,
    pub stirrup: Least,
    pub steps_mm: Vec<i64>,
    pub net: Nets,
    pub cap: Caps,
    pub spacer_mm: Spacer,
    pub column: Ends,
    pub beam: OfBeam,
    hours_t: BTreeMap<String, Vec<[f64; 2]>>,
    hour_kg: f64,
    pub kind_kg: Kinds,
    pub round_mm: f64,
    pub bars: Lengths,
    pub cut: Cutting,
    pub parapet: Parapets,
    pub mistake: Mistake,
    sold: Sold,
}

/// The text of the file: a design remembers its hash.
pub const TEXT: &str = include_str!("../../data/rebar.json");

pub fn practice() -> &'static Practice {
    static P: OnceLock<Practice> = OnceLock::new();
    P.get_or_init(|| {
        let p: Practice = serde_json::from_str(TEXT).unwrap_or_else(|e| panic!("rebar.json: {e}"));
        assert!(
            ["bars", "ties"].iter().all(|k| p.hours_t.contains_key(*k)),
            "rebar.json: hours_t"
        );
        p
    })
}

/// A bar stirrups are bent of.
#[derive(Clone, Debug, PartialEq)]
pub struct TieBar {
    pub grade: String,
    pub class: String,
    pub d: f64,
    pub ribbed: bool,
    /// Its strength across a beam, MPa.
    pub rsw: f64,
}

impl TieBar {
    /// The radius of the corners of a stirrup round bars `d` thick: its ends go round one.
    pub fn corner(&self, r: &Details, d: i64) -> f64 {
        let bar = practice().spacer_mm.ribs * d as f64;
        radius(self.d, r.mandrel(self.d, self.ribbed).max(bar.ceil()))
    }

    /// How much farther in than the two sides of a stirrup a bar `d` thick sits in its corner:
    /// the corner is round.
    pub fn sits(&self, r: &Details, d: i64) -> f64 {
        let half = (self.d + practice().spacer_mm.ribs * d as f64) / 2.0;
        (self.corner(r, d) - half) * (1.0 - core::f64::consts::FRAC_1_SQRT_2)
    }
}

/// What the bars of a house are chosen from.
#[derive(Clone, Debug)]
pub struct Shop {
    /// The diameters of the bars that carry, the thinner first, and of those of the nets.
    pub main: Vec<i64>,
    pub nets: Vec<i64>,
    pub ties: Vec<TieBar>,
    /// How long bars come, mm, the shorter first.
    pub stock: Vec<i64>,
    /// The price of an hour of work in kilograms of steel, and of having more of something.
    pub hour_kg: f64,
    pub kinds: Kinds,
    /// Diameters a house is not to have together: its bars found no places with them.
    pub but: Vec<Vec<i64>>,
    /// Which of the ways bars end where a floor steps down ([`crate::house::Ends::ALL`]) are
    /// tried, one after another: from the first of these up to the second.
    pub ways: [usize; 2],
}

impl Shop {
    /// The shops of a country, or those of a place nothing is known of. The bars that carry
    /// are of the class `class` and the grade `grade`. None when the package has no such
    /// class.
    pub fn of(
        country: Option<&Country>,
        norms: &dyn NormPackage,
        class: &str,
        grade: &str,
    ) -> Option<Shop> {
        let p = practice();
        let thick = |d: &i64| *d >= p.stirrup.least_mm;
        let known = country.and_then(|c| c.shop.as_ref());
        let mut shop = match known {
            Some(s) => {
                let mut ties = Vec::new();
                for t in &s.stirrups {
                    let rsw = norms.rebar(&t.class)?.rsw_mpa * t.share;
                    ties.extend(t.diameters_mm.iter().filter(|d| thick(d)).map(|d| TieBar {
                        grade: t.grade.clone(),
                        class: t.class.clone(),
                        d: *d as f64,
                        ribbed: t.ribbed,
                        rsw,
                    }));
                }
                Shop {
                    main: s.main_mm.clone(),
                    nets: s.net_mm.clone().unwrap_or_else(|| p.sold.net_mm.clone()),
                    ties,
                    stock: s.stock_mm.clone(),
                    hour_kg: s.hour_kg.unwrap_or(p.hour_kg),
                    kinds: p.kind_kg,
                    but: Vec::new(),
                    ways: [0, crate::house::Ends::ALL.len()],
                }
            }
            None => {
                let rsw = norms.rebar(class)?.rsw_mpa;
                let of = p.sold.stirrup_mm.iter().filter(|d| thick(d));
                Shop {
                    main: p.sold.main_mm.clone(),
                    nets: p.sold.net_mm.clone(),
                    ties: of
                        .map(|d| TieBar {
                            grade: grade.to_string(),
                            class: class.to_string(),
                            d: *d as f64,
                            ribbed: true,
                            rsw,
                        })
                        .collect(),
                    stock: p.sold.stock_mm.clone(),
                    hour_kg: p.hour_kg,
                    kinds: p.kind_kg,
                    but: Vec::new(),
                    ways: [0, crate::house::Ends::ALL.len()],
                }
            }
        };
        shop.main.retain(|d| *d >= p.main.least_mm);
        shop.main.sort_unstable();
        shop.nets.retain(|d| *d >= p.net.least_mm);
        shop.nets.sort_unstable();
        shop.stock.sort_unstable();
        (!shop.main.is_empty() && !shop.ties.is_empty() && !shop.stock.is_empty()).then_some(shop)
    }

    /// The sets of diameters a house may be built of: no more than a few, each to be told from
    /// the next by eye.
    pub fn sets(&self) -> Vec<Vec<i64>> {
        let m = &practice().main;
        let mut out: Vec<Vec<i64>> = vec![Vec::new()];
        for d in &self.main {
            let more: Vec<Vec<i64>> = out
                .iter()
                .filter(|s| s.len() < m.kinds && s.last().is_none_or(|l| d - l >= m.apart_mm))
                .map(|s| s.iter().chain([d]).copied().collect())
                .collect();
            out.extend(more);
        }
        let has = |s: &[i64], these: &Vec<i64>| these.iter().all(|d| s.contains(d));
        out.retain(|s| !s.is_empty() && !self.but.iter().any(|b| has(s, b)));
        out
    }

    /// The hours it takes one man to tie `metres` of a bar, `bent` into stirrups or not.
    pub fn hours(d: f64, metres: f64, bent: bool) -> f64 {
        let rows = &practice().hours_t[if bent { "ties" } else { "bars" }];
        let after = rows.iter().position(|r| r[0] >= d);
        let hours = match after {
            Some(0) => rows[0][1],
            None => rows[rows.len() - 1][1],
            Some(i) => {
                let ([d0, h0], [d1, h1]) = (rows[i - 1], rows[i]);
                h0 + (h1 - h0) * (d - d0) / (d1 - d0)
            }
        };
        kg_m(d) * metres / 1000.0 * hours
    }

    fn price(&self, d: f64, metres: f64, bent: bool) -> f64 {
        kg_m(d) * metres + Shop::hours(d, metres, bent) * self.hour_kg
    }

    /// What `metres` of a bar cost, bought and tied, in kilograms of steel.
    pub fn bars(&self, d: f64, metres: f64) -> f64 {
        self.price(d, metres, false)
    }

    /// The same of a bar bent into stirrups.
    pub fn ties(&self, d: f64, metres: f64) -> f64 {
        self.price(d, metres, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sikkatu_norms::country::{country, Country};
    use sikkatu_norms::package;

    fn shop(code: &str) -> Shop {
        let norms = package("sp-ru").unwrap();
        Shop::of(country(code), norms, "A400", "SD40").unwrap()
    }

    /// No two diameters of a house look alike, and there are never more than three.
    #[test]
    fn diameters_told_apart() {
        for code in ["th", "ru"] {
            let sets = shop(code).sets();
            assert!(sets.contains(&vec![12, 16, 20]) && sets.contains(&vec![16]));
            for s in sets {
                assert!(
                    s.len() <= 3 && s.windows(2).all(|w| w[1] - w[0] >= 4),
                    "{s:?}"
                );
            }
        }
    }

    /// Where bars of 12 and 16 mm find no places together a house has no set with both.
    #[test]
    fn diameters_that_do_not_go_together() {
        let mut shop = shop("th");
        let all = shop.sets();
        shop.but.push(vec![12, 16]);
        let left = shop.sets();
        assert!(all.contains(&vec![12, 16, 20]) && left.contains(&vec![12, 20]));
        let both = |s: &&Vec<i64>| s.contains(&12) && s.contains(&16);
        assert_eq!(left.iter().filter(both).count(), 0);
        assert_eq!(all.len() - left.len(), all.iter().filter(both).count());
    }

    /// Thin bars take more hours: a kilogram of them costs more.
    #[test]
    fn a_kilogram_tied() {
        for code in ["th", "ru"] {
            let s = shop(code);
            let kilo = |d: f64| s.bars(d, 1.0) / kg_m(d);
            assert!((1.0..1.4).contains(&kilo(12.0)));
            for w in s.main.windows(2) {
                assert!(kilo(w[0] as f64) >= kilo(w[1] as f64) - 1e-12);
            }
            assert!(s.ties(10.0, 1.0) > s.bars(10.0, 1.0));
            assert!(s.ties.iter().all(|t| t.d >= 8.0 && t.rsw > 100.0));
        }
        assert!(country("ru").unwrap().shop.is_none());
        assert_eq!(shop("ru").nets, practice().sold.net_mm);
        assert_eq!(shop("th").ties[0].grade, "SR24");
        assert!((kg_m(16.0) - 1.578).abs() < 1e-3);
    }

    /// Nets are of what the builder can buy when his files say it, and else of what the shops of
    /// the country have; thinner than a man bends with his foot they never are.
    #[test]
    fn bars_for_nets() {
        let th = country("th").unwrap();
        let norms = package("sp-ru").unwrap();
        let nets = |c: &Country| Shop::of(Some(c), norms, "A400", "SD40").unwrap().nets;
        assert_eq!(nets(th), [10, 12, 16]);
        let file = |more: &str| {
            format!(
                "{{\"main_mm\": [16, 20], {more} \"stock_mm\": [12000], \"stirrups\": [{{\
                 \"grade\": \"SD40\", \"class\": \"A400\", \"diameters_mm\": [10]}}]}}"
            )
        };
        assert_eq!(nets(&th.with_bars(&file("")).unwrap()), [10, 12, 16]);
        let own = th.with_bars(&file("\"net_mm\": [8, 12],")).unwrap();
        assert_eq!(nets(&own), [12]);
        assert!(th.with_bars(&file("\"net_mm\": [],")).is_err());
        let own = "{\"diameters_mm\": [12, 16, 20]}";
        let own = th.with_local(Some(own), None).unwrap();
        assert_eq!(nets(&own), [12, 16, 20]);
    }
}
