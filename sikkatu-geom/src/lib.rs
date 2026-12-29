// SPDX-License-Identifier: AGPL-3.0-or-later
//! Integer plane geometry in whole millimetres.
//!
//! Coordinates are `i64` millimetres from the project origin, never beyond
//! [`MAX_COORD_MM`] in magnitude, and every product of coordinates (areas, orientation,
//! segment tests) is computed in `i128`: nothing overflows, and the same input gives the
//! same bits on every machine. Intersection, union, difference, `inset` and `buildable`
//! run on the integer engine of `i_overlay`; the rest is plain integer arithmetic here.
//! [`utm`] takes latitude and longitude to UTM metres (floating point through `libm`).
//! [`ortho`] cuts orthogonal plans into cells for exact overlaps, gaps and unions.

/// The direction `deg` degrees counter-clockwise from +Y, as a unit vector: where true
/// north points in the project when it lies `deg` from the Y axis. Whole quarters of a
/// turn are exact; the rest is `libm`'s, rounded to twelve places, the same everywhere.
pub fn from_north(deg: f64) -> (f64, f64) {
    let quarter = deg / 90.0;
    if quarter == quarter.floor() {
        return match (quarter as i64).rem_euclid(4) {
            0 => (0.0, 1.0),
            1 => (-1.0, 0.0),
            2 => (0.0, -1.0),
            _ => (1.0, 0.0),
        };
    }
    let a = deg.to_radians();
    let round = |v: f64| (v * 1e12).round() / 1e12;
    (round(-libm::sin(a)), round(libm::cos(a)))
}

/// The angle of a slope that rises by `rise` on a unit of the plan, degrees to a tenth: the
/// corners of a slope are whole millimetres, so more of it is noise. The same everywhere.
pub fn slope_deg(rise: f64) -> f64 {
    (libm::atan(rise.abs()).to_degrees() * 10.0).round() / 10.0
}

mod num;
pub mod ortho;
mod overlay;
mod poly;
pub mod utm;

pub use overlay::{difference, intersection, joined, union, without, GeomError, Region, Shape};
pub use poly::{is_closed, Location, Orientation, Poly, Pt, MAX_COORD_MM};

#[cfg(test)]
mod tests {
    use super::*;

    /// North counter-clockwise from +Y: quarters are exact, the rest is a unit vector.
    #[test]
    fn north_turns_counter_clockwise() {
        assert_eq!(from_north(0.0), (0.0, 1.0));
        assert_eq!(from_north(90.0), (-1.0, 0.0));
        assert_eq!(from_north(-90.0), (1.0, 0.0));
        assert_eq!(from_north(540.0), (0.0, -1.0));
        let (x, y) = from_north(30.0);
        assert_eq!((x, y), (-0.5, 0.866_025_403_784));
        assert!((x * x + y * y - 1.0).abs() < 1e-11);
    }

    /// The angles of slopes a carpenter knows by their rise; one of whole millimetres is told
    /// by its nominal angle.
    #[test]
    fn a_slope_has_its_angle() {
        let known = [(0.0, 0.0), (1.0, 45.0), (-1.0, 45.0), (0.577_350_269, 30.0)];
        for (rise, deg) in known {
            assert_eq!(slope_deg(rise), deg, "{rise}");
        }
        // 25 degrees over 4.35 m, the top rounded to a millimetre: 2028.4 mm.
        assert_eq!(slope_deg(2028.0 / 4350.0), 25.0);
    }

    /// A room less the bodies of its walls: one piece within them, the hole of a column.
    #[test]
    fn a_part_without_the_others() {
        let sq = |x0: i64, y0: i64, x1: i64, y1: i64| {
            Poly::new(vec![
                Pt { x: x0, y: y0 },
                Pt { x: x1, y: y0 },
                Pt { x: x1, y: y1 },
                Pt { x: x0, y: y1 },
            ])
        };
        let room = sq(0, 0, 4000, 3000);
        let r = without(&room, &[sq(-100, 0, 100, 3000), sq(2000, 1000, 2300, 1300)]).unwrap();
        assert_eq!(r.shapes.len(), 1);
        assert_eq!(r.shapes[0].holes.len(), 1);
        assert_eq!(r.area(), 3900 * 3000 - 300 * 300);
        assert_eq!(
            without(&room, &[sq(-10, -10, 5000, 5000)]).unwrap().area(),
            0
        );
        assert_eq!(without(&room, &[]).unwrap().area(), 12_000_000);
    }
}
