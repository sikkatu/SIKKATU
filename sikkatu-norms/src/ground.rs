// SPDX-License-Identifier: AGPL-3.0-or-later
//! The ground of a site investigation report as the tables of the codes name it (PR 4.1,
//! `data/norms/sp-ru/ground.json`).
//!
//! A report logs samples (symbol, water content, limits, blows of the penetration test)
//! or layers with their values. The tables ask for the kind of a clay soil and its
//! liquidity index `IL`, or for the size and the density of a sand. The laboratory goes
//! before the blows: a sample without its own limits takes those of the nearest sample of
//! the same symbol, and only without any is `IL` read off the blows, on the safe side.
//! Where a soil may be read two ways (a clayey sand), both rows stay and the one that
//! holds less counts.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use sikkatu_model::input::liquidity_index;
use sikkatu_model::{Borehole, GeoLayer, Geology, LayerParam, Sample, SoilKind, ValueKind};

use crate::cite::{Cite, Number};
use crate::seismic::G;

/// A clay soil by its plasticity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClayKind {
    SandyLoam,
    Loam,
    Clay,
}

/// A sand by its size, the coarser first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SandSize {
    Gravelly,
    Coarse,
    Medium,
    Fine,
    Silty,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Density {
    Loose,
    Medium,
    Dense,
}

/// What a liquidity index was taken from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IlBy {
    /// The water content and the limits of the sample, or the value of the layer.
    Laboratory,
    /// Its water content and the limits of the nearest sample of the same symbol.
    Neighbour,
    /// The blows of the penetration test.
    Blows,
}

/// A row the tables are entered by.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Row {
    Clay { kind: ClayKind, il: f64, by: IlBy },
    Sand { size: SandSize, density: Density },
}

/// What a stratum is to a pile.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Ground {
    /// It holds: one row, or two of which the lesser number counts.
    Firm {
        rows: Vec<Row>,
        /// The void ratio of the report, or the one its unit weight and water give.
        e: Option<f64>,
        /// The report gives the void ratio itself.
        e_measured: bool,
    },
    /// Fill, peat, silt, clay that flows: it holds no pile.
    Weak,
    /// The report does not say enough.
    Unknown,
}

/// A stratum of a borehole, depths from the ground.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Stratum {
    pub top_mm: i64,
    pub bottom_mm: i64,
    pub ground: Ground,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Plasticity {
    sandy_loam: f64,
    loam: f64,
    clay: f64,
    #[allow(dead_code)]
    source: Cite,
}

