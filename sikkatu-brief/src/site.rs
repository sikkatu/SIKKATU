// SPDX-License-Identifier: AGPL-3.0-or-later
//! `site.set`: the plot in words or numbers. The boundary is a rectangle
//! (`{width_mm, depth_mm}`, from the project origin along +X and +Y) or a contour;
//! every value given takes the user's words of `quote` as its source. A changed
//! boundary keeps the road edge and the setbacks only while they still fit its sides.

use std::num::NonZeroU64;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sikkatu_model::units::poly;
use sikkatu_model::{Deg, Fact, Mm, Project, Side, Source, Xy};

/// A plot as a rectangle or a contour.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum Boundary {
    Rect { width_mm: Mm, depth_mm: Mm },
    Contour(Vec<Xy>),
}

/// One setback for every side, or one per side.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum Setbacks {
    All(Mm),
    PerSide(Vec<Mm>),
}

/// The arguments of `site.set`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SiteSet {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub boundary: Option<Boundary>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry_side: Option<Side>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub north_angle_deg: Option<f64>,
    /// The side along the road: side `i` runs from vertex `i` to `i + 1`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub road_edge: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub setbacks: Option<Setbacks>,
    /// The user's words the values rest on.
    pub quote: String,
}

/// The longest quote, in characters.
pub const QUOTE_MAX: usize = 500;

/// Why the arguments do not hold: the JSON Pointer of the field and the reason key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SiteError {
    pub path: &'static str,
    pub reason: &'static str,
}

fn err(path: &'static str, reason: &'static str) -> SiteError {
    SiteError { path, reason }
}

impl SiteSet {
    fn contour(&self) -> Option<Vec<Xy>> {
        self.boundary.as_ref().map(|b| match b {
            Boundary::Rect { width_mm, depth_mm } => vec![
                Xy::new(0, 0),
                Xy::new(width_mm.0, 0),
                Xy::new(width_mm.0, depth_mm.0),
                Xy::new(0, depth_mm.0),
            ],
            Boundary::Contour(c) => c.clone(),
        })
    }

    /// The checks the types cannot make, against the boundary the call leaves behind.
    pub fn check(&self, p: &Project) -> Result<(), SiteError> {
        let q = self.quote.trim();
        if q.is_empty() {
            return Err(err("/quote", "arg-missing"));
        }
        if q.chars().count() > QUOTE_MAX {
            return Err(err("/quote", "arg-too-long"));
        }
        let given = self.boundary.is_some()
            || self.entry_side.is_some()
            || self.north_angle_deg.is_some()
            || self.road_edge.is_some()
            || self.setbacks.is_some();
        if !given {
            return Err(err("", "site-nothing-given"));
        }
        let contour = self.contour();
        if let Some(c) = &contour {
            if c.len() < 3 {
                return Err(err("/boundary", "site-boundary-invalid"));
            }
            let pl = poly(c);
            if pl.area() == 0 || pl.self_intersects() {
                return Err(err("/boundary", "site-boundary-invalid"));
            }
        }
        if let Some(a) = self.north_angle_deg {
            if !(a.is_finite() && a > -360.0 && a < 360.0) {
                return Err(err("/north_angle_deg", "arg-range"));
            }
        }
        let sides = contour
            .as_ref()
            .map(Vec::len)
            .or_else(|| p.site.boundary.as_ref().map(|b| b.value.len()));
        if let Some(r) = self.road_edge {
            if sides.is_none_or(|n| r as usize >= n) {
                return Err(err("/road_edge", "site-no-such-side"));
            }
        }
        match (&self.setbacks, sides) {
            (Some(_), None) => return Err(err("/setbacks", "site-no-boundary-yet")),
            (Some(Setbacks::PerSide(v)), Some(n)) if v.len() != n => {
                return Err(err("/setbacks", "site-setbacks-count"))
            }
            (Some(Setbacks::All(m)), _) if m.0 < 0 => return Err(err("/setbacks", "arg-range")),
            (Some(Setbacks::PerSide(v)), _) if v.iter().any(|m| m.0 < 0) => {
                return Err(err("/setbacks", "arg-range"))
            }
            _ => {}
        }
        Ok(())
    }

    /// Writes the values into the model; journal line `op`.
    pub fn apply(&self, p: &mut Project, op: u64) -> Vec<String> {
        let src = || Source::User {
            op: NonZeroU64::new(op).expect("journal lines start at 1"),
            quote: self.quote.trim().to_string(),
        };
        let mut changed = Vec::new();
        if let Some(c) = self.contour() {
            p.site.boundary = Some(Fact::new(c, src()));
            changed.push("site.boundary".to_string());
        }
        if let Some(s) = self.entry_side {
            p.brief.entry_side = Some(Fact::new(s, src()));
            changed.push("brief.entry_side".to_string());
        }
        if let Some(a) = self.north_angle_deg {
            p.site.north_angle_deg = Some(Fact::new(Deg(a), src()));
            changed.push("site.north_angle_deg".to_string());
        }
        if let Some(r) = self.road_edge {
            p.site.road_edge = Some(Fact::new(r, src()));
            changed.push("site.road_edge".to_string());
        }
        if let Some(s) = &self.setbacks {
            let n = p.site.boundary.as_ref().map_or(0, |b| b.value.len());
            let v = match s {
                Setbacks::All(m) => vec![*m; n],
                Setbacks::PerSide(v) => v.clone(),
            };
            p.site.setbacks = Some(Fact::new(v, src()));
            changed.push("site.setbacks".to_string());
        }
        crate::apply::fit_site(p);
        changed
    }
}
