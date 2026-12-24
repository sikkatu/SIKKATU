// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the frame of a house is reinforced with (PR 5.1, PR 5.2): from the forces of the
//! analysis to the bars of its columns and beams ([`reinforce`]).
//!
//! * [`shape`]: the concrete of a section and its bars, and exact sums over a part of it;
//! * [`section`]: the strength of a section under a thrust and moments about both axes, by
//!   the deformation model;
//! * [`shear`]: the shear force a web carries with its stirrups;
//! * [`crack`]: how wide a crack opens at the bars of a beam;
//! * [`acts`]: the forces at the places of a part under the combinations of loads;
//! * [`practice`]: what bars the shops have and what it costs to buy and to tie them;
//! * [`column`], [`beam`]: the bars that are enough for a column and for a line of beams, and
//!   what a mistake on the site leaves of them;
//! * [`kinds`], [`house`]: the bars of the whole house, chosen at once;
//! * [`made`]: the file of the design;
//! * [`sample`]: a section and its strength as files say them (`tests/section`).

pub mod acts;
pub mod beam;
pub mod column;
pub mod crack;
pub mod house;
pub mod kinds;
pub mod made;
pub mod practice;
pub mod sample;
pub mod section;
pub mod shape;
pub mod shear;

pub use house::Refused;
pub use made::{reinforce, rules_hash};
