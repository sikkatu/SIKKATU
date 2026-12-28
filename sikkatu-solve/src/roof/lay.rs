// SPDX-License-Identifier: AGPL-3.0-or-later
//! How the members of a roof lie on the concrete and on each other. A timber rafter rests by a
//! level cut on a plate over the wall, no deeper than a part of its height; the whole frame
//! stands so high that no rafter touches the edge of the concrete. A steel one stands on its
//! shoes. The tops of rafters and hips lie in the slopes, so a hip that is deeper than the
//! rafters comes lower down and is cut up beyond the wall.

use sikkatu_model::rafters::{PartKind, RafterKind};
use sikkatu_model::RoofKind;

use super::data::{rules, Profile};
use super::joints::{across, edge, steel_edge, AtRidge};
use super::shape::{bars_of, Face, Shape, Under};
use super::size::Sections;

/// How long the seat of a hip on its shoe is.
pub const HIP_SEAT_MM: f64 = 150.0;
/// Between a rafter and the edge of the concrete, at the least; steel gets room for its paint.
const CLEAR_MM: f64 = 5.0;
const CLEAR_STEEL_MM: f64 = 10.0;
/// The plate under the ridge has room for the leg of the smallest angle on its side.
const ON_RIDGE_MM: f64 = 75.0;

fn sine(tan: f64) -> f64 {
    tan / (1.0 + tan * tan).sqrt()
}

/// How long the level cut of a member `high` may be over something `wide` on a slope.
pub fn seat(high: f64, wide: f64, tan: f64) -> f64 {
    let deepest = high * rules().timber.notch_part;
    let sin = sine(tan);
    if sin * wide <= deepest {
        wide
    } else {
        deepest / sin
    }
}

/// How deep such a cut goes across the member.
pub fn notch(high: f64, wide: f64, tan: f64) -> f64 {
    seat(high, wide, tan) * sine(tan)
}

/// The slope of a hip between two slopes of `tan`.
pub fn along_hip(tan: f64) -> f64 {
    tan * core::f64::consts::FRAC_1_SQRT_2
}

/// The bolts through the shoe of a hip: their rows along it and how many are in each, seven
/// diameters from each other; how far in from the middle of the seat the first ones are, seen
/// from above, and how high over the underside of the hip the middle of the rows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OverSeat {
    pub rows: u32,
    pub columns: u32,
    pub first: f64,
    pub over: f64,
}

/// Where the frame stands.
#[derive(Clone, Debug, PartialEq)]
pub struct Lay {
    /// How much higher than the lines of the slopes.
    pub lift: f64,
    /// How high the plate on the concrete is; nothing under steel.
    pub plate: f64,
    /// How high the plate is on the concrete right under the ridge.
    pub on_ridge: Option<f64>,
    /// What is beside the ridge, under the covers there: how far from it the plate on the
    /// concrete begins that carries one slope, and its top over the underside of the rafters at
    /// the ridge.
    by_ridge: Option<[f64; 2]>,
    /// How wide the concrete beams under the walls are.
    pub concrete: f64,
    /// Where the bars in the corners of these are, and of those farther in the slopes lie on
    /// ([`super::shape::bars_of`]).
    pub bars: [[f64; 2]; 2],
    /// How wide the narrowest of both are.
    pub narrow: [f64; 2],
    /// How thick the thickest rafters are: those of a gable may be of two channels.
    pub thick: f64,
    /// Where the bars in the corners of the beams are that go the same way as the rafters.
    pub across: [f64; 2],
    timber: bool,
    /// How long the level cuts of the rafters over the purlins are, at the most.
    on_purlin: f64,
    rafter: Profile,
    pub hip: Option<Profile>,
}

