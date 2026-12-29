// SPDX-License-Identifier: AGPL-3.0-or-later
//! The project model: the types of `project.json`, ids and origins, facts with sources,
//! the canonical file and its hashes, findings ([`Issue`] and [`Code`]), the checks of
//! the model group (`validate`), the checks of the inputs (`input`), the change record
//! of a journal line (`delta`), and the JSON Schema built from the types. The kinds of
//! rooms and the rules of a plan (`program`) and the light frame of a plan (`frame`) are
//! here too: the generator of plans and the check `plan` read the same numbers. So is the
//! body of a wall between the parts of the frame ([`extent`]): the IFC draws it and the
//! loads weigh it; and what the planes of a roof make together ([`roof`]). The building
//! services are the block [`mep`], and what is joined to what in them is [`joints`].
//!
//! Lengths and coordinates are whole millimetres within 10 km of the project origin;
//! every product of coordinates is computed by `sikkatu-geom` in `i128`.

pub mod brought;
pub mod canonical;
pub mod catalog;
pub mod cooling;
pub mod design;
pub mod diff;
pub mod extent;
pub mod facade;
pub mod fact;
pub mod frame;
pub mod ids;
pub mod input;
pub mod issue;
pub mod joints;
pub mod landing;
pub mod lang;
pub mod loads_file;
pub mod mep;
pub mod modal;
pub mod model;
pub mod patch;
pub mod program;
pub mod rafters;
pub mod rebar;
pub mod results;
pub mod results_file;
pub mod roof;
pub mod schema;
pub mod solid;
pub mod terrace;
pub mod things;
pub mod units;
pub mod validate;
pub mod vrf;
pub mod walls;

pub use canonical::{
    content_hash, from_json_str, from_value, lib_loads_hash, plan_inputs_hash, rooms_inputs_hash,
    sha256_hex, site_loads_hash, to_canonical, to_canonical_line,
};
pub use diff::{apply_delta, delta, revert_delta, DeltaEntry};
pub use fact::{Fact, Origin, Source};
pub use ids::*;
pub use issue::{sort_issues, Code, Group, Issue, Severity};
pub use lang::Lang;
pub use model::*;
pub use units::{Deg, Kn, Mm, Mpa, Real, Xy, Xyz, MAX_MM};
pub use validate::{validate, validate_text};