/// The sandy loam that is taken for a silty sand.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Lean {
    ip_max: f64,
    e_max: f64,
    #[allow(dead_code)]
    source: Cite,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct IlRow {
    n: u32,
    il: f64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct IlByN {
    rows: Vec<IlRow>,
    #[allow(dead_code)]
    source: Cite,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct DensityByN {
    medium_from: f64,
    dense_above: f64,
    water_above: f64,
    #[allow(dead_code)]
    source: Cite,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct DensityByE {
    dense_to: BTreeMap<SandSize, f64>,
    medium_to: BTreeMap<SandSize, f64>,
    #[allow(dead_code)]
    source: Cite,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Particles {
    clay: f64,
    sand: f64,
    #[allow(dead_code)]
    source: Cite,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Uscs {
    weak: Vec<String>,
    clay: Vec<(String, ClayKind)>,
    sand: Vec<(String, SandSize)>,
    #[allow(dead_code)]
    source: Cite,
}

/// `ground.json`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct GroundRules {
    #[allow(dead_code)]
    note: String,
    near_mm: Number,
    plasticity: Plasticity,
    lean: Lean,
    il_by_n: IlByN,
    density_by_n: DensityByN,
    density_by_e: DensityByE,
    particles_t_m3: Particles,
    rock_il: Number,
    uscs: Uscs,
    sand_words: Vec<(SandSize, Vec<String>)>,
    density_words: Vec<(Density, Vec<String>)>,
}

/// The blows for 300 mm: a refusal after fewer counts as if it went on.
fn blows(s: &Sample) -> Option<f64> {
    let n = s.n.map(f64::from);
    let refused = s.refusal || s.pen_mm.is_some();
    match (n, s.pen_mm) {
        (Some(n), Some(p)) if p.0 > 0 && p.0 < 300 => Some(n * 300.0 / p.0 as f64),
        (None, _) if refused => Some(50.0),
        _ => n,
    }
}

fn word<T: Copy>(rows: &[(T, Vec<String>)], name: &str) -> Option<T> {
    let name = name.to_lowercase();
    rows.iter()
        .find(|(_, words)| words.iter().any(|w| name.contains(w.as_str())))
        .map(|(t, _)| *t)
}

/// A value of a layer: the design one, then the normative one, then one of no kind.
fn value(l: &GeoLayer, param: LayerParam) -> Option<f64> {
    [ValueKind::Design, ValueKind::Normative, ValueKind::Value]
        .iter()
        .find_map(|k| {
            l.values
                .iter()
                .find(|v| v.param == param && v.kind == *k)
                .map(|v| v.v.0)
        })
}

impl GroundRules {
    fn clay_kind(&self, ip: f64) -> Option<ClayKind> {
        let p = &self.plasticity;
        if ip > p.clay {
            Some(ClayKind::Clay)
        } else if ip > p.loam {
            Some(ClayKind::Loam)
        } else if ip >= p.sandy_loam {
            Some(ClayKind::SandyLoam)
        } else {
            None
        }
    }

    /// `IL` on the safe side by the blows; `None` when they are fewer than the softest class
    /// has.
    fn il_of_blows(&self, n: f64) -> Option<f64> {
        self.il_by_n
            .rows
            .iter()
            .rev()
            .find(|r| n >= f64::from(r.n))
            .map(|r| r.il)
    }

    fn density_of_blows(&self, n: f64, size: SandSize, under_water: bool) -> Density {
        let d = &self.density_by_n;
        let n = if under_water && size >= SandSize::Fine && n > d.water_above {
            d.water_above + (n - d.water_above) / 2.0
        } else {
            n
        };
        if n > d.dense_above {
            Density::Dense
        } else if n >= d.medium_from {
            Density::Medium
        } else {
            Density::Loose
        }
    }

    fn density_of_void(&self, e: f64, size: SandSize) -> Density {
        let to = |m: &BTreeMap<SandSize, f64>| m.get(&size).copied().unwrap_or(0.0);
        if e <= to(&self.density_by_e.dense_to) {
            Density::Dense
        } else if e <= to(&self.density_by_e.medium_to) {
            Density::Medium
        } else {
            Density::Loose
        }
    }

    /// The liquidity index of a sample by the limits of the nearest sample of the same
    /// symbol, and the plasticity of those limits; of two as near, the one that gives more.
    fn neighbour(&self, bh: &Borehole, i: usize) -> Option<(f64, f64)> {
        let s = &bh.samples[i];
        let w = s.w_pct?;
        bh.samples
            .iter()
            .enumerate()
            .filter(|(j, q)| *j != i && q.uscs == s.uscs)
            .filter_map(|(_, q)| {
                let far = (q.from_mm.0 - s.from_mm.0).abs();
                let (ll, pl) = (q.ll_pct?.0, q.pl_pct?.0);
                let near = far as f64 <= self.near_mm.v && ll > pl;
                near.then(|| (far, (w.0 - pl) / (ll - pl), ll - pl))
            })
            .min_by(|a, b| a.0.cmp(&b.0).then(b.1.total_cmp(&a.1)))
            .map(|(_, il, ip)| (il, ip))
    }

    fn of_sample(&self, bh: &Borehole, i: usize) -> Ground {
        let s = &bh.samples[i];
        let Some(symbol) = s.uscs.as_deref().map(|u| u.trim().to_uppercase()) else {
            return Ground::Unknown;
        };
        let parts: Vec<&str> = symbol.split(['-', '/']).map(str::trim).collect();
        if parts.iter().any(|p| self.uscs.weak.iter().any(|w| w == p)) {
            return Ground::Weak;
        }
        let find = |p: &&str| self.uscs.clay.iter().find(|(u, _)| u == p).map(|(_, k)| *k);
        let clay = parts.iter().find_map(find);
        // Of two symbols (`SP-SM`) the finer sand.
        let sand = parts
            .iter()
            .filter_map(|p| self.uscs.sand.iter().find(|(u, _)| u == p))
            .map(|(_, z)| *z)
            .max();
        if clay.is_none() && sand.is_none() {
            return Ground::Unknown;
        }
        let n = blows(s);
        if n.is_some_and(|n| self.il_of_blows(n).is_none()) {
            return Ground::Weak;
        }
        let own = match (liquidity_index(s), s.ll_pct, s.pl_pct) {
            (Some(il), Some(ll), Some(pl)) => Some((il, ll.0 - pl.0, IlBy::Laboratory)),
            _ => self
                .neighbour(bh, i)
                .map(|(il, ip)| (il, ip, IlBy::Neighbour)),
        };
        let particles = if sand.is_some() {
            self.particles_t_m3.sand
        } else {
            self.particles_t_m3.clay
        };
        let e = match (s.w_pct, s.gamma_kn_m3) {
            (Some(w), Some(g)) if g.0 > 0.0 => {
                Some(particles * (1.0 + w.0 / 100.0) * G / g.0 - 1.0)
            }
            _ => None,
        };
        let under_water = bh.gwt_depth_mm.is_none_or(|w| s.from_mm.0 >= w.0);
        let density = |size: SandSize| n.map(|n| self.density_of_blows(n, size, under_water));
        let mut rows = Vec::new();
        if let Some(size) = sand {
            let Some(density) = density(size) else {
                return Ground::Unknown;
            };
            rows.push(Row::Sand { size, density });
        }
        match own {
            Some((il, ip, by)) => match self.clay_kind(ip) {
                // The limits of a sand are those of its fines alone, so its index never
                // makes it flow: it only takes the last column.
                Some(kind) => rows.push(Row::Clay {
                    kind,
                    il: if sand.is_some() { il.min(1.0) } else { il },
                    by,
                }),
                None if rows.is_empty() => match density(SandSize::Silty) {
                    Some(density) => rows.push(Row::Sand {
                        size: SandSize::Silty,
                        density,
                    }),
                    None => return Ground::Unknown,
                },
                None => {}
            },
            // A sand without limits is a sand; a clay soil has its blows left.
            None if sand.is_none() => match (clay, n.and_then(|n| self.il_of_blows(n))) {
                (Some(kind), Some(il)) => rows.push(Row::Clay {
                    kind,
                    il,
                    by: IlBy::Blows,
                }),
                _ => return Ground::Unknown,
            },
            None => {}
        }
        self.firm(rows, own.map(|(_, ip, _)| ip), e, false)
    }

    /// The rows as the tables take them: clay that flows is weak, a lean sandy loam is a
    /// silty sand too.
    fn firm(
        &self,
        mut rows: Vec<Row>,
        ip: Option<f64>,
        e: Option<f64>,
        e_measured: bool,
    ) -> Ground {
        let flows = |r: &Row| matches!(r, Row::Clay { il, .. } if *il > 1.0);
        if rows.iter().any(flows) {
            return Ground::Weak;
        }
        let sandy_loam = |r: &Row| {
            matches!(
                r,
                Row::Clay {
                    kind: ClayKind::SandyLoam,
                    ..
                }
            )
        };
        let lean =
            ip.is_some_and(|ip| ip <= self.lean.ip_max) && e.is_none_or(|e| e < self.lean.e_max);
        if rows.len() == 1 && sandy_loam(&rows[0]) && lean {
            rows.push(Row::Sand {
                size: SandSize::Silty,
                density: Density::Medium,
            });
        }
        Ground::Firm {
            rows,
            e,
            e_measured,
        }
    }

    /// The ground of a layer the report names, its samples `inside` it.
    fn of_layer(&self, l: &GeoLayer, inside: &[&Sample], under_water: bool) -> Ground {
        let Some(soil) = l.soil else {
            return Ground::Unknown;
        };
        let e = value(l, LayerParam::E);
        // The fewest blows of the layer, the softest of its samples.
        let n = inside
            .iter()
            .filter_map(|s| blows(s))
            .min_by(f64::total_cmp);
        let il = value(l, LayerParam::Il).or_else(|| {
            inside
                .iter()
                .filter_map(|s| liquidity_index(s))
                .max_by(f64::total_cmp)
        });
        let clay = |kind: ClayKind| {
            let row = match (il, n.map(|n| self.il_of_blows(n))) {
                (Some(il), _) => Row::Clay {
                    kind,
                    il,
                    by: IlBy::Laboratory,
                },
                (None, Some(Some(il))) => Row::Clay {
                    kind,
                    il,
                    by: IlBy::Blows,
                },
                (None, Some(None)) => return Ground::Weak,
                (None, None) => return Ground::Unknown,
            };
            self.firm(vec![row], value(l, LayerParam::IpPct), e, e.is_some())
        };
        let sand = |size: SandSize| {
            let density = match (e, n) {
                (Some(e), _) => self.density_of_void(e, size),
                (None, Some(n)) => self.density_of_blows(n, size, under_water),
                (None, None) => match word(&self.density_words, &l.name) {
                    Some(d) => d,
                    None => return Ground::Unknown,
                },
            };
            self.firm(vec![Row::Sand { size, density }], None, e, e.is_some())
        };
        match soil {
            SoilKind::Fill | SoilKind::Organic => Ground::Weak,
            SoilKind::Clay => clay(ClayKind::Clay),
            SoilKind::Loam => clay(ClayKind::Loam),
            SoilKind::SandyLoam | SoilKind::Silt => clay(ClayKind::SandyLoam),
            SoilKind::Sand => sand(word(&self.sand_words, &l.name).unwrap_or(SandSize::Silty)),
            SoilKind::Gravel => sand(SandSize::Gravelly),
            // Weathered rock, for a pile does not enter a sound one.
            SoilKind::Rock => Ground::Firm {
                rows: vec![Row::Clay {
                    kind: ClayKind::Clay,
                    il: self.rock_il.v,
                    by: IlBy::Blows,
                }],
                e,
                e_measured: false,
            },
        }
    }

    /// The strata of a borehole from the ground down: its layers where the report has
    /// them, else its samples, the border half-way between two of them, the first from the
    /// ground and the last to the bottom of the hole.
    pub(crate) fn strata(&self, g: &Geology, bh: &Borehole) -> Vec<Stratum> {
        if !bh.layers.is_empty() {
            return bh
                .layers
                .iter()
                .map(|x| {
                    let inside: Vec<&Sample> = bh
                        .samples
                        .iter()
                        .filter(|s| x.top_mm.0 <= s.from_mm.0 && s.from_mm.0 < x.bottom_mm.0)
                        .collect();
                    let under_water = bh.gwt_depth_mm.is_none_or(|w| x.bottom_mm.0 > w.0);
                    Stratum {
                        top_mm: x.top_mm.0,
                        bottom_mm: x.bottom_mm.0,
                        ground: g
                            .layers
                            .iter()
                            .find(|l| l.id == x.layer)
                            .map_or(Ground::Unknown, |l| self.of_layer(l, &inside, under_water)),
                    }
                })
                .collect();
        }
        let s = &bh.samples;
        (0..s.len())
            .map(|i| Stratum {
                top_mm: match i {
                    0 => 0,
                    _ => (s[i - 1].to_mm.0 + s[i].from_mm.0) / 2,
                },
                bottom_mm: match s.get(i + 1) {
                    Some(next) => (s[i].to_mm.0 + next.from_mm.0) / 2,
                    None => s[i].to_mm.0.max(bh.end_mm.0),
                },
                ground: self.of_sample(bh, i),
            })
            .collect()
    }
}
