// SPDX-License-Identifier: AGPL-3.0-or-later
//! The model as an IFC4 file and the file read back (`openbim-ifc` 0.42.0).
//!
//! [`export`] writes the architecture, the frame, the foundation and the piles of a
//! project: one product per element, its `GlobalId` from its id, its id and origin in
//! the property set `SKT_Element`, the common property set of its class, its material
//! (a layer set for a wall, a profile set for a column, a beam or a pile). The table
//! "element -> class" is [`ifc_map`]; the body of a wall stops at the columns and under
//! the beam or slab above it ([`extent`]). Bars arrive with phase 5, quantities with the
//! schedules; the analysis model is not written.
//!
//! [`expected`] and [`read_census`] count products per class and their `GlobalId`s,
//! the model's and the file's: the release check `ifc-roundtrip-mismatch` holds one
//! against the other.

pub mod census;
pub mod extent;
pub mod ifc_map;
mod writer;

pub use census::{census_of, expected, mismatch_issue, read_census, Census};
pub use extent::{wall_pieces, Piece};
pub use ifc_map::{guid, planned, Planned};
pub use writer::{build, export, schema, IfcError, IfcOptions, Rebar};
