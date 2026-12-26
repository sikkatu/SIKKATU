// SPDX-License-Identifier: AGPL-3.0-or-later
//! Units of the model. Every length and coordinate is a whole number of millimetres
//! ([`Mm`]) no larger than [`MAX_MM`] in magnitude; points are `[x, y]` and `[x, y, z]`
//! arrays of millimetres. Other quantities are finite reals whose unit the field name
//! says (`slope_deg`, `k_v_kn_per_mm`); [`Kn`], [`Mpa`] and [`Deg`] wrap the common
//! ones. A real that is not finite cannot be written: serializing it fails, and
//! `validate` reports it as `coord-not-finite`.

use std::borrow::Cow;

use schemars::{json_schema, JsonSchema, Schema, SchemaGenerator};
use serde::{de, ser, Deserialize, Deserializer, Serialize, Serializer};

/// The largest magnitude of any millimetre value of the model: 10 km.
pub const MAX_MM: i64 = sikkatu_geom::MAX_COORD_MM;

/// The message a serializer gives for a real that is not finite.
pub const NOT_FINITE: &str = "number is not finite";

/// Whole millimetres, at most [`MAX_MM`] in magnitude.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Mm(pub i64);

impl Serialize for Mm {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_i64(self.0)
    }
}

impl<'de> Deserialize<'de> for Mm {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let v = i64::deserialize(d)?;
        if !(-MAX_MM..=MAX_MM).contains(&v) {
            return Err(de::Error::custom(format!("{v} mm is beyond {MAX_MM} mm")));
        }
        Ok(Mm(v))
    }
}

impl JsonSchema for Mm {
    fn schema_name() -> Cow<'static, str> {
        "Mm".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "description": "Whole millimetres, at most 10,000,000 in magnitude.",
            "type": "integer",
            "minimum": -MAX_MM,
            "maximum": MAX_MM
        })
    }
}

macro_rules! real_unit {
    ($(#[$m:meta])* $name:ident, $desc:literal) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, PartialOrd)]
        pub struct $name(pub f64);

        impl Serialize for $name {
            fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                if !self.0.is_finite() {
                    return Err(ser::Error::custom(NOT_FINITE));
                }
                s.serialize_f64(self.0)
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                f64::deserialize(d).map($name)
            }
        }

        impl JsonSchema for $name {
            fn schema_name() -> Cow<'static, str> {
                stringify!($name).into()
            }

            fn json_schema(_: &mut SchemaGenerator) -> Schema {
                json_schema!({ "description": $desc, "type": "number" })
            }
        }
    };
}

real_unit!(
    /// A finite real in the unit its field name gives (`area_m2`, `k_v_kn_per_mm`).
    Real,
    "A finite number in the unit its field name gives."
);
real_unit!(
    /// Degrees.
    Deg,
    "Degrees."
);
real_unit!(
    /// Kilonewtons.
    Kn,
    "Kilonewtons."
);
real_unit!(
    /// Megapascals.
    Mpa,
    "Megapascals."
);

impl Deg {
    /// Of a field that is left out of the file at zero.
    pub fn is_zero(&self) -> bool {
        self.0 == 0.0
    }
}

/// A point in plan: `[x, y]` in millimetres from the project origin.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
pub struct Xy(pub Mm, pub Mm);

impl Xy {
    pub fn new(x: i64, y: i64) -> Xy {
        Xy(Mm(x), Mm(y))
    }

    pub fn pt(self) -> sikkatu_geom::Pt {
        sikkatu_geom::Pt::new(self.0 .0, self.1 .0)
    }
}

/// A point in space: `[x, y, z]` in millimetres; z is up from the level 0.000.
#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
    JsonSchema,
)]
pub struct Xyz(pub Mm, pub Mm, pub Mm);

impl Xyz {
    pub fn new(x: i64, y: i64, z: i64) -> Xyz {
        Xyz(Mm(x), Mm(y), Mm(z))
    }
}

/// A contour as a geometry polygon (the closing side is implied).
pub fn poly(points: &[Xy]) -> sikkatu_geom::Poly {
    sikkatu_geom::Poly::new(points.iter().map(|p| p.pt()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mm_range_is_enforced() {
        assert_eq!(serde_json::from_str::<Mm>("10000000").unwrap(), Mm(MAX_MM));
        assert!(serde_json::from_str::<Mm>("10000001").is_err());
        assert!(serde_json::from_str::<Mm>("-10000001").is_err());
        assert!(serde_json::from_str::<Mm>("1.5").is_err());
    }

    #[test]
    fn non_finite_reals_do_not_serialize() {
        let e = serde_json::to_string(&Real(f64::NAN)).unwrap_err();
        assert!(e.to_string().contains(NOT_FINITE));
        assert!(serde_json::to_string(&Deg(f64::INFINITY)).is_err());
        assert_eq!(serde_json::to_string(&Real(1.5)).unwrap(), "1.5");
    }

    #[test]
    fn points_are_arrays() {
        assert_eq!(serde_json::to_string(&Xy::new(1, -2)).unwrap(), "[1,-2]");
        assert_eq!(
            serde_json::from_str::<Xyz>("[1,2,3]").unwrap(),
            Xyz::new(1, 2, 3)
        );
        assert!(serde_json::from_str::<Xy>("[1,2,3]").is_err());
    }
}
