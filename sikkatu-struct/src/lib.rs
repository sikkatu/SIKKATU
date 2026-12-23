// SPDX-License-Identifier: AGPL-3.0-or-later
//! The frame and the piles (`struct.derive`, PR 4.2), later the loads and their
//! combinations (`loads.build`).

mod derive;
mod foundation;
mod loads;
mod map;
mod piles;
mod place;
mod rules;
mod scheme;

use sikkatu_model::frame::{frame_rules, light_frame, Frame, FrameRules};
use sikkatu_model::{Arch, GridAxis, Level};

pub use derive::{derive, Refused, Report, Under, ZoneOf};
pub use piles::{pick, Length, NoPile, Want};
pub use place::{place_of, FoundBy, Place};
pub use rules::{struct_rules, StructRules};
pub use sikkatu_model::frame::Span;

/// The numbers of the spans (`data/struct_rules.json`).
pub fn rules() -> FrameRules {
    frame_rules()
}

/// The columns, the spans and the columns inside rooms of any storey of a plan.
pub fn derive_frame(levels: &[Level], grid: &[GridAxis], arch: &Arch) -> Frame {
    light_frame(levels, grid, arch, &frame_rules())
}

/// What the criterion `structure` of the generator counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameCounts {
    pub columns: usize,
    pub in_rooms: usize,
    pub over_soft: usize,
    pub over_hard: usize,
}

/// The counts of a frame.
pub fn counts(f: &Frame) -> FrameCounts {
    let r = frame_rules();
    FrameCounts {
        columns: f.columns.len(),
        in_rooms: f.in_room.len(),
        over_soft: f.over_soft(&r),
        over_hard: f.over_hard(&r).count(),
    }
}
