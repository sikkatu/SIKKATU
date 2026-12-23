// SPDX-License-Identifier: AGPL-3.0-or-later
//! The calculation scheme: joints in space, bars and plates between them, springs under
//! them, and the loads of each case. Millimetres, newtons and N/mm²; Z goes up.
//!
//! A joint has six freedoms: its shifts along X, Y and Z and its turns about them, by the
//! right hand. A bar is a beam of uniform section, exact for any load along it; a plate is a
//! level rectangle with its sides along X and Y ([`crate::plate`]); a spring holds the point
//! `arm` away from its joint, tied to the joint rigidly: so a pile cap needs no elements.

use serde::{Deserialize, Serialize};

/// The freedoms of a joint.
pub const FREE: usize = 6;

/// A vector in space.
pub type V3 = [f64; 3];

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scheme {
    /// The places of the joints, mm.
    pub joints: Vec<V3>,
    /// What supports hold.
    #[serde(default)]
    pub held: Vec<Held>,
    #[serde(default)]
    pub bars: Vec<Bar>,
    #[serde(default)]
    pub plates: Vec<Plate>,
    #[serde(default)]
    pub springs: Vec<Spring>,
    /// The loads, case by case.
    pub cases: Vec<Vec<Put>>,
}

/// The freedoms of a joint a support holds: shifts, then turns.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Held {
    pub joint: usize,
    pub free: [bool; FREE],
}

/// A bar from one joint to another. Its own axes: x along it; of a level or sloping bar z is
/// up and y to the side; of an upright one y is along X and z along Y.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bar {
    pub joints: [usize; 2],
    pub e: f64,
    pub g: f64,
    /// mm².
    pub area: f64,
    /// mm⁴: for bending that shifts it along its z, along its y, and for torsion.
    pub iy: f64,
    pub iz: f64,
    pub it: f64,
}

impl Bar {
    /// A rectangle: `side` along its y, `height` along its z. `torsion` is the share of the
    /// torsional stiffness of the whole section that is left in it.
    pub fn rectangle(
        joints: [usize; 2],
        (side, height): (f64, f64),
        e: f64,
        g: f64,
        torsion: f64,
    ) -> Bar {
        Bar {
            joints,
            e,
            g,
            area: side * height,
            iy: side * height * height * height / 12.0,
            iz: height * side * side * side / 12.0,
            it: torsion_constant(side, height) * torsion,
        }
    }
}

/// The torsion constant of a rectangle, mm⁴.
pub fn torsion_constant(a: f64, b: f64) -> f64 {
    let (b, h) = if a < b { (a, b) } else { (b, a) };
    let q = b / h;
    let q4 = q * q * q * q;
    h * b * b * b * (1.0 / 3.0 - 0.21 * q * (1.0 - q4 / 12.0))
}

/// A level rectangle; its joints go round against the clock from the corner of the least x
/// and y.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plate {
    pub joints: [usize; 4],
    /// Thickness, mm.
    pub t: f64,
    pub e: f64,
    pub nu: f64,
}

/// A spring under the point `arm` away from a joint: N/mm along X, Y and Z.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spring {
    pub joint: usize,
    #[serde(default)]
    pub arm: V3,
    pub k: V3,
}

/// One load, N along X, Y and Z.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "on", rename_all = "snake_case", deny_unknown_fields)]
pub enum Put {
    /// A force and a moment (N·mm) at a joint.
    Joint { joint: usize, f: V3, m: V3 },
    /// Along a bar between two distances from its first joint: N/mm at the two, a straight
    /// line between.
    Bar {
        bar: usize,
        from: f64,
        to: f64,
        q: [V3; 2],
    },
    /// At a point of a bar.
    BarPoint { bar: usize, at: f64, f: V3 },
    /// Upwards, N/mm², on the part of a plate between two distances along X and two along Y
    /// from its first corner.
    Plate {
        plate: usize,
        x: [f64; 2],
        y: [f64; 2],
        p: f64,
    },
    /// At a point of a plate, by the same distances.
    PlatePoint { plate: usize, x: f64, y: f64, f: V3 },
}

impl Put {
    /// All of it, N.
    pub fn sum(&self) -> V3 {
        match self {
            Put::Joint { f, .. } | Put::BarPoint { f, .. } | Put::PlatePoint { f, .. } => *f,
            Put::Bar { from, to, q, .. } => {
                let l = to - from;
                [0, 1, 2].map(|k| (q[0][k] + q[1][k]) / 2.0 * l)
            }
            Put::Plate { x, y, p, .. } => [0.0, 0.0, p * (x[1] - x[0]) * (y[1] - y[0])],
        }
    }
}

/// The points and weights of three-point Gauss integration over -1..1, exact to the fifth
/// power.
pub fn gauss3() -> [(f64, f64); 3] {
    let g = 0.6f64.sqrt();
    [(-g, 5.0 / 9.0), (0.0, 8.0 / 9.0), (g, 5.0 / 9.0)]
}

pub fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn minus(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
