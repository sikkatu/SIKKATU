// SPDX-License-Identifier: AGPL-3.0-or-later
//! The frame and the piles (`struct.derive`, phase 4), the loads and their combinations
//! (`loads.build`). For now: [`derive_frame`], the light frame the generator of plans
//! scores a variant by (columns, spans, columns inside rooms); its numbers are
//! `data/struct_rules.json`. The same function judges the spans of a plan in the check
//! `plan` (`sikkatu_model::frame`), so the generator and the check agree.

use sikkatu_model::frame::{frame_rules, light_frame, Frame, FrameRules};
use sikkatu_model::{Arch, GridAxis, Level};

pub use sikkatu_model::frame::Span;

/// The numbers of the frame (`data/struct_rules.json`).
pub fn rules() -> FrameRules {
    frame_rules()
}

/// The columns, the spans and the columns inside rooms of the lowest storey of a plan.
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

#[cfg(test)]
mod tests {
    use super::*;
    use sikkatu_model::from_json_str;

    /// house-a: twelve columns at the twelve nodes, every span within the soft limit,
    /// none inside a room (the frame drawn by hand has the same twelve).
    #[test]
    fn the_frame_of_house_a() {
        let text = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../tests/fixtures/house-a/project.json"
        ))
        .unwrap();
        let p = from_json_str(&text).unwrap();
        let f = derive_frame(&p.levels, &p.grid, &p.arch);
        let c = counts(&f);
        assert_eq!(c.columns, p.structure.columns.len());
        assert_eq!((c.in_rooms, c.over_soft, c.over_hard), (0, 0, 0));
        assert_eq!(rules().span_hard_mm, 7500);
    }
}
