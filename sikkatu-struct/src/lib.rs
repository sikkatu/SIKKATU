// SPDX-License-Identifier: AGPL-3.0-or-later
//! The frame and the piles (`struct.derive`, PR 4.2), and the loads the house is analysed
//! under (`loads.build`, PR 4.3).

mod cases;
mod derive;
mod designed;
mod down;
mod drawn;
mod facings;
mod foundation;
mod frame;
mod loads;
mod map;
mod piles;
mod place;
mod rules;
mod scheme;
mod show;
mod sizes;
mod snow;
mod things;
mod walls;

use sikkatu_model::frame::{frame_rules, light_frame, Frame, FrameRules};
use sikkatu_model::{Arch, GridAxis, Level};

pub use cases::{build as build_loads, thing_name, thing_word, LoadsReport, NoLoads};
pub use derive::{derive, derive_grown, frame_concrete, FixedOn, Refused, Report, Under, ZoneOf};
pub use designed::designed;
pub use down::{way_down, Pass, WayDown};
pub use drawn::{results_file, RunOf};
pub use facings::facing_floors;
pub use piles::{pick, Length, NoPile, Want};
pub use place::{place_of, snow_of, FoundBy, Place, SnowHere};
pub use rules::{struct_rules, StructRules};
pub use show::loads_file;
pub use sikkatu_model::frame::Span;
pub use sizes::{
    limits, mix, mix_name, mixes, part_of, parts, raft_room, size_of, size_step, step, Fixed,
    Grown, LineOf, Part, Said, Size, SizeRefused, Wanted,
};
pub use snow::{snow_ways, Lies, OnRoofs, Patch, Snowfall};
pub use things::{blank, homeless, sized};
pub use walls::{build_walls, masonry_of, walls_unsaid};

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
