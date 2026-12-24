// SPDX-License-Identifier: AGPL-3.0-or-later
//! A section as a file gives it, with its materials as numbers, and its strength in a table:
//! the samples of `tests/section` that another program has worked out too, `cargo xtask
//! section-check`.

use serde::{Deserialize, Serialize};

use crate::section::{Concrete, Fails, Section, Steel};
use crate::shape::{Bar, Shape};

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Outline {
    Rect {
        b_mm: f64,
        h_mm: f64,
    },
    /// A web with a flange on top, about the middle of its height.
    Tee {
        b_mm: f64,
        h_mm: f64,
        bf_mm: f64,
        hf_mm: f64,
    },
    Contour {
        points_mm: Vec<[f64; 2]>,
    },
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rod {
    pub d_mm: f64,
    pub x_mm: f64,
    pub y_mm: f64,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConcreteOf {
    pub rb_mpa: f64,
    pub eps_b0: f64,
    pub eps_b1_red: f64,
    pub eps_b2: f64,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SteelOf {
    pub rs_mpa: f64,
    pub rsc_mpa: f64,
    pub es_mpa: f64,
    pub eps_ult: f64,
}

/// A thrust, and the side the moment presses: degrees from `x` towards `y`, 90 is the top.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct At {
    pub n_kn: f64,
    pub side_deg: f64,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sample {
    /// What the sample is for.
    pub what: String,
    pub shape: Outline,
    pub bars: Vec<Rod>,
    pub concrete: ConcreteOf,
    pub steel: SteelOf,
    pub at: Vec<At>,
}

/// The largest moment of a sample at a thrust and a side.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Row {
    pub n_kn: f64,
    pub side_deg: f64,
    pub m_knm: f64,
    /// How deep the compressed zone is, the shortening of its edge and the stretch of the bar
    /// most pulled, in thousandths.
    pub zone_mm: f64,
    pub edge: f64,
    pub bar: f64,
    /// `concrete` or `steel`.
    pub fails: String,
}

/// The unit vector of an angle in degrees, exact at the quarters of a turn.
pub fn towards(deg: f64) -> [f64; 2] {
    // From the right side, where `sikkatu-geom` counts from the top.
    let (x, y) = sikkatu_geom::from_north(deg - 90.0);
    [x, y]
}

impl Sample {
    pub fn section(&self) -> Option<Section> {
        let quarter = core::f64::consts::FRAC_PI_4;
        let bars = self.bars.iter().map(|b| Bar {
            x: b.x_mm,
            y: b.y_mm,
            area: quarter * b.d_mm * b.d_mm,
        });
        let bars = bars.collect();
        let shape = match &self.shape {
            Outline::Rect { b_mm, h_mm } => Shape::rect(*b_mm, *h_mm, bars),
            Outline::Tee {
                b_mm,
                h_mm,
                bf_mm,
                hf_mm,
            } => Shape::tee(*b_mm, *h_mm, *bf_mm, *hf_mm, bars),
            Outline::Contour { points_mm } => Shape::new(points_mm.clone(), bars),
        }?;
        let (c, s) = (&self.concrete, &self.steel);
        let concrete = Concrete {
            rb: c.rb_mpa,
            eps_red: c.eps_b1_red,
            eps_even: c.eps_b0,
            eps_edge: c.eps_b2,
        };
        let steel = Steel {
            rs: s.rs_mpa,
            rsc: s.rsc_mpa,
            es: s.es_mpa,
            eps_ult: s.eps_ult,
        };
        Some(Section::new(shape, concrete, steel))
    }

    /// The strength at every place of the sample, to a tenth of a newton metre; none for a
    /// place the section does not reach.
    pub fn rows(&self) -> Option<Vec<Row>> {
        let section = self.section()?;
        let to = |v: f64, by: f64| (v * by).round() / by;
        self.at
            .iter()
            .map(|at| {
                let most = section.most(at.n_kn * 1e3, towards(at.side_deg))?;
                Some(Row {
                    n_kn: at.n_kn,
                    side_deg: at.side_deg,
                    m_knm: to(most.m / 1e6, 1e4),
                    zone_mm: to(most.state.zone_mm, 1e3),
                    edge: to(most.state.edge * 1e3, 1e4),
                    bar: to(most.state.bar * 1e3, 1e4),
                    fails: match most.fails {
                        Fails::Concrete => "concrete",
                        Fails::Steel => "steel",
                    }
                    .to_string(),
                })
            })
            .collect()
    }
}
