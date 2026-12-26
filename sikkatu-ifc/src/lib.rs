// SPDX-License-Identifier: AGPL-3.0-or-later
//! The model as an IFC4 file and the file read back (`openbim-ifc` 0.42.0).
//!
//! [`export`] writes the architecture, the frame, the foundation and the piles of a
//! project: one product per element, its `GlobalId` from its id, its id and origin in
//! the property set `SKT_Element`, the common property set of its class, its material
//! (a layer set for a wall, a profile set for a column, a beam or a pile). The table
//! "element -> class" is [`ifc_map`]; the body of a wall stops at the columns and under
//! the beam or slab above it, walls share the corners where they meet, a room is the
//! space between the faces of its walls and carries its net area
//! (`sikkatu_model::extent`, PR 3.16).
//! The members of the frame of a roof (`roof.run`, PR 5.7) go with it where there is one, and
//! the covering lies on them.
//! True north and, for a plot with a place on the map, the conversion to UTM go with the
//! project. Bars arrive with phase 5, the other quantities with the schedules; the
//! analysis model is not written.
//!
//! [`expected`] and [`read_census`] count products per class and their `GlobalId`s,
//! the model's and the file's: the release check `ifc-roundtrip-mismatch` holds one
//! against the other.

pub mod census;
pub mod ifc_map;
mod writer;

pub use census::{census_of, expected, expected_with, mismatch_issue, read_census, Census};
pub use ifc_map::{guid, planned, planned_with, Planned};
pub use writer::{build, export, schema, IfcError, IfcOptions, Rebar};
