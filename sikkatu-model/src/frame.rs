// SPDX-License-Identifier: AGPL-3.0-or-later
//! The light frame of a plan: where the columns stand and how long the beams between
//! them are, worked out from the grid and the walls before the frame exists (numbers in
//! `data/struct_rules.json`). `sikkatu-struct` gives it to the generator as
//! `derive_frame`; the check `plan` of `sikkatu-verify` judges the spans and the
//! columns inside rooms by it. Both read this one function, so a
//! variant the generator keeps is one the check passes.
//!
//! Columns stand only where the frame needs them. Beams run along the outside walls and
//! the sides of the open rooms (a terrace, a carport). Inside the outline as few lines of
//! the grid carry beams as keep every gap between two lines of beams of one direction
//! within the soft limit, on every stretch of floor from edge to edge: the side of a
//! carport or of a wing counts as far as it runs, and going on along it costs half as much
//! as a new line. Of those sets of lines the one is taken
//!
//! 1. that cuts the fewest flights of stairs (no beam passes there at the floor above),
//! 2. then whose crossings stand in the fewest rooms of any storey, two lines closer than
//!    `span_near_mm` counted as one more such column,
//! 3. then with the fewest lines, the most wall on them, the most even gaps.
//!
//! A column stands where two lines of beams cross, at an end of an outside wall that no
//! other outside wall goes on from, and at the corners of the open rooms; where two
//! neighbouring columns on a line are still farther apart than the soft limit, a column
//! is added at the node between them nearest the middle, while there is one. A span over
//! the hard limit is `span-over-limit`; a column inside a room of any storey, not in one
//! of its walls, is `column-in-room`.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use serde::Deserialize;

use crate::ids::{SpcId, WalId};
use crate::model::{Arch, GridAxis, GridDir, Level};
use crate::program::plan_rules;
use crate::units::poly;

/// The spans of `data/struct_rules.json`.
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct FrameRules {
    pub span_soft_mm: i64,
    pub span_hard_mm: i64,
    /// Two lines of beams closer than this put two columns side by side.
    pub span_near_mm: i64,
}

/// The numbers of the frame, read once.
pub fn frame_rules() -> FrameRules {
    #[derive(Deserialize)]
    struct File {
        #[allow(dead_code)]
        note: String,
        span_soft_mm: i64,
        span_hard_mm: i64,
        span_near_mm: i64,
    }
    static R: OnceLock<FrameRules> = OnceLock::new();
    *R.get_or_init(|| {
        let f: File = serde_json::from_str(include_str!("../../data/struct_rules.json"))
            .expect("data/struct_rules.json has the three spans");
        FrameRules {
            span_soft_mm: f.span_soft_mm,
            span_hard_mm: f.span_hard_mm,
            span_near_mm: f.span_near_mm,
        }
    })
}

/// A beam between two neighbouring columns on one line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub a: (i64, i64),
    pub b: (i64, i64),
    pub len_mm: i64,
    /// The walls along the span, on any storey.
    pub walls: Vec<WalId>,
}

/// The light frame of a plan.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Frame {
    /// Columns, sorted by (x, y).
    pub columns: Vec<(i64, i64)>,
    pub spans: Vec<Span>,
    /// Columns strictly inside a room of some storey and not in one of its walls, each
    /// with the room.
    pub in_room: Vec<((i64, i64), SpcId)>,
}

impl Frame {
    /// Spans over the soft limit.
    pub fn over_soft(&self, r: &FrameRules) -> usize {
        self.spans
            .iter()
            .filter(|s| s.len_mm > r.span_soft_mm)
            .count()
    }

    /// Spans over the hard limit.
    pub fn over_hard<'a>(&'a self, r: &FrameRules) -> impl Iterator<Item = &'a Span> + 'a {
        let hard = r.span_hard_mm;
        self.spans.iter().filter(move |s| s.len_mm > hard)
    }
}

/// A wall on one line: the line's direction and position, the interval along it.
struct Run {
    level: usize,
    along_x: bool,
    pos: i64,
    lo: i64,
    hi: i64,
    id: Option<WalId>,
}

