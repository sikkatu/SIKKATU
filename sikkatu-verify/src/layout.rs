// SPDX-License-Identifier: AGPL-3.0-or-later
//! How the rooms, walls, openings and stairs of an orthogonal plan sit against each
//! other: the sides of a room with the side its inside lies on, the rooms on each side
//! of a stretch of a line, where an opening lies along its wall, the stretches of two
//! rooms with no wall between them, a stair in its rooms. The check `plan` judges
//! daylight, the way in and the openings by these; the generator of plans places doors
//! and windows by the same ones, so what it places the check accepts.
//!
//! A line is `along_x` (y = `pos`, positions are x) or not (x = `pos`, positions are y);
//! "high" is the side of the larger coordinate across the line.

use sikkatu_model::{Opening, Space, Wall, Xy};

/// A side of an orthogonal contour on its line, with the side the room lies on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct RoomSide {
    pub along_x: bool,
    pub pos: i64,
    pub lo: i64,
    pub hi: i64,
    /// The room lies on the high side of the line.
    pub inside_high: bool,
}

/// Twice the signed area of a contour: positive when it runs counterclockwise.
pub fn signed_area2(c: &[Xy]) -> i128 {
    let n = c.len();
    (0..n)
        .map(|i| {
            let (p, q) = (c[i], c[(i + 1) % n]);
            i128::from(p.0 .0) * i128::from(q.1 .0) - i128::from(q.0 .0) * i128::from(p.1 .0)
        })
        .sum()
}

/// The axis-parallel sides of a contour; slanted ones are left out.
pub fn room_sides(c: &[Xy]) -> Vec<RoomSide> {
    let ccw = signed_area2(c) > 0;
    let n = c.len();
    let mut out = Vec::new();
    for i in 0..n {
        let (p, q) = (c[i], c[(i + 1) % n]);
        if p.1 == q.1 && p.0 != q.0 {
            // Along x: going +x the inside is on the left (high y) when counterclockwise.
            let plus = q.0 .0 > p.0 .0;
            out.push(RoomSide {
                along_x: true,
                pos: p.1 .0,
                lo: p.0 .0.min(q.0 .0),
                hi: p.0 .0.max(q.0 .0),
                inside_high: plus == ccw,
            });
        } else if p.0 == q.0 && p.1 != q.1 {
            // Along y: going +y the left is low x.
            let plus = q.1 .0 > p.1 .0;
            out.push(RoomSide {
                along_x: false,
                pos: p.0 .0,
                lo: p.1 .0.min(q.1 .0),
                hi: p.1 .0.max(q.1 .0),
                inside_high: plus != ccw,
            });
        }
    }
    out
}

/// A wall on its line: the stretch it covers, and whether `a` is at the low end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WallLine {
    pub along_x: bool,
    pub pos: i64,
    pub lo: i64,
    pub hi: i64,
    pub a_low: bool,
}

/// The line of an axis-parallel wall; none for a slanted one or one of zero length.
pub fn wall_line(w: &Wall) -> Option<WallLine> {
    let (a, b) = (w.a, w.b);
    if a.1 == b.1 && a.0 != b.0 {
        Some(WallLine {
            along_x: true,
            pos: a.1 .0,
            lo: a.0 .0.min(b.0 .0),
            hi: a.0 .0.max(b.0 .0),
            a_low: a.0 .0 < b.0 .0,
        })
    } else if a.0 == b.0 && a.1 != b.1 {
        Some(WallLine {
            along_x: false,
            pos: a.0 .0,
            lo: a.1 .0.min(b.1 .0),
            hi: a.1 .0.max(b.1 .0),
            a_low: a.1 .0 < b.1 .0,
        })
    } else {
        None
    }
}

impl WallLine {
    /// The position on the line of a point `t` mm from `a` along the wall.
    pub fn at(&self, t: i64) -> i64 {
        if self.a_low {
            self.lo + t
        } else {
            self.hi - t
        }
    }

    /// `t` from `a` of a position on the line.
    pub fn from_a(&self, x: i64) -> i64 {
        if self.a_low {
            x - self.lo
        } else {
            self.hi - x
        }
    }

