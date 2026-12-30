// SPDX-License-Identifier: AGPL-3.0-or-later
//! What a house is reinforced with (PR 5.1, PR 5.2): from the forces of the analysis to the
//! bars of its columns, beams, slabs, stairs and pile caps ([`reinforce`]).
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
//! * [`plan`], [`plate`]: a floor or a raft as it is poured, and what each strip of it must take;
//! * [`punch`], [`through`]: whether a column or a pile goes through a raft, and the shear forces
//!   of a slab;
//! * [`net`], [`floor`], [`slabs`]: the nets that are enough for all of this, and those of the
//!   flights and of the floor on the ground;
//! * [`caps`], [`aside`], [`piles`]: the pile caps, what they bring to the frame when the piles
//!   are not where they were drawn, and the piles as concrete;
//! * [`posts`], [`parapets`]: what holds the landing of a stair where no wall does, and the parapets
//!   of the terraces on roofs;
//! * [`kinds`], [`house`]: the bars of the whole house, chosen at once;
//! * [`made`], [`marks`]: the file of the design, and what parts are built alike;
//! * [`iterate`]: the cycle that makes parts larger until the bars of the house have room;
//! * [`sample`]: a section and its strength as files say them (`tests/section`).

pub mod acts;
pub mod aside;
pub mod bars;
pub mod baskets;
pub mod beam;
pub mod caps;
pub mod column;
pub mod courses;
pub mod crack;
pub mod cutting;
pub mod flanks;
pub mod flights;
pub mod floor;
pub mod ground;
pub mod house;
pub mod iterate;
pub mod kinds;
pub mod laps;
pub mod made;
pub mod marks;
pub mod mats;
pub mod net;
pub mod parapets;
pub mod piles;
pub mod plan;
pub mod plate;
pub mod posts;
pub mod practice;
pub mod punch;
pub mod rod;
pub mod sample;
pub mod section;
pub mod shape;
pub mod shear;
pub mod slabs;
pub mod space;
pub mod stands;
pub mod through;
pub mod twins;
pub mod yard;

pub use house::Refused;
pub use made::{reinforce, rules_hash, Asks, Over};
