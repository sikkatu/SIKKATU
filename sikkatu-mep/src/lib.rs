// SPDX-License-Identifier: AGPL-3.0-or-later
//! The building services of a house (PR 8.2): air conditioning with hot water, water,
//! drainage, extract air. What they are is in the model (`sikkatu_model::mep`); here is what is
//! reckoned and said of them:
//!
//! * [`inputs`]: what the user says and the services are designed by, each number with the
//!   limits it is held against (`data/mep/inputs.json`);
//! * [`explain`]: what one element is, where it is and what it is joined to, in words.
//!
//! Whether they are still those of the house is told by `sikkatu_model::mep::basis`, so that
//! the checks need nothing of this crate.

pub mod cooling;
pub mod explain;
pub mod heat;
pub mod inputs;
pub mod told;
pub mod vent;
pub mod vrf;

use sikkatu_model::lang::current;

/// A number with thousandths at most, as the current language writes it.
fn plain(v: f64) -> String {
    let text = decimals(v);
    text.trim_end_matches('0')
        .trim_end_matches(['.', ','])
        .to_string()
}

/// A number with its thousandths, as the current language writes it.
fn decimals(v: f64) -> String {
    let text = format!("{:.3}", (v * 1000.0).round() / 1000.0);
    match current().decimal_comma() {
        true => text.replace('.', ","),
        false => text,
    }
}