    /// The stretch of the line an opening takes: from its near jamb `offset_mm` from `a`
    /// to its far jamb.
    pub fn span_of(&self, o: &Opening) -> (i64, i64) {
        let p = self.at(o.offset_mm.0);
        let q = self.at(o.offset_mm.0 + o.width_mm.0);
        (p.min(q), p.max(q))
    }

    pub fn len(&self) -> i64 {
        self.hi - self.lo
    }

    pub fn is_empty(&self) -> bool {
        self.hi <= self.lo
    }
}

/// The room on the `high` side of the stretch `[lo, hi]` of a line among `rooms`
/// (indices of `spaces`): the one with a side on the line, facing that way, that holds
/// the whole stretch.
pub fn room_at(
    spaces: &[&Space],
    rooms: &[usize],
    along_x: bool,
    pos: i64,
    lo: i64,
    hi: i64,
    high: bool,
) -> Option<usize> {
    rooms.iter().copied().find(|&i| {
        room_sides(&spaces[i].contour).iter().any(|s| {
            s.along_x == along_x
                && s.pos == pos
                && s.inside_high == high
                && s.lo <= lo
                && hi <= s.hi
        })
    })
}

/// Intervals of `[lo, hi]` not covered by any of `cover`, in order.
pub fn uncovered(lo: i64, hi: i64, cover: &[(i64, i64)]) -> Vec<(i64, i64)> {
    let mut c: Vec<(i64, i64)> = cover
        .iter()
        .map(|&(a, b)| (a.max(lo), b.min(hi)))
        .filter(|(a, b)| a < b)
        .collect();
    c.sort_unstable();
    let mut out = Vec::new();
    let mut at = lo;
    for (a, b) in c {
        if a > at {
            out.push((at, a));
        }
        at = at.max(b);
    }
    if at < hi {
        out.push((at, hi));
    }
    out
}

/// The stretches of the line `(along_x, pos)` that walls of one storey cover.
pub fn wall_cover(walls: &[&Wall], along_x: bool, pos: i64) -> Vec<(i64, i64)> {
    walls
        .iter()
        .filter_map(|w| wall_line(w))
        .filter(|l| l.along_x == along_x && l.pos == pos)
        .map(|l| (l.lo, l.hi))
        .collect()
}

/// The stretches two rooms of one storey share with no wall on them, each as a side of
/// `a`: the rooms face each other across one line and nothing stands between them there.
pub fn open_stretches(a: &Space, b: &Space, walls: &[&Wall]) -> Vec<RoomSide> {
    let mut out = Vec::new();
    for sa in room_sides(&a.contour) {
        for sb in room_sides(&b.contour) {
            if sa.along_x != sb.along_x || sa.pos != sb.pos || sa.inside_high == sb.inside_high {
                continue;
            }
            let (lo, hi) = (sa.lo.max(sb.lo), sa.hi.min(sb.hi));
            if lo >= hi {
                continue;
            }
            let cover = wall_cover(walls, sa.along_x, sa.pos);
            for (x, y) in uncovered(lo, hi, &cover) {
                out.push(RoomSide { lo: x, hi: y, ..sa });
            }
        }
    }
    out
}

/// The longest of [`open_stretches`].
pub fn open_between(a: &Space, b: &Space, walls: &[&Wall]) -> i64 {
    longest(&open_stretches(a, b, walls))
}

fn longest(v: &[RoomSide]) -> i64 {
    v.iter().map(|s| s.hi - s.lo).max().unwrap_or(0)
}

/// The stretches of the sides of `s` that face no room of its storey and have no wall:
/// open to the outside.
pub fn outside_stretches(s: &Space, others: &[&Space], walls: &[&Wall]) -> Vec<RoomSide> {
    let mut out = Vec::new();
    for side in room_sides(&s.contour) {
        let mut cover = wall_cover(walls, side.along_x, side.pos);
        for o in others {
            for so in room_sides(&o.contour) {
                if so.along_x == side.along_x
                    && so.pos == side.pos
                    && so.inside_high != side.inside_high
                {
                    cover.push((so.lo, so.hi));
                }
            }
        }
        for (x, y) in uncovered(side.lo, side.hi, &cover) {
            out.push(RoomSide {
                lo: x,
                hi: y,
                ..side
            });
        }
    }
    out
}

