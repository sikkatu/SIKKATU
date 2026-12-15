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

mod num;
pub mod ortho;
mod overlay;
mod poly;
pub mod utm;

pub use overlay::{difference, intersection, union, GeomError, Region, Shape};
pub use poly::{is_closed, Location, Orientation, Poly, Pt, MAX_COORD_MM};
