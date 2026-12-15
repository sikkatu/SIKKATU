// SPDX-License-Identifier: AGPL-3.0-or-later
//! The light frame of a plan: where the columns stand and how long the beams between
//! them are, worked out from the grid and the walls before the frame exists (numbers in
//! `data/struct_rules.json`). `sikkatu-struct` gives it to the generator as
//! `derive_frame`; the check `plan` of `sikkatu-verify` judges the spans and the
//! columns inside rooms by it. Both read this one function, so a
//! variant the generator keeps is one the check passes.
//!
//! A column stands at a node of the grid where walls of the two directions meet on any
//! storey, where a wall ends, and at the corners of the open rooms (a terrace, a
//! carport). Beams run along the walls and the sides of the open rooms; where two
//! neighbouring columns on such a line are farther apart than the soft limit, a column
//! is added at the node between them nearest the middle, while there is one. A span
//! over the hard limit is `span-over-limit`.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use serde::Deserialize;

use crate::ids::{SpcId, WalId};
use crate::model::{Arch, GridAxis, GridDir, Level};
use crate::program::plan_rules;
use crate::units::poly;

/// `data/struct_rules.json`.
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct FrameRules {
    pub span_soft_mm: i64,
    pub span_hard_mm: i64,
}

/// The numbers of the frame, read once.
pub fn frame_rules() -> FrameRules {
    #[derive(Deserialize)]
    struct File {
        #[allow(dead_code)]
        note: String,
        span_soft_mm: i64,
        span_hard_mm: i64,
    }
    static R: OnceLock<FrameRules> = OnceLock::new();
    *R.get_or_init(|| {
        let f: File = serde_json::from_str(include_str!("../../data/struct_rules.json"))
            .expect("data/struct_rules.json has note, span_soft_mm, span_hard_mm");
        FrameRules {
            span_soft_mm: f.span_soft_mm,
            span_hard_mm: f.span_hard_mm,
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
    /// Columns strictly inside a room of the lowest storey and not in one of its walls.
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
    let mut columns: BTreeSet<(i64, i64)> = BTreeSet::new();
    for &(x, y) in &nodes {
        let mut arms = [false; 4]; // +x, -x, +y, -y
        for run in &runs {
            if run.id.is_none() {
                continue;
            }
            if run.along_x && run.pos == y {
                arms[0] |= run.lo <= x && x < run.hi;
                arms[1] |= run.lo < x && x <= run.hi;
            } else if !run.along_x && run.pos == x {
                arms[2] |= run.lo <= y && y < run.hi;
                arms[3] |= run.lo < y && y <= run.hi;
            }
        }
        let n = arms.iter().filter(|&&a| a).count();
        let both = (arms[0] || arms[1]) && (arms[2] || arms[3]);
        if both || n == 1 || corners.contains(&(x, y)) {
            columns.insert((x, y));
        }
    }
    // Lines that carry beams: the union of the runs of every storey on one line.
    let mut lines: BTreeMap<(bool, i64), Vec<(i64, i64)>> = BTreeMap::new();
    for run in &runs {
        lines
            .entry((run.along_x, run.pos))
            .or_default()
            .push((run.lo, run.hi));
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
    // Columns inside rooms of the lowest storey.
    let mut in_room = Vec::new();
    if let Some(low) = order.first() {
        let low_runs: Vec<&Run> = runs
            .iter()
            .filter(|run| run.level == 0 && run.id.is_some())
            .collect();
        for &(x, y) in &columns {
            let in_wall = low_runs.iter().any(|run| {
                if run.along_x {
                    run.pos == y && run.lo <= x && x <= run.hi
                } else {
                    run.pos == x && run.lo <= y && y <= run.hi
                }
            });
            if in_wall {
                continue;
            }
            let pt = sikkatu_geom::Pt::new(x, y);
            if let Some(s) = arch
                .spaces
                .iter()
                .filter(|s| s.level == low.id)
                .find(|s| poly(&s.contour).contains(pt))
            {
                in_room.push(((x, y), s.id.clone()));
            }
        }
    }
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

    /// A wall of the upper storey that ends inside a room of the lower one puts a column
    /// there.
    #[test]
    fn a_column_inside_a_room_below() {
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
        // Upstairs: a wall from the south side to the middle, then along x.
        walls.push(wall(20, 2, (3000, 0), (3000, 2500)));
        walls.push(wall(21, 2, (0, 2500), (3000, 2500)));
        let arch = Arch {
            walls,
            spaces: vec![room(1, 1, 0, 0, 6000, 5000)],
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
        assert_eq!(f.in_room, vec![((3000, 2500), SpcId::new(1))]);
        assert!(f.columns.contains(&(3000, 0)));
        assert!(!f.columns.contains(&(3000, 5000)));
    }
}
