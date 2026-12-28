// SPDX-License-Identifier: AGPL-3.0-or-later
//! How the members of a roof lie on the concrete and on each other. A timber rafter rests by a
//! level cut on a plate over the wall, no deeper than a part of its height; the whole frame
//! stands so high that no rafter touches the edge of the concrete. A steel one stands on its
//! shoes. The tops of rafters and hips lie in the slopes, so a hip that is deeper than the
//! rafters comes lower down and is cut up beyond the wall.

use sikkatu_model::rafters::{crest, PartKind, RafterKind};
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

/// Between the end of a rafter and the plate of the hanger behind it there are the heads of screws.
pub const SCREWS_MM: f64 = 4.0;

/// How far a beam under a post goes on beyond the axis of the concrete it lies on.
pub const GIRDER_ON_MM: f64 = 50.0;

/// How far the concrete has to go on on both sides of the foot of a valley for its shoe to lie
/// along it.
const VALLEY_FAR_MM: f64 = 260.0;

/// The members along the lines where two slopes meet.
pub const LEGS: [PartKind; 2] = [PartKind::Hip, PartKind::Valley];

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
    pub valley: Option<Profile>,
    /// The concrete under the foot of a valley ends there, as that under a hip does: but it goes
    /// on along the walls outside.
    pub at_end: bool,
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
            hip: sections.get(&PartKind::Hip).cloned(),
            valley: sections.get(&PartKind::Valley).cloned(),
            at_end: s
                .creases
                .iter()
                .any(|c| c.valley && c.from < 0.0 && s.through(c.corner, VALLEY_FAR_MM).is_none()),
        };
        let edge = out.concrete / 2.0 * tan;
        if !out.timber {
            let base = rules().steel.foot.thick_mm;
            // The shoes hold it clear of the edge of the concrete, a hip and a valley too.
            let mut need = edge;
            for k in LEGS.into_iter().filter(|k| out.leg(*k).is_some()) {
                let low = out.below(k, tan).max(0.0);
                let hip = low + out.concrete * tan / 2.0 + out.wider(k, tan);
                let out = -out.leg_shift(k, HIP_SEAT_MM, HIP_SEAT_MM * 2.0).min(0.0);
                let seat = base + low + (HIP_SEAT_MM / 2.0 + out) * along_hip(tan);
                need = need.max(hip).max(seat - CLEAR_STEEL_MM);
            }
            if let (Some(up), Some(r)) = (s.at_ridge.posts, sections.get(&PartKind::Ridge)) {
                // The shortest post there is, with the plates at both its ends.
                const POST_MM: f64 = 60.0;
                let steep = (1.0 + f.tan * f.tan).sqrt();
                let low = r.high + r.side / 2.0 * f.tan - out.rafter.high * steep;
                need = need.max(up + low + POST_MM);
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
            let clear = out.lift - edge - out.wider(PartKind::Valley, tan) >= CLEAR_MM;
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

    /// How much lower a valley is where its sides leave the concrete than where its middle does:
    /// that goes on along both walls beside it.
    fn wider(&self, k: PartKind, tan: f64) -> f64 {
        match (k, &self.valley) {
            (PartKind::Valley, Some(v)) => v.side / 2.0 * along_hip(tan),
            _ => 0.0,
        }
    }

    /// Whether the seats of the hips and of the valleys are over the concrete: one much deeper
    /// than the rafters would have to stand on a wall of timber.
    pub fn stands(&self, tan: f64) -> bool {
        self.sunk(tan).is_none()
    }

    /// Which of them is not.
    pub fn sunk(&self, tan: f64) -> Option<PartKind> {
        /// The least shoe there is, and how much wider than its hip it is.
        const LONG_MM: f64 = 160.0;
        const WIDER_MM: f64 = 120.0;
        LEGS.into_iter().filter(|_| self.timber).find(|k| {
            let deep = |h: &Profile| {
                let shift = self.leg_shift(*k, LONG_MM, h.side + WIDER_MM);
                self.leg_seat(*k, tan, shift) < rules().steel.foot.thick_mm
            };
            self.leg(*k).is_some_and(deep)
        })
    }

    /// The section of the hips, or of the valleys.
    pub fn leg(&self, k: PartKind) -> Option<&Profile> {
        match k {
            PartKind::Valley => self.valley.as_ref(),
            _ => self.hip.as_ref(),
        }
    }

    /// How much lower than the undersides of the rafters that of a hip or a valley is, straight
    /// down.
    pub fn below(&self, k: PartKind, tan: f64) -> f64 {
        let Some(h) = self.leg(k) else {
            return 0.0;
        };
        // The upper edges of a hip lie in the tops of the slopes beside it; those rise from the
        // middle of the top of a valley.
        let along = along_hip(tan);
        let edges = if k == PartKind::Valley {
            0.0
        } else {
            h.side / 2.0 * along
        };
        let upright = |high: f64, tan: f64| high * (1.0 + tan * tan).sqrt();
        upright(h.high, along) + edges - upright(self.rafter.high, tan)
    }

    /// How high over the concrete the level seat of a hip or a valley is whose middle is so far in
    /// from the corner of the walls along it, seen from above.
    pub fn leg_seat(&self, k: PartKind, tan: f64, shift: f64) -> f64 {
        let along = along_hip(tan);
        let heel = self.lift - self.below(k, tan) + (shift - HIP_SEAT_MM / 2.0) * along;
        heel + self.leg_cut(k, HIP_SEAT_MM, tan)
    }

    /// Where `n` bolts through the shoe of a hip or a valley are: three diameters from its upper edges, from
    /// the level cut and from what goes on beyond that over the wall, so that none of them has
    /// the end of the wood behind it. In two rows along it where it is high enough, else in one.
    pub fn over_seat(&self, k: PartKind, tan: f64, n: u32, d: f64) -> Option<OverSeat> {
        let h = self.leg(k)?;
        let way = along_hip(tan);
        let steep = (1.0 + way * way).sqrt();
        let first = steel_edge(d) - HIP_SEAT_MM / 2.0;
        // The seat over the underside of the hip under the first of them.
        let cut = self.leg_cut(k, HIP_SEAT_MM, tan) - (first + HIP_SEAT_MM / 2.0) * way;
        let of = |rows: u32| {
            let half = across(d) * f64::from(rows - 1) / 2.0;
            let clear = (edge(d) + half) * steep;
            let low = self.below(k, tan).max(0.0) + clear;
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
    /// inside it. Under a valley there is concrete on both sides of that, or it is as far out.
    pub fn leg_shift(&self, k: PartKind, long: f64, wide: f64) -> f64 {
        if k == PartKind::Valley && !self.at_end {
            return 0.0;
        }
        let inside = (self.concrete / 2.0 - 5.0) * core::f64::consts::SQRT_2;
        let far = (((long + wide) / 2.0 - inside).max(0.0) / 5.0).ceil() * 5.0;
        if k == PartKind::Valley {
            -far
        } else {
            far
        }
    }

    /// How far up a level cut `long` goes at the lower end of it in a hip or a valley.
    pub fn leg_cut(&self, k: PartKind, long: f64, tan: f64) -> f64 {
        let along = along_hip(tan);
        match (self.leg(k), self.timber) {
            (Some(h), true) => seat(h.high, long, along) * along,
            _ => 0.0,
        }
    }

    /// How high a beam that comes out between two rafters over the wall may be: its upper edge
    /// stays under the battens there.
    fn under_battens(&self, tan: f64, out: f64) -> f64 {
        const END_MM: f64 = 10.0;
        let high = self.rafter.high * (1.0 + tan * tan).sqrt();
        self.lift + high - out * tan - END_MM
    }

    /// How long and how deep the upper corner of a beam under a post is cut off at its end, that
    /// is a little beyond the axis of the wall; and how deep it is over that. One of steel is cut
    /// through its webs: what is left of it there has no lips.
    pub fn over_beam(&self, tan: f64, p: &Profile) -> ([f64; 2], f64) {
        let top = rules().steel.foot.thick_mm + p.high;
        let deep = |out: f64| (top - self.under_battens(tan, out)).max(0.0);
        let mut end = deep(GIRDER_ON_MM);
        if end > 0.0 && p.made.t_mm.is_some() {
            end = end.max(crest(&p.made) + 5.0);
        }
        let end = (end / 5.0).ceil() * 5.0;
        ([(end / tan / 5.0).ceil() * 5.0, end], deep(0.0))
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

    /// How high over the underside of the rafters the axis of a hip or of a valley is, at the
    /// place in the plan where it ends.
    pub fn axis(&self, k: PartKind, tan: f64) -> f64 {
        let leg = along_hip(tan);
        let high = self.leg(k).map_or(0.0, |p| p.high) * (1.0 + leg * leg).sqrt();
        high / 2.0 - self.below(k, tan)
    }

    /// The middle of a hip at its top, and that of the ridge there, over the underside of the
    /// rafters at the ridge.
    pub fn tops(&self, tan: f64, ridge: Option<&Profile>) -> [f64; 2] {
        let steep = |tan: f64| (1.0 + tan * tan).sqrt();
        let hip = self.axis(PartKind::Hip, tan);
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
