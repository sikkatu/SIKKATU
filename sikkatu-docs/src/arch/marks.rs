// SPDX-License-Identifier: AGPL-3.0-or-later
//! The marks of the doors and windows and the numbers of the rooms.

use std::collections::BTreeMap;

use sikkatu_model::{cmp_ids, OpeningKind, OpeningType, Project, Space};

use super::words;

/// The marks of the types of doors and windows that stand in the house, by their `id`: doors and
/// windows each have a row of numbers of their own. The number is kept in the model, so that of a
/// window stays when another one changes; one of an old model without them gets the next.
pub(super) fn marks(p: &Project) -> BTreeMap<String, String> {
    let stands = |t: &&OpeningType| p.arch.openings.iter().any(|o| o.opening_type == t.id);
    let mut all: Vec<&OpeningType> = p.lib.opening_types.iter().collect();
    all.sort_by(|a, b| cmp_ids(a.id.as_str(), b.id.as_str()));
    let last = |kind: OpeningKind| {
        let own = all.iter().filter(|t| t.kind == kind);
        own.filter_map(|t| t.mark).max().unwrap_or(0)
    };
    let mut next = [OpeningKind::Door, OpeningKind::Window].map(last);
    let one = |t: &OpeningType| {
        let (key, next) = match t.kind {
            OpeningKind::Door => ("door", &mut next[0]),
            OpeningKind::Window => ("window", &mut next[1]),
        };
        let n = t.mark.unwrap_or_else(|| {
            *next += 1;
            *next
        });
        (
            t.id.as_str().to_string(),
            format!("{}{n}", words().mark(key)),
        )
    };
    all.iter().copied().filter(stands).map(one).collect()
}

/// The mark of every door and window of the house by its `id`, for the model of the building: there
/// it has the mark one finds it by on the drawings.
pub fn opening_marks(p: &Project) -> BTreeMap<String, String> {
    let all = marks(p);
    let own = p.arch.openings.iter();
    own.filter_map(|o| Some((o.id.to_string(), all.get(o.opening_type.as_str())?.clone())))
        .collect()
}

/// The number of a room: that of its storey, counted from the ground, and its own there, `203`. The
/// rooms of a storey are counted in the order they came into the house in, so a new one gets the
/// next number and the others keep theirs.
pub(super) fn number(p: &Project, s: &Space) -> String {
    let storey = super::storeys(p).iter().position(|l| l.id == s.level);
    let same = |o: &&Space| o.level == s.level && cmp_ids(o.id.as_str(), s.id.as_str()).is_le();
    let own = p.arch.spaces.iter().filter(same).count();
    format!("{}{own:02}", storey.map_or(0, |n| n + 1))
}