impl Lay {
    /// `plate`: how thick the plates under timber are at the least.
    pub fn of(s: &Shape, sections: &Sections, on_purlin: f64, kind: RafterKind, plate: f64) -> Lay {
        let f = &s.faces[0];
        let tan = f.tan_at(-1.0);
        let on = |a: f64, b: f64| (a - b).abs() < 1.0;
        // Those of a shed roof stand on the wall under its high side as they do on the low one.
        let on_wall = |u: &&Under| {
            let mut faces = s.faces.iter().filter(|f| f.along_x == u.along_x);
            let high =
                |f: &Face| s.kind == RoofKind::Shed && on(u.pos, f.foot + f.inwards * f.deep);
            faces.any(|f| on(u.pos, f.foot) || high(f))
        };
        let borne = |u: &&Under| s.faces.iter().any(|f| f.along_x == u.along_x);
        let same = |u: &&Under| s.faces.iter().any(|f| f.along_x != u.along_x);
        let across: Vec<&Under> = s.under.iter().filter(same).collect();
        let under = s.under.iter().filter(borne);
        let (walls, inner): (Vec<&Under>, Vec<&Under>) = under.partition(on_wall);
        let concrete = walls.iter().map(|u| u.wide).fold(0.0, f64::max);
        let concrete = if concrete > 0.0 { concrete } else { 200.0 };
        let bars = |of: &[&Under]| {
            let all = of.iter().map(|u| u.bars);
            let all = all.reduce(|a, b| [a[0].min(b[0]), a[1].max(b[1])]);
            all.unwrap_or_else(|| bars_of(concrete, None))
        };
        let narrow = |of: &[&Under]| of.iter().map(|u| u.wide).fold(concrete, f64::min);
        let mut out = Lay {
            lift: 0.0,
            plate: 0.0,
            on_ridge: None,
            by_ridge: None,
            concrete,
            bars: [bars(&walls), bars(&inner)],
            narrow: [narrow(&walls), narrow(&inner)],
            across: bars(&across),
            thick: [PartKind::Rafter, PartKind::Edge]
                .iter()
                .filter_map(|k| sections.get(k))
                .map(|p| p.side)
                .fold(0.0, f64::max),
            timber: kind == RafterKind::Timber,
            on_purlin,
            rafter: sections[&PartKind::Rafter].clone(),
            hip: sections
                .get(&PartKind::Hip)
                .filter(|_| s.kind == RoofKind::Hip)
                .cloned(),
        };
        let edge = out.concrete / 2.0 * tan;
        if !out.timber {
            let base = rules().steel.foot.thick_mm;
            // The shoes hold it clear of the edge of the concrete, a hip too.
            let low = out.hip_below(tan).max(0.0);
            let hip = low + out.concrete * tan / 2.0;
            let seat = base + low + HIP_SEAT_MM / 2.0 * along_hip(tan);
            let mut need = if out.hip.is_some() {
                edge.max(hip).max(seat - CLEAR_STEEL_MM)
            } else {
                edge
            };
            if let (Some(z), Some(r)) = (s.at_ridge.posts, sections.get(&PartKind::Ridge)) {
                // The shortest post there is, with the plates at both its ends.
                const POST_MM: f64 = 60.0;
                let steep = (1.0 + f.tan * f.tan).sqrt();
                let low = r.high + r.side / 2.0 * f.tan - out.rafter.high * steep;
                need = need.max(z - f.z - f.rise(f.deep) + low + POST_MM);
            }
            out.lift = ((need + CLEAR_STEEL_MM) / 5.0 - 1e-9).ceil() * 5.0;
            return out;
        }
        let wide = rules().timber.plate_wide_mm;
        let cut = seat(out.rafter.high, wide, tan);
        for &plate in rules().timber.plate_mm.iter().filter(|p| **p >= plate) {
            out.plate = plate;
            out.lift = plate + (wide / 2.0 - cut) * tan;
            out.on_ridge = s
                .at_ridge
                .on
                .map(|z| (f.z + f.rise(f.deep) + out.lift - z).round());
            let clear = out.lift - edge >= CLEAR_MM;
            let held = out.on_ridge.is_none_or(|high| high >= ON_RIDGE_MM);
            if clear && held && out.stands(tan) {
                break;
            }
        }
        out.by_ridge = s.at_ridge.by.map(|far| {
            let top = out.over(wide, f.tan, false) - far * f.tan;
            [far - wide / 2.0, top]
        });
        out
    }

    /// Whether the seats of the hips are over the concrete: one much deeper than the rafters
    /// would have to stand on a wall of timber.
    pub fn stands(&self, tan: f64) -> bool {
        /// The least shoe there is, and how much wider than its hip it is.
        const LONG_MM: f64 = 160.0;
        const WIDER_MM: f64 = 120.0;
        let Some(h) = self.hip.as_ref().filter(|_| self.timber) else {
            return true;
        };
        let shift = self.hip_shift(LONG_MM, h.side + WIDER_MM);
        self.hip_seat(tan, shift) >= rules().steel.foot.thick_mm
    }

    /// How much lower than the undersides of the rafters that of a hip is, straight down.
    pub fn hip_below(&self, tan: f64) -> f64 {
        let Some(h) = &self.hip else {
            return 0.0;
        };
        // Its upper edges lie in the tops of the slopes beside it.
        let along = along_hip(tan);
        let upright = |high: f64, tan: f64| high * (1.0 + tan * tan).sqrt();
        upright(h.high, along) + h.side / 2.0 * along - upright(self.rafter.high, tan)
    }

    /// How high over the concrete the level seat of a hip is whose middle is so far in from the
    /// corner of the walls along the hip, seen from above.
    pub fn hip_seat(&self, tan: f64, shift: f64) -> f64 {
        let along = along_hip(tan);
        let heel = self.lift - self.hip_below(tan) + (shift - HIP_SEAT_MM / 2.0) * along;
        heel + self.hip_cut(HIP_SEAT_MM, tan)
    }

