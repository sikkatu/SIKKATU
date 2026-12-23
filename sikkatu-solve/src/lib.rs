// SPDX-License-Identifier: AGPL-3.0-or-later
//! The analysis of a house (PR 4.4): how its frame moves under its loads and what goes
//! through each part of it.
//!
//! * [`scheme`]: joints, bars, plates, springs and loads, whatever they stand for;
//! * [`statics`]: linear statics of a scheme, by [`bar`] and [`plate`], with the equations
//!   solved front by front ([`factor`]) in an order found from the places of the joints
//!   ([`order`]);
//! * [`house`]: the scheme of a project;
//! * [`analysis`]: its forces under the combinations of loads, and its sags.

pub mod analysis;
pub mod bar;
pub mod factor;
pub mod house;
pub mod order;
pub mod plate;
pub mod scheme;
pub mod statics;

pub use analysis::{analyse, Analysis};
pub use house::Unfit;
