// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the tests of random briefs share.

use sikkatu_model::Project;
use sikkatu_plan::Candidate;

/// The project a variant makes of `p`.
pub fn applied(p: &Project, c: &Candidate) -> Project {
    let mut q = p.clone();
    q.levels = c.levels.clone();
    q.grid = c.grid.clone();
    q.lib.materials.extend(c.lib.materials.iter().cloned());
    q.lib.wall_types.extend(c.lib.wall_types.iter().cloned());
    q.lib
        .opening_types
        .extend(c.lib.opening_types.iter().cloned());
    q.arch = c.arch.clone();
    // Counters above every number in use, as plan.apply leaves them.
    let ids: Vec<&str> = q
        .levels
        .iter()
        .map(|x| x.id.as_str())
        .chain(q.grid.iter().map(|x| x.id.as_str()))
        .chain(q.lib.materials.iter().map(|x| x.id.as_str()))
        .chain(q.lib.wall_types.iter().map(|x| x.id.as_str()))
        .chain(q.lib.opening_types.iter().map(|x| x.id.as_str()))
        .chain(q.arch.spaces.iter().map(|x| x.id.as_str()))
        .chain(q.arch.walls.iter().map(|x| x.id.as_str()))
        .chain(q.arch.openings.iter().map(|x| x.id.as_str()))
        .chain(q.arch.stairs.iter().map(|x| x.id.as_str()))
        .chain(q.arch.roofs.iter().map(|x| x.id.as_str()))
        .collect();
    let mut next = q.meta.next_id.clone();
    for id in ids {
        if let Some((prefix, n)) = sikkatu_model::split_id(id) {
            let e = next.entry(prefix.to_string()).or_insert(1);
            *e = (*e).max(n + 1);
        }
    }
    q.meta.next_id = next;
    q.normalize();
    q
}