    /// Where `n` bolts through the shoe of a hip are: three diameters from its upper edges, from
    /// the level cut and from what goes on beyond that over the wall, so that none of them has
    /// the end of the wood behind it. In two rows along it where it is high enough, else in one.
    pub fn over_seat(&self, tan: f64, n: u32, d: f64) -> Option<OverSeat> {
        let h = self.hip.as_ref()?;
        let way = along_hip(tan);
        let steep = (1.0 + way * way).sqrt();
        let first = steel_edge(d) - HIP_SEAT_MM / 2.0;
        // The seat over the underside of the hip under the first of them.
        let cut = self.hip_cut(HIP_SEAT_MM, tan) - (first + HIP_SEAT_MM / 2.0) * way;
        let of = |rows: u32| {
            let half = across(d) * f64::from(rows - 1) / 2.0;
            let clear = (edge(d) + half) * steep;
            let low = self.hip_below(tan).max(0.0) + clear;
            let over = low.max(cut + edge(d) + half * steep);
            let columns = n / rows;
            let fits = columns * rows == n && columns <= 4 && over <= h.high * steep - clear;
            fits.then_some(OverSeat {
                rows,
                columns,
                first,
                over,
            })
        };
        if n < 4 {
            of(1)
        } else {
            of(2).or_else(|| of(1))
        }
    }

    /// How far in the middle of the shoe of a hip is from the corner of the walls, along the hip
    /// in plan: so that its plate, so long and so wide, lies on the concrete and its studs well
    /// inside it.
    pub fn hip_shift(&self, long: f64, wide: f64) -> f64 {
        let inside = (self.concrete / 2.0 - 5.0) * core::f64::consts::SQRT_2;
        (((long + wide) / 2.0 - inside).max(0.0) / 5.0).ceil() * 5.0
    }

    /// How far up a level cut `long` goes at the lower end of it in a hip.
    pub fn hip_cut(&self, long: f64, tan: f64) -> f64 {
        let along = along_hip(tan);
        match (&self.hip, self.timber) {
            (Some(h), true) => seat(h.high, long, along) * along,
            _ => 0.0,
        }
    }

    /// How long the level cut of a rafter over a plate, or over a purlin, is that is `wide`.
    pub fn cut(&self, wide: f64, tan: f64, purlin: bool) -> f64 {
        let most = if purlin { self.on_purlin } else { wide };
        seat(self.rafter.high, wide.min(most), tan)
    }

    /// The room for bolts in two rafters at the ridge: `on` a beam, or at the sides of a board.
    pub fn at_ridge(&self, tan: f64, ridge: Option<&Profile>, on: bool) -> AtRidge {
        AtRidge {
            tan,
            high: self.rafter.high * (1.0 + tan * tan).sqrt(),
            board: (!on).then(|| ridge.map_or([0.0; 2], |r| [r.side / 2.0, r.high])),
            beside: self.by_ridge,
        }
    }

    /// The middle of a hip at its top, and that of the ridge there, over the underside of the
    /// rafters at the ridge.
    pub fn tops(&self, tan: f64, ridge: Option<&Profile>) -> [f64; 2] {
        let steep = |tan: f64| (1.0 + tan * tan).sqrt();
        let high = self.hip.as_ref().map_or(0.0, |h| h.high) * steep(along_hip(tan));
        let hip = high / 2.0 - self.hip_below(tan);
        let over = |r: &Profile| self.rafter.high * steep(tan) - r.side / 2.0 * tan - r.high / 2.0;
        [hip, ridge.map_or(hip, over)]
    }

    /// How much higher than the underside of the rafters, right over the middle of it, the top
    /// of what they lie on is that is `wide`: a plate, or a purlin.
    pub fn over(&self, wide: f64, tan: f64, purlin: bool) -> f64 {
        if self.timber {
            (self.cut(wide, tan, purlin) - wide / 2.0) * tan
        } else {
            // A channel is not cut: it touches the lower edge.
            -wide / 2.0 * tan
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_level_cut_goes_no_deeper_than_a_quarter() {
        // 250 mm at 3 in 4: a sine of 0.6, 62.5 mm across the rafter.
        assert!((seat(250.0, 150.0, 0.75) - 62.5 / 0.6).abs() < 1e-9);
        assert!((notch(250.0, 150.0, 0.75) - 62.5).abs() < 1e-9);
        assert_eq!(seat(250.0, 100.0, 0.75), 100.0);
        assert_eq!(seat(250.0, 150.0, 0.0), 150.0);
    }
}
