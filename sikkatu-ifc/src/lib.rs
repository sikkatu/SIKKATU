// SPDX-License-Identifier: AGPL-3.0-or-later
//! The model as an IFC4 file and the file read back (`openbim-ifc` 0.42.0).
//!
//! [`export`] writes the architecture, the frame, the foundation, the piles and the building
//! services of a project: one product per element, its `GlobalId` from its id, its id and origin in
//! the property set `SKT_Element`, the common property set of its class, its material
//! (a layer set for a wall, a profile set for a column, a beam or a pile). The table
//! "element -> class" is [`ifc_map`]; the body of a wall stops at the columns and under
//! the beam or slab above it, walls share the corners where they meet, a room is the
//! space between the faces of its walls and carries its net area
//! (`sikkatu_model::extent`, PR 3.16).
//! The members of the frame of a roof (`roof.run`, PR 5.7) go with it where there is one, and
//! the covering lies on them.
//! The services (PR 8.2) are devices, pipes, fittings, appliances and openings with their
//! sleeves; a pipe is a straight piece between two bends, so a run that turns is several
//! products ([`mep`]). Every end is a port that says what flows there and which way, and two
//! ends that are joined in the model are joined in the file.
//! True north and, for a plot with a place on the map, the conversion to UTM go with the
//! project. The quantities of the elements (`Qto_...`, PR 5.5) are those of the schedules, given
//! with [`IfcOptions`]; the marks of the drawings are the tags of the elements. So are given the
//! bars of the design (PR 5.6): each is a part of the element it lies in, those cut and bent alike
//! have one type. The floor on the ground they lie in is a slab of its own. The analysis model is
//! not written.
//!
//! [`expected`] and [`read_census`] count products per class and their `GlobalId`s,
//! the model's and the file's: the release check `ifc-roundtrip-mismatch` holds one
//! against the other.

pub mod census;
pub mod ifc_map;
pub mod mep;
mod writer;

pub use census::{
    census_of, expected, expected_with, mismatch_issue, read_back, read_census, Census, Measured,
};
pub use ifc_map::{guid, planned, planned_with, Planned};
pub use writer::{build, export, schema, Bars, IfcError, IfcOptions, Quantity, QuantityOf, Rebar};