/// The light frame of `arch` on `grid` (see the module). Walls off the grid and slanted
/// ones take no part: the check of the grid reports them.
pub fn light_frame(levels: &[Level], grid: &[GridAxis], arch: &Arch, r: &FrameRules) -> Frame {
    let mut order: Vec<&Level> = levels.iter().collect();
    order.sort_by_key(|l| (l.elevation_mm.0, l.id.as_str().to_string()));
    let level_index: BTreeMap<&str, usize> = order
        .iter()
        .enumerate()
        .map(|(i, l)| (l.id.as_str(), i))
        .collect();
    let on_axis = |dir: GridDir, pos: i64, lo: i64, hi: i64| {
        grid.iter()
            .any(|g| g.dir == dir && g.pos_mm.0 == pos && g.from_mm.0 <= lo && hi <= g.to_mm.0)
    };
    let mut runs: Vec<Run> = Vec::new();
    for w in &arch.walls {
        let Some(&level) = level_index.get(w.level.as_str()) else {
            continue;
        };
        let (a, b) = (w.a, w.b);
        if a.1 == b.1 && a.0 != b.0 {
            let (lo, hi) = (a.0 .0.min(b.0 .0), a.0 .0.max(b.0 .0));
            if on_axis(GridDir::Y, a.1 .0, lo, hi) {
                runs.push(Run {
                    level,
                    along_x: true,
                    pos: a.1 .0,
                    lo,
                    hi,
                    id: Some(w.id.clone()),
                });
            }
        } else if a.0 == b.0 && a.1 != b.1 {
            let (lo, hi) = (a.1 .0.min(b.1 .0), a.1 .0.max(b.1 .0));
            if on_axis(GridDir::X, a.0 .0, lo, hi) {
                runs.push(Run {
                    level,
                    along_x: false,
                    pos: a.0 .0,
                    lo,
                    hi,
                    id: Some(w.id.clone()),
                });
            }
        }
    }
    // The sides of the open rooms carry beams too, and their corners carry columns.
    let rules = plan_rules();
    let mut corners: BTreeSet<(i64, i64)> = BTreeSet::new();
    for s in arch.spaces.iter().filter(|s| rules.is_open(s.kind)) {
        let Some(&level) = level_index.get(s.level.as_str()) else {
            continue;
        };
        let n = s.contour.len();
        for i in 0..n {
            let (a, b) = (s.contour[i], s.contour[(i + 1) % n]);
            corners.insert((a.0 .0, a.1 .0));
            if a.1 == b.1 && a.0 != b.0 {
                runs.push(Run {
                    level,
                    along_x: true,
                    pos: a.1 .0,
                    lo: a.0 .0.min(b.0 .0),
                    hi: a.0 .0.max(b.0 .0),
                    id: None,
                });
            } else if a.0 == b.0 && a.1 != b.1 {
                runs.push(Run {
                    level,
                    along_x: false,
                    pos: a.0 .0,
                    lo: a.1 .0.min(b.1 .0),
                    hi: a.1 .0.max(b.1 .0),
                    id: None,
                });
            }
        }
    }
    // Nodes: crossings of an x axis and a y axis within both extents.
    let mut nodes: BTreeSet<(i64, i64)> = BTreeSet::new();
    for gx in grid.iter().filter(|g| g.dir == GridDir::X) {
        for gy in grid.iter().filter(|g| g.dir == GridDir::Y) {
            let (x, y) = (gx.pos_mm.0, gy.pos_mm.0);
            if gx.from_mm.0 <= y && y <= gx.to_mm.0 && gy.from_mm.0 <= x && x <= gy.to_mm.0 {
                nodes.insert((x, y));
            }
        }
    }
    // The floor of the house: its rooms on every storey.
    let rooms: Vec<(usize, &crate::model::Space, sikkatu_geom::Poly)> = arch
        .spaces
        .iter()
        .filter_map(|s| {
            let l = *level_index.get(s.level.as_str())?;
            Some((l, s, poly(&s.contour)))
        })
        .collect();
    let covered = |x: i64, y: i64| {
        [(-1, -1), (-1, 1), (1, -1), (1, 1)]
            .iter()
            .any(|&(dx, dy)| {
                rooms
                    .iter()
                    .any(|(_, _, q)| q.contains(sikkatu_geom::Pt::new(x + dx, y + dy)))
            })
    };
    // Where the floor lies along a line: the stretches between the corners of the rooms
    // whose middle is on the floor.
    let floor_along = |along_x: bool, pos: i64| -> Vec<(i64, i64)> {
        let mut cuts: Vec<i64> = rooms
            .iter()
            .flat_map(|(_, s, _)| s.contour.iter())
            .map(|p| if along_x { p.0 .0 } else { p.1 .0 })
            .collect();
        cuts.sort_unstable();
        cuts.dedup();
        let mut out: Vec<(i64, i64)> = Vec::new();
        for w in cuts.windows(2) {
            let m = (w[0] + w[1]) / 2;
            let on = if along_x {
                covered(m, pos)
            } else {
                covered(pos, m)
            };
            if on {
                match out.last_mut() {
                    Some(last) if last.1 == w[0] => last.1 = w[1],
                    _ => out.push((w[0], w[1])),
                }
            }
        }
        out
    };
    // The outside walls, the sides of the open rooms: their lines always carry beams.
    let mut lines: BTreeMap<(bool, i64), Vec<(i64, i64)>> = BTreeMap::new();
    let external: BTreeSet<&WalId> = arch
        .walls
        .iter()
        .filter(|w| w.external)
        .map(|w| &w.id)
        .collect();
    let edge = |run: &Run| run.id.as_ref().is_none_or(|id| external.contains(id));
    for run in runs.iter().filter(|r| edge(r)) {
        lines
            .entry((run.along_x, run.pos))
            .or_default()
            .push((run.lo, run.hi));
    }
    // The lines inside the outline: which of them carry beams, see the module.
    let wall_on = |along_x: bool, pos: i64| -> i64 {
        runs.iter()
            .filter(|r| r.id.is_some() && r.along_x == along_x && r.pos == pos)
            .map(|r| r.hi - r.lo)
            .sum()
    };
    let in_wall = |level: usize, x: i64, y: i64| {
        runs.iter().any(|run| {
            run.level == level
                && run.id.is_some()
                && if run.along_x {
                    run.pos == y && run.lo <= x && x <= run.hi
                } else {
                    run.pos == x && run.lo <= y && y <= run.hi
                }
        })
    };
    // The rooms a column at (x, y) would stand in, one a storey: not in a wall of the
    // storey and with the floor of its closed rooms all round it (inside a room, or on
    // the line between two rooms with no wall), the room of the smallest id.
    let in_rooms = |x: i64, y: i64| -> Vec<(usize, SpcId)> {
        let mut out: Vec<(usize, SpcId)> = Vec::new();
        for level in 0..order.len() {
            if in_wall(level, x, y) {
                continue;
            }
            let closed: Vec<&(usize, &crate::model::Space, sikkatu_geom::Poly)> = rooms
                .iter()
                .filter(|(l, s, _)| *l == level && !rules.is_open(s.kind))
                .collect();
            let around: Vec<Option<&SpcId>> = [(-1, -1), (-1, 1), (1, -1), (1, 1)]
                .iter()
                .map(|&(dx, dy)| {
                    let pt = sikkatu_geom::Pt::new(x + dx, y + dy);
                    closed
                        .iter()
                        .filter(|(_, _, q)| q.contains(pt))
                        .map(|(_, s, _)| &s.id)
                        .min()
                })
                .collect();
            if around.iter().all(Option::is_some) {
                if let Some(id) = around.iter().flatten().min() {
                    out.push((level, (*id).clone()));
                }
            }
        }
        out
    };
    // The stretches of floor across the lines of one direction (`along_x`: lines along x
    // at y), from edge to edge, each with the lines of the edges that pass it. A house
    // with one outline and no open room inside has one; where the side of a carport ends,
    // another begins, and the line does not count beyond its end.
    let sections = |along_x: bool| -> Vec<(i64, i64, Vec<i64>)> {
        let here = || lines.iter().filter(move |(k, _)| k.0 == along_x);
        let mut cuts: Vec<i64> = rooms
            .iter()
            .flat_map(|(_, s, _)| s.contour.iter())
            .map(|p| if along_x { p.0 .0 } else { p.1 .0 })
            .chain(here().flat_map(|(_, v)| v.iter().flat_map(|&(lo, hi)| [lo, hi])))
            .collect();
        cuts.sort_unstable();
        cuts.dedup();
        let mut out: Vec<(i64, i64, Vec<i64>)> = Vec::new();
        for w in cuts.windows(2) {
            for (lo, hi) in floor_along(!along_x, (w[0] + w[1]) / 2) {
                let on = here()
                    .filter(|(k, v)| {
                        lo < k.1 && k.1 < hi && v.iter().any(|&(a, b)| a <= w[0] && w[1] <= b)
                    })
                    .map(|(k, _)| k.1)
                    .collect();
                out.push((lo, hi, on));
            }
        }
        out.sort();
        out.dedup();
        out
    };
    // Sets of inner lines of one direction that close the gaps of every stretch, of the
    // fewest lines and one more.
    let sets = |along_x: bool| -> Vec<(Vec<i64>, (usize, i128))> {
        let across = sections(along_x);
        let dir = if along_x { GridDir::Y } else { GridDir::X };
        let mut cand: Vec<i64> = grid
            .iter()
            .filter(|g| g.dir == dir)
            .map(|g| g.pos_mm.0)
            .filter(|t| {
                across
                    .iter()
                    .any(|(lo, hi, on)| lo < t && t < hi && !on.contains(t))
            })
            .collect();
        cand.sort_unstable();
        cand.dedup();
        // The gaps between the lines with `pick`: all within the soft limit, how many are
        // narrow (two columns side by side), and the sum of their squares (in 100 mm),
        // smaller when they are even.
        let gaps = |pick: &[i64]| -> (bool, (usize, i128)) {
            let (mut ok, mut near, mut spread) = (true, 0usize, 0i128);
            for (lo, hi, on) in &across {
                let mut all: Vec<i64> = pick
                    .iter()
                    .copied()
                    .filter(|t| lo < t && t < hi)
                    .chain(on.iter().copied())
                    .chain([*lo, *hi])
                    .collect();
                all.sort_unstable();
                all.dedup();
                for w in all.windows(2) {
                    ok &= w[1] - w[0] <= r.span_soft_mm;
                    near += usize::from(w[1] - w[0] < r.span_near_mm);
                    spread += i128::from((w[1] - w[0]) / 100).pow(2);
                }
            }
            (ok, (near, spread))
        };
        let n = cand.len();
        let mut found: Vec<(Vec<i64>, (usize, i128))> = Vec::new();
        let mut first: Option<usize> = None;
        for k in 0..=n.min(6) {
            if first.is_some_and(|f| k > f + 1) {
                break;
            }
            // Every subset of `k` lines, in order.
            let mut idx: Vec<usize> = (0..k).collect();
            loop {
                let pick: Vec<i64> = idx.iter().map(|&i| cand[i]).collect();
                let (ok, spread) = gaps(&pick);
                if ok {
                    first.get_or_insert(k);
                    found.push((pick, spread));
                }
                // The next subset.
                let mut i = k;
                while i > 0 && idx[i - 1] == n - k + i - 1 {
                    i -= 1;
                }
                if i == 0 {
                    break;
                }
                idx[i - 1] += 1;
                for j in i..k {
                    idx[j] = idx[j - 1] + 1;
                }
            }
            if found.len() > 400 {
                break;
            }
        }
        if found.is_empty() {
            // No set closes every gap: every line of the grid inside.
            let spread = gaps(&cand).1;
            found.push((cand, spread));
        }
        found
    };
    let ys = sets(true);
    let xs = sets(false);
    // A line that goes on from the side of an open room or an outside wall is half as
    // dear as a new one: it adds columns only beyond its old end.
    let dear = |along_x: bool, pick: &[i64]| -> usize {
        pick.iter()
            .map(|&t| 2 - usize::from(lines.contains_key(&(along_x, t))))
            .sum()
    };
    // The lines of the edges an inner line crosses inside the floor.
    let crossed = |along_x: bool, pos: i64| -> Vec<(i64, i64)> {
        lines
            .iter()
            .filter(|(k, v)| k.0 != along_x && v.iter().any(|&(lo, hi)| lo <= pos && pos <= hi))
            .map(|(k, _)| if along_x { (k.1, pos) } else { (pos, k.1) })
            .collect()
    };
    // The flights of stairs a line would cut: no beam passes there at the floor above.
    let cut = |along_x: bool, pick: &[i64]| -> usize {
        pick.iter()
            .flat_map(|&t| arch.stairs.iter().map(move |s| (t, &s.rect)))
            .filter(|(t, r)| {
                let (lo, hi) = if along_x {
                    (r.min.1 .0, r.max.1 .0)
                } else {
                    (r.min.0 .0, r.max.0 .0)
                };
                lo < *t && *t < hi
            })
            .count()
    };
    // The columns of inner lines that stand in rooms, by the storeys they stand in.
    let mut bad: BTreeMap<(i64, i64), usize> = BTreeMap::new();
    type Key = (usize, usize, usize, i64, i128, Vec<i64>, Vec<i64>);
    let mut best: Option<(Key, usize, usize)> = None;
    for (yi, (yset, (ys_near, ys_spread))) in ys.iter().enumerate() {
        for (xi, (xset, (xs_near, xs_spread))) in xs.iter().enumerate() {
            let mut at: BTreeSet<(i64, i64)> = BTreeSet::new();
            for &x in xset {
                at.extend(yset.iter().map(|&y| (x, y)));
                at.extend(crossed(false, x));
            }
            for &y in yset {
                at.extend(crossed(true, y));
            }
            let stand: usize = at
                .iter()
                .map(|&(x, y)| *bad.entry((x, y)).or_insert_with(|| in_rooms(x, y).len()))
                .sum();
            let walls: i64 = xset.iter().map(|&x| wall_on(false, x)).sum::<i64>()
                + yset.iter().map(|&y| wall_on(true, y)).sum::<i64>();
            let key: Key = (
                cut(false, xset) + cut(true, yset),
                stand + xs_near + ys_near,
                dear(false, xset) + dear(true, yset),
                -walls,
                xs_spread + ys_spread,
                xset.clone(),
                yset.clone(),
            );
            if best.as_ref().is_none_or(|b| key < b.0) {
                best = Some((key, xi, yi));
            }
        }
    }
    if let Some((_, xi, yi)) = best {
        for &x in &xs[xi].0 {
            let floor = floor_along(false, x);
            lines.entry((false, x)).or_default().extend(floor);
        }
        for &y in &ys[yi].0 {
            let floor = floor_along(true, y);
            lines.entry((true, y)).or_default().extend(floor);
        }
    }
    for v in lines.values_mut() {
        v.sort_unstable();
        let mut merged: Vec<(i64, i64)> = Vec::new();
        for &(lo, hi) in v.iter() {
            match merged.last_mut() {
                Some(m) if lo <= m.1 => m.1 = m.1.max(hi),
                _ => merged.push((lo, hi)),
            }
        }
        *v = merged;
    }
    let on_line = |along_x: bool, pos: i64, t: i64| {
        lines
            .get(&(along_x, pos))
            .is_some_and(|v| v.iter().any(|&(lo, hi)| lo <= t && t <= hi))
    };
    // Columns: where two lines of beams cross, at the ends of the outside walls and at
    // the corners of the open rooms.
    let mut columns: BTreeSet<(i64, i64)> = corners.clone();
    for &(_, y) in lines.keys().filter(|k| k.0) {
        for &(_, x) in lines.keys().filter(|k| !k.0) {
            if on_line(true, y, x) && on_line(false, x, y) {
                columns.insert((x, y));
            }
        }
    }
    for run in runs.iter().filter(|r| r.id.is_some() && edge(r)) {
        for t in [run.lo, run.hi] {
            let (x, y) = if run.along_x {
                (t, run.pos)
            } else {
                (run.pos, t)
            };
            // An end of an outside wall that no other outside wall goes on from.
            let goes_on = runs.iter().any(|o| {
                o.id.is_some()
                    && edge(o)
                    && o.level == run.level
                    && !std::ptr::eq(o, run)
                    && if o.along_x {
                        o.pos == y && o.lo <= x && x <= o.hi
                    } else {
                        o.pos == x && o.lo <= y && y <= o.hi
                    }
            });
            if !goes_on {
                columns.insert((x, y));
            }
        }
    }
    let at = |along_x: bool, pos: i64, t: i64| if along_x { (t, pos) } else { (pos, t) };
    // Add columns at intermediate nodes until no span is over the soft limit or no node
    // is left to take; every round adds at least one column or stops.
    loop {
        let mut added = false;
        for (&(along_x, pos), ivs) in &lines {
            for &(lo, hi) in ivs {
                let mut on: Vec<i64> = columns
                    .iter()
                    .filter_map(|&(x, y)| {
                        let (t, p) = if along_x { (x, y) } else { (y, x) };
                        (p == pos && lo <= t && t <= hi).then_some(t)
                    })
                    .collect();
                on.sort_unstable();
                for w in on.windows(2) {
                    let (t0, t1) = (w[0], w[1]);
                    if t1 - t0 <= r.span_soft_mm {
                        continue;
                    }
                    let mid2 = t0 + t1;
                    let best = nodes
                        .iter()
                        .filter_map(|&(x, y)| {
                            let (t, p) = if along_x { (x, y) } else { (y, x) };
                            (p == pos && t0 < t && t < t1).then_some(t)
                        })
                        .min_by_key(|&t| ((2 * t - mid2).abs(), t));
                    if let Some(t) = best {
                        columns.insert(at(along_x, pos, t));
                        added = true;
                    }
                }
            }
        }
        if !added {
            break;
        }
    }
    let mut spans = Vec::new();
    for (&(along_x, pos), ivs) in &lines {
        for &(lo, hi) in ivs {
            let mut on: Vec<i64> = columns
                .iter()
                .filter_map(|&(x, y)| {
                    let (t, p) = if along_x { (x, y) } else { (y, x) };
                    (p == pos && lo <= t && t <= hi).then_some(t)
                })
                .collect();
            on.sort_unstable();
            for w in on.windows(2) {
                let (t0, t1) = (w[0], w[1]);
                let mut walls: Vec<WalId> = runs
                    .iter()
                    .filter(|run| {
                        run.along_x == along_x && run.pos == pos && run.lo < t1 && t0 < run.hi
                    })
                    .filter_map(|run| run.id.clone())
                    .collect();
                walls.sort();
                walls.dedup();
                spans.push(Span {
                    a: at(along_x, pos, t0),
                    b: at(along_x, pos, t1),
                    len_mm: t1 - t0,
                    walls,
                });
            }
        }
    }
    // Columns inside rooms, on every storey.
    let mut in_room: Vec<((i64, i64), SpcId)> = Vec::new();
    for &(x, y) in &columns {
        for (_, id) in in_rooms(x, y) {
            in_room.push(((x, y), id));
        }
    }
    in_room.sort();
    in_room.dedup();
    Frame {
        columns: columns.into_iter().collect(),
        spans,
        in_room,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{RoomKind, Space, Wall};
    use crate::units::{Mm, Xy};
    use crate::{GrdId, LvlId, WtpId};

    fn level(n: u64, z: i64) -> Level {
        Level {
            id: LvlId::new(n),
            name: format!("{n}"),
            elevation_mm: Mm(z),
            height_mm: Mm(3200),
            origin: None,
        }
    }

    fn axis(n: u64, dir: GridDir, pos: i64, from: i64, to: i64) -> GridAxis {
        GridAxis {
            id: GrdId::new(n),
            dir,
            pos_mm: Mm(pos),
            label: n.to_string(),
            from_mm: Mm(from),
            to_mm: Mm(to),
            origin: None,
        }
    }

    fn wall(n: u64, lvl: u64, a: (i64, i64), b: (i64, i64)) -> Wall {
        Wall {
            id: WalId::new(n),
            level: LvlId::new(lvl),
            a: Xy::new(a.0, a.1),
            b: Xy::new(b.0, b.1),
            wall_type: WtpId::new(1),
            height_mm: Mm(3200),
            height_b_mm: None,
            bends: Vec::new(),
            external: true,
            load_bearing: false,
            origin: None,
        }
    }

    fn room(n: u64, lvl: u64, x0: i64, y0: i64, x1: i64, y1: i64) -> Space {
        Space {
            id: SpcId::new(n),
            level: LvlId::new(lvl),
            kind: RoomKind::Living,
            name: "r".into(),
            contour: vec![
                Xy::new(x0, y0),
                Xy::new(x1, y0),
                Xy::new(x1, y1),
                Xy::new(x0, y1),
            ],
            net_area_m2: crate::units::Real(1.0),
            open_sides: Vec::new(),
            open_sky: None,
            origin: None,
        }
    }

    /// A box of 9 x 6 m: four columns, two spans of 9 m over the hard limit, none added
    /// without a node; with an axis at x = 4500 two columns join and every span holds.
    #[test]
    fn spans_and_intermediate_columns() {
        let r = FrameRules {
            span_soft_mm: 6000,
            span_hard_mm: 7500,
            span_near_mm: 1500,
        };
        let walls = vec![
            wall(1, 1, (0, 0), (9000, 0)),
            wall(2, 1, (9000, 0), (9000, 6000)),
            wall(3, 1, (9000, 6000), (0, 6000)),
            wall(4, 1, (0, 6000), (0, 0)),
        ];
        let arch = Arch {
            walls,
            spaces: vec![room(1, 1, 0, 0, 9000, 6000)],
            ..Arch::default()
        };
        let mut grid = vec![
            axis(1, GridDir::X, 0, 0, 6000),
            axis(2, GridDir::X, 9000, 0, 6000),
            axis(3, GridDir::Y, 0, 0, 9000),
            axis(4, GridDir::Y, 6000, 0, 9000),
        ];
        let f = light_frame(&[level(1, 0)], &grid, &arch, &r);
        assert_eq!(f.columns.len(), 4);
        assert_eq!(f.over_hard(&r).count(), 2);
        assert!(f.in_room.is_empty());
        grid.push(axis(5, GridDir::X, 4500, 0, 6000));
        let f = light_frame(&[level(1, 0)], &grid, &arch, &r);
        assert_eq!(f.columns.len(), 6);
        assert_eq!(f.over_hard(&r).count(), 0);
        assert_eq!(f.over_soft(&r), 0);
    }

    /// The walls inside do not make columns: a box of 6 x 5 m on two storeys with
    /// partitions upstairs stands on its four corners.
    #[test]
    fn columns_only_where_the_frame_needs_them() {
        let r = frame_rules();
        let mut walls = vec![
            wall(1, 1, (0, 0), (6000, 0)),
            wall(2, 1, (6000, 0), (6000, 5000)),
            wall(3, 1, (6000, 5000), (0, 5000)),
            wall(4, 1, (0, 5000), (0, 0)),
        ];
        for (i, w) in walls.clone().iter().enumerate() {
            let mut u = w.clone();
            u.id = WalId::new(10 + i as u64);
            u.level = LvlId::new(2);
            walls.push(u);
        }
        // Upstairs: a partition from the south side to the middle, then along x.
        let mut inner = [
            wall(20, 2, (3000, 0), (3000, 2500)),
            wall(21, 2, (0, 2500), (3000, 2500)),
        ];
        for w in inner.iter_mut() {
            w.external = false;
        }
        walls.extend(inner);
        let arch = Arch {
            walls,
            spaces: vec![room(1, 1, 0, 0, 6000, 5000), room(2, 2, 0, 0, 6000, 5000)],
            ..Arch::default()
        };
        let grid = vec![
            axis(1, GridDir::X, 0, 0, 5000),
            axis(2, GridDir::X, 3000, 0, 5000),
            axis(3, GridDir::X, 6000, 0, 5000),
            axis(4, GridDir::Y, 0, 0, 6000),
            axis(5, GridDir::Y, 2500, 0, 6000),
            axis(6, GridDir::Y, 5000, 0, 6000),
        ];
        let f = light_frame(&[level(1, 0), level(2, 3200)], &grid, &arch, &r);
        assert_eq!(f.columns, vec![(0, 0), (0, 5000), (6000, 0), (6000, 5000)]);
        assert!(f.in_room.is_empty());
        assert_eq!(f.over_soft(&r), 0);
    }

    /// A box of 9 x 9 m needs a line of beams inside each way: of the axes it takes the
    /// pair whose crossing lies in the partitions of both storeys, not in a room.
    #[test]
    fn inner_lines_meet_in_the_walls() {
        let r = frame_rules();
        let mut walls = Vec::new();
        for (lvl, base) in [(1u64, 0u64), (2, 10)] {
            walls.push(wall(base + 1, lvl, (0, 0), (9000, 0)));
            walls.push(wall(base + 2, lvl, (9000, 0), (9000, 9000)));
            walls.push(wall(base + 3, lvl, (9000, 9000), (0, 9000)));
            walls.push(wall(base + 4, lvl, (0, 9000), (0, 0)));
            let mut a = wall(base + 5, lvl, (4500, 0), (4500, 9000));
            let mut b = wall(base + 6, lvl, (0, 4200), (9000, 4200));
            a.external = false;
            b.external = false;
            walls.push(a);
            walls.push(b);
        }
        // A partition downstairs only, at y = 5000: a crossing there would stand in a
        // room upstairs.
        let mut c = wall(30, 1, (0, 5000), (4500, 5000));
        c.external = false;
        walls.push(c);
        let mut spaces = Vec::new();
        for (lvl, base) in [(1u64, 0u64), (2, 10)] {
            spaces.push(room(base + 1, lvl, 0, 0, 4500, 4200));
            spaces.push(room(base + 2, lvl, 4500, 0, 9000, 4200));
            spaces.push(room(base + 3, lvl, 0, 4200, 4500, 9000));
            spaces.push(room(base + 4, lvl, 4500, 4200, 9000, 9000));
        }
        let arch = Arch {
            walls,
            spaces,
            ..Arch::default()
        };
        let grid = vec![
            axis(1, GridDir::X, 0, 0, 9000),
            axis(2, GridDir::X, 4500, 0, 9000),
            axis(3, GridDir::X, 9000, 0, 9000),
            axis(4, GridDir::Y, 0, 0, 9000),
            axis(5, GridDir::Y, 4200, 0, 9000),
            axis(6, GridDir::Y, 5000, 0, 9000),
            axis(7, GridDir::Y, 9000, 0, 9000),
        ];
        let f = light_frame(&[level(1, 0), level(2, 3200)], &grid, &arch, &r);
        assert_eq!(f.columns.len(), 9);
        assert!(f.columns.contains(&(4500, 4200)));
        assert!(!f.columns.contains(&(4500, 5000)));
        assert!(f.in_room.is_empty());
        assert_eq!(f.over_soft(&r), 0);
    }

    /// A house of 10 x 11 m with a carport of 4 x 5 m before it: the side of the carport
    /// lies on the axis x = 4000 but carries nothing inside the house, so the frame goes
    /// on along it there, rather than along the axis in the middle of the house.
    #[test]
    fn a_line_counts_as_far_as_it_runs() {
        let r = frame_rules();
        let walls = vec![
            wall(1, 1, (0, 0), (10000, 0)),
            wall(2, 1, (10000, 0), (10000, 11000)),
            wall(3, 1, (10000, 11000), (0, 11000)),
            wall(4, 1, (0, 11000), (0, 0)),
        ];
        let mut carport = room(2, 1, 0, -5000, 4000, 0);
        carport.kind = RoomKind::Carport;
        let arch = Arch {
            walls,
            spaces: vec![room(1, 1, 0, 0, 10000, 11000), carport],
            ..Arch::default()
        };
        let grid = vec![
            axis(1, GridDir::X, 0, -5000, 11000),
            axis(2, GridDir::X, 4000, -5000, 11000),
            axis(3, GridDir::X, 5000, -5000, 11000),
            axis(4, GridDir::X, 10000, -5000, 11000),
            axis(5, GridDir::Y, -5000, 0, 10000),
            axis(6, GridDir::Y, 0, 0, 10000),
            axis(7, GridDir::Y, 5500, 0, 10000),
            axis(8, GridDir::Y, 11000, 0, 10000),
        ];
        let f = light_frame(&[level(1, 0)], &grid, &arch, &r);
        let along: Vec<(i64, i64)> = f
            .spans
            .iter()
            .filter(|s| s.a.0 == 4000 && s.b.0 == 4000)
            .map(|s| (s.a.1, s.b.1))
            .collect();
        assert_eq!(along, [(-5000, 0), (0, 5500), (5500, 11000)]);
        assert!(f.spans.iter().all(|s| (s.a.0, s.b.0) != (5000, 5000)));
        assert_eq!(f.over_soft(&r), 0);
    }

    /// A line through the flight of a stair is the last choice, with a wall on it too; two
    /// lines side by side are avoided where one of them does.
    #[test]
    fn no_line_through_a_stair_and_none_side_by_side() {
        let r = frame_rules();
        let mut walls = vec![
            wall(1, 1, (0, 0), (9000, 0)),
            wall(2, 1, (9000, 0), (9000, 6000)),
            wall(3, 1, (9000, 6000), (0, 6000)),
            wall(4, 1, (0, 6000), (0, 0)),
        ];
        let mut inner = wall(5, 1, (4500, 0), (4500, 6000));
        inner.external = false;
        walls.push(inner);
        let mut arch = Arch {
            walls,
            spaces: vec![
                room(1, 1, 0, 0, 4500, 6000),
                room(2, 1, 4500, 0, 9000, 6000),
                room(3, 2, 0, 0, 9000, 6000),
            ],
            ..Arch::default()
        };
        let grid = vec![
            axis(1, GridDir::X, 0, 0, 6000),
            axis(2, GridDir::X, 4500, 0, 6000),
            axis(3, GridDir::X, 5400, 0, 6000),
            axis(4, GridDir::X, 9000, 0, 6000),
            axis(5, GridDir::Y, 0, 0, 9000),
            axis(6, GridDir::Y, 6000, 0, 9000),
        ];
        let levels = [level(1, 0), level(2, 3200)];
        let line = |arch: &Arch| -> Vec<i64> {
            let f = light_frame(&levels, &grid, arch, &r);
            let mut x: Vec<i64> = f.columns.iter().map(|c| c.0).collect();
            x.dedup();
            x
        };
        assert_eq!(line(&arch), [0, 4500, 9000]);
        arch.stairs.push(crate::model::Stair {
            id: crate::StrId::new(1),
            from: LvlId::new(1),
            to: LvlId::new(2),
            kind: crate::model::StairKind::Straight,
            rect: crate::model::Rect {
                min: Xy::new(4000, 1500),
                max: Xy::new(5000, 5000),
            },
            risers: 18,
            tread_mm: Mm(260),
            width_mm: Mm(1000),
            start: None,
            hand: None,
            origin: None,
        });
        assert_eq!(line(&arch), [0, 5400, 9000]);
    }
}