/// The longest of [`outside_stretches`].
pub fn open_to_outside(s: &Space, others: &[&Space], walls: &[&Wall]) -> i64 {
    longest(&outside_stretches(s, others, walls))
}

/// Whether `(x, y)` lies inside the orthogonal contour or on it.
pub fn holds_point(c: &[Xy], x: i64, y: i64) -> bool {
    let n = c.len();
    // On a side.
    for i in 0..n {
        let (p, q) = (c[i], c[(i + 1) % n]);
        let (x0, x1) = (p.0 .0.min(q.0 .0), p.0 .0.max(q.0 .0));
        let (y0, y1) = (p.1 .0.min(q.1 .0), p.1 .0.max(q.1 .0));
        if (p.1 == q.1 && y == p.1 .0 && x0 <= x && x <= x1)
            || (p.0 == q.0 && x == p.0 .0 && y0 <= y && y <= y1)
        {
            return true;
        }
    }
    // Crossings of the ray to +x, in doubled coordinates so no vertex is hit.
    let (px, py) = (2 * i128::from(x), 2 * i128::from(y) + 1);
    let mut inside = false;
    for i in 0..n {
        let (p, q) = (c[i], c[(i + 1) % n]);
        if p.0 != q.0 {
            continue;
        }
        let ex = 2 * i128::from(p.0 .0);
        let (ya, yb) = (2 * i128::from(p.1 .0), 2 * i128::from(q.1 .0));
        if (ya.min(yb) < py && py < ya.max(yb)) && ex > px {
            inside = !inside;
        }
    }
    inside
}

/// Whether the rectangle `(x0, y0)–(x1, y1)` lies inside the orthogonal contour: its
/// corners and its middle inside or on it and no corner of the contour strictly inside it.
pub fn holds_rect(c: &[Xy], x0: i64, y0: i64, x1: i64, y1: i64) -> bool {
    let corners = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)];
    if !corners.iter().all(|&(x, y)| holds_point(c, x, y)) {
        return false;
    }
    if !holds_point(c, (x0 + x1) / 2, (y0 + y1) / 2) {
        return false;
    }
    !c.iter()
        .any(|v| x0 < v.0 .0 && v.0 .0 < x1 && y0 < v.1 .0 && v.1 .0 < y1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x0: i64, y0: i64, x1: i64, y1: i64) -> Vec<Xy> {
        vec![
            Xy::new(x0, y0),
            Xy::new(x1, y0),
            Xy::new(x1, y1),
            Xy::new(x0, y1),
        ]
    }

    #[test]
    fn sides_know_where_the_room_is() {
        let s = room_sides(&rect(0, 0, 4000, 3000));
        // South side: the room above it; east side: the room to the west.
        assert!(s.contains(&RoomSide {
            along_x: true,
            pos: 0,
            lo: 0,
            hi: 4000,
            inside_high: true
        }));
        assert!(s.contains(&RoomSide {
            along_x: false,
            pos: 4000,
            lo: 0,
            hi: 3000,
            inside_high: false
        }));
        // The same contour clockwise gives the same sides.
        let mut cw = rect(0, 0, 4000, 3000);
        cw.reverse();
        let mut a = room_sides(&cw);
        let mut b = s.clone();
        a.sort();
        b.sort();
        assert_eq!(a, b);
    }

    #[test]
    fn points_rects_and_gaps() {
        // An L: a 4000 square without its north-east quarter.
        let l = vec![
            Xy::new(0, 0),
            Xy::new(4000, 0),
            Xy::new(4000, 2000),
            Xy::new(2000, 2000),
            Xy::new(2000, 4000),
            Xy::new(0, 4000),
        ];
        assert!(holds_point(&l, 1000, 3000) && !holds_point(&l, 3000, 3000));
        assert!(holds_point(&l, 4000, 1000) && holds_point(&l, 2000, 3000));
        assert!(holds_rect(&l, 0, 0, 4000, 2000) && !holds_rect(&l, 0, 0, 3000, 3000));
        assert_eq!(
            uncovered(0, 10, &[(2, 4), (3, 6), (8, 12)]),
            vec![(0, 2), (6, 8)]
        );
    }
}
