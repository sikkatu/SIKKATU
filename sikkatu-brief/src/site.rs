// SPDX-License-Identifier: AGPL-3.0-or-later
//! `site.set`: the plot in words or numbers. The boundary is a rectangle
//! (`{width_mm, depth_mm}`, from the project origin along +X and +Y) or a contour;
//! every value given takes the user's words of `quote` as its source. A changed
//! boundary keeps the road edge and the setbacks only while they still fit its sides, and
//! its place on the map while it is the same plot (`crate::plot`, PR 4.8).
//!
//! `snow` (PR 4.3) is how much snow the house has to bear: the region of the map of the
//! norms or the weight of snow on the ground, 0 where none falls. The weight of a region
//! comes from the norm package of the project, which the caller hands over.

use std::num::NonZeroU64;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sikkatu_model::units::poly;
use sikkatu_model::{Deg, Fact, Mm, Project, Real, Side, Snow, Source, Xy};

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

/// How much snow falls where the house stands: exactly one of the two.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SnowGiven {
    /// The number of the snow region (SP 20, 1 to 8), when the user has named it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub region: Option<u8>,
    /// The weight of snow on the ground, kPa; 0 where no snow falls.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kpa: Option<f64>,
}

/// More snow than lies on the ground anywhere people build, kPa.
const SNOW_MAX_KPA: f64 = 20.0;

impl SnowGiven {
    /// The snow of the model; `regions` are the weights on the ground by region, kPa.
    fn snow(&self, regions: &[f64]) -> Result<Snow, SiteError> {
        match (self.region, self.kpa) {
            (Some(n), None) => {
                let at = usize::from(n).checked_sub(1).and_then(|i| regions.get(i));
                let kpa = at.ok_or(err("/snow/region", "arg-range"))?;
                Ok(Snow {
                    ground_kpa: Real(*kpa),
                    region: Some(n),
                })
            }
            (None, Some(kpa)) if (0.0..=SNOW_MAX_KPA).contains(&kpa) => Ok(Snow {
                ground_kpa: Real(kpa),
                region: None,
            }),
            (None, Some(_)) => Err(err("/snow/kpa", "arg-range")),
            _ => Err(err("/snow", "site-snow-one")),
        }
    }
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
    /// How much snow falls there, when the user has said it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snow: Option<SnowGiven>,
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

    /// The checks the types cannot make, against the boundary the call leaves behind and
    /// the weights of snow by region of the norm package.
    pub fn check(&self, p: &Project, regions: &[f64]) -> Result<(), SiteError> {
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
            || self.setbacks.is_some()
            || self.snow.is_some();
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
        if let Some(s) = &self.snow {
            s.snow(regions)?;
        }
        Ok(())
    }

    /// Writes the values into the model; journal line `op`.
    pub fn apply(&self, p: &mut Project, op: u64, regions: &[f64]) -> Vec<String> {
        let src = || Source::User {
            op: NonZeroU64::new(op).expect("journal lines start at 1"),
            quote: self.quote.trim().to_string(),
        };
        let mut changed = Vec::new();
        let was = p.site.boundary.as_ref().map(|b| b.value.clone());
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
        if let Some(snow) = self.snow.as_ref().and_then(|s| s.snow(regions).ok()) {
            p.site.snow = Some(Fact::new(snow, src()));
            changed.push("site.snow".to_string());
        }
        crate::plot::keep_place(p, was.as_deref());
        crate::apply::fit_site(p);
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn set(v: serde_json::Value) -> Result<Option<Snow>, SiteError> {
        let mut p = Project::new(
            sikkatu_model::Uuid::parse("00000000-0000-4000-8000-000000000001").unwrap(),
            sikkatu_model::Title::parse("snow").unwrap(),
            sikkatu_model::Timestamp::parse("2026-12-23T00:00:00Z").unwrap(),
        );
        let args: SiteSet = serde_json::from_value(json!({"snow": v, "quote": "said"})).unwrap();
        let regions = [0.5, 1.0, 1.5];
        args.check(&p, &regions)?;
        assert_eq!(args.apply(&mut p, 1, &regions), ["site.snow"]);
        Ok(p.site.snow.map(|s| s.value))
    }

    #[test]
    fn snow_by_its_region_or_its_weight() {
        let snow = |kpa, region| {
            Ok(Some(Snow {
                ground_kpa: Real(kpa),
                region,
            }))
        };
        assert_eq!(set(json!({"region": 3})), snow(1.5, Some(3)));
        assert_eq!(set(json!({"kpa": 2.4})), snow(2.4, None));
        assert_eq!(set(json!({"kpa": 0})), snow(0.0, None));
        let refused = |v, path, reason| assert_eq!(set(v), Err(SiteError { path, reason }));
        refused(json!({"region": 0}), "/snow/region", "arg-range");
        refused(json!({"region": 4}), "/snow/region", "arg-range");
        refused(json!({"kpa": -1}), "/snow/kpa", "arg-range");
        refused(json!({"kpa": 150}), "/snow/kpa", "arg-range");
        refused(json!({"region": 1, "kpa": 1.0}), "/snow", "site-snow-one");
        refused(json!({}), "/snow", "site-snow-one");
    }
}
