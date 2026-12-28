// SPDX-License-Identifier: AGPL-3.0-or-later
//! The analysis of a house (PR 4.4): how its frame moves under its loads and what goes
//! through each part of it.
//!
//! * [`scheme`]: joints, bars, plates, springs and loads, whatever they stand for;
//! * [`statics`]: linear statics of a scheme, by [`bar`] and [`plate`], with the equations
//!   solved front by front ([`factor`]) in an order found from the places of the joints
//!   ([`order`]);
//! * [`house`]: the scheme of a project;
//! * [`faces`]: where its parts hold each other, and so where their forces are read (PR 4.6);
//! * [`analysis`]: its forces under the combinations of loads, and its sags;
//! * [`brought`]: what the roof of a house does to its frame (PR 5.4);
//! * [`deck`]: a scheme as a model of another program, and its answers beside ours (PR 4.5);
//! * [`second`]: which places of a house that program is asked about;
//! * [`roof`]: the timber or steel frame of a pitched roof, its members and its joints (PR
//!   5.7).

pub mod analysis;
pub mod bar;
pub mod brought;
pub mod deck;
pub mod faces;
pub mod factor;
pub mod house;
pub mod order;
pub mod plate;
pub mod roof;
pub mod scheme;
mod second;
pub mod statics;

pub use analysis::{analyse, analyse_cut, analyse_twice, Analysis};
pub use brought::brought;
pub use deck::Deck;
pub use house::Unfit;
