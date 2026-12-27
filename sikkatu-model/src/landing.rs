// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the far edge of the landing of a U-shaped stair rests on (PR 4.9). The landing goes into
//! the wall there and lies on it, where it is a wall of blocks or bricks so thick that enough of
//! it is left behind the landing. A panel made in a factory comes when the frame stands and has no
//! room for a landing, and a thin wall would be cut through: there the landing ends at the face of
//! the wall, and its edge has to be held by something of its own.

use crate::catalog::{STAIR_BEARING_MM, STAIR_WALL_LEAST_MM};
use crate::facade::type_of;
use crate::{MaterialKind, Project, Stair, StairKind, StairStart, Wall};

/// What is at the far edge of a landing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    /// Walls that bear it: it goes so far into them, mm.
    In(i64),
    /// A panel that does not, so thick.
    Panel(i64),
    /// A wall that is too thin for it, so thick.
    Thin(i64),
    /// No wall, or none along all of it.
    Open,
}

impl Edge {
    /// How far the landing goes on past the rectangle of its stair, mm.
    pub fn bearing_mm(self) -> i64 {
        match self {
            Edge::In(mm) => mm,
            _ => 0,
        }
    }
}

/// What the landing of `s` has at its far edge; none of a stair without such a landing.
pub fn edge(p: &Project, s: &Stair) -> Option<Edge> {
    if s.kind != StairKind::UShape {
        return None;
    }
    let ([x0, y0], [x1, y1]) = (
        [s.rect.min.0 .0, s.rect.min.1 .0],
        [s.rect.max.0 .0, s.rect.max.1 .0],
    );
    // Whether the edge runs along X, where it is, whether the stair ends there with the larger
    // coordinate, and from where to where it goes.
    let (along_x, at, up, ends) = match s.start_or_default() {
        StairStart::XMin => (false, x1, true, [y0, y1]),
        StairStart::XMax => (false, x0, false, [y0, y1]),
        StairStart::YMin => (true, y1, true, [x0, x1]),
        StairStart::YMax => (true, y0, false, [x0, x1]),
    };
    let zone = match up {
        true => [at, at + STAIR_BEARING_MM],
        false => [at - STAIR_BEARING_MM, at],
    };
    let mut held: Vec<[i64; 2]> = Vec::new();
    let mut other: Option<Edge> = None;
    for w in p.arch.walls.iter().filter(|w| w.level == s.from) {
        let Some((core, along)) = core(p, w, along_x) else {
            continue;
        };
        if core[1] <= zone[0] || zone[1] <= core[0] || along[1] <= ends[0] || ends[1] <= along[0] {
            continue;
        }
        let Some(ty) = type_of(p, w) else { continue };
        let of = p.lib.materials.iter().find(|m| m.id == ty.material);
        let thick = ty.thickness_mm.0;
        if of.is_some_and(|m| m.kind == MaterialKind::Panel) {
            other = Some(Edge::Panel(thick));
        } else if thick < STAIR_WALL_LEAST_MM {
            other = other.or(Some(Edge::Thin(thick)));
        } else {
            held.push(along);
        }
    }
    held.sort_unstable();
    let to = held
        .iter()
        .fold(ends[0], |to, h| if h[0] <= to { to.max(h[1]) } else { to });
    Some(match other {
        Some(o) => o,
        None if to >= ends[1] => Edge::In(STAIR_BEARING_MM),
        None => Edge::Open,
    })
}

/// The two faces of the core of a wall that goes along X, or along Y, across it, and its ends
/// along it; none of one that goes another way.
fn core(p: &Project, w: &Wall, along_x: bool) -> Option<([i64; 2], [i64; 2])> {
    let ([ax, ay], [bx, by]) = ([w.a.0 .0, w.a.1 .0], [w.b.0 .0, w.b.1 .0]);
    let (at, a, b) = match along_x {
        true if ay == by && ax != bx => (ay, ax, bx),
        false if ax == bx && ay != by => (ax, ay, by),
        _ => return None,
    };
    let [inside, outside] = type_of(p, w)?.faces().map(|v| v as i64);
    // The rooms are on the left of the way from `a` to `b`.
    let (low, high) = match (a < b) == along_x {
        true => (outside, inside),
        false => (inside, outside),
    };
    Some(([at - low, at + high], [a.min(b), a.max(b)]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{from_json_str, Mm};

    fn house() -> Project {
        let text = include_str!("../../tests/fixtures/house-a/project.json");
        from_json_str(text).unwrap()
    }

    /// The stair of the house has its landing at an outside wall of blocks of 200 mm, its edge at
    /// the face of the wall.
    fn far(p: &mut Project) -> &mut crate::WallType {
        let wall = p.arch.walls.iter().find(|w| w.id.as_str() == "wal-7");
        let ty = wall.unwrap().wall_type.clone();
        p.lib.wall_types.iter_mut().find(|t| t.id == ty).unwrap()
    }

    #[test]
    fn a_landing_lies_on_a_wall_of_blocks() {
        let mut p = house();
        let of = |p: &Project| edge(p, &p.arch.stairs[0]);
        assert_eq!(of(&p), Some(Edge::In(100)));
        assert_eq!(of(&p).unwrap().bearing_mm(), 100);
        // 50 mm of the wall are left behind it, and that is the least.
        far(&mut p).thickness_mm = Mm(150);
        assert_eq!(of(&p), Some(Edge::In(100)));
        far(&mut p).thickness_mm = Mm(140);
        assert_eq!(of(&p), Some(Edge::Thin(140)));
        assert_eq!(of(&p).unwrap().bearing_mm(), 0);
        // A straight stair has no landing at a wall.
        p.arch.stairs[0].kind = StairKind::Straight;
        assert_eq!(of(&p), None);
    }

    #[test]
    fn a_panel_bears_no_landing() {
        let mut p = house();
        let material = far(&mut p).material.clone();
        let of = |p: &Project| edge(p, &p.arch.stairs[0]);
        let m = p.lib.materials.iter_mut().find(|m| m.id == material);
        m.unwrap().kind = MaterialKind::Panel;
        assert_eq!(of(&p), Some(Edge::Panel(200)));
    }

    #[test]
    fn a_landing_beside_no_wall_is_open() {
        let mut p = house();
        p.arch.walls.retain(|w| w.id.as_str() != "wal-7");
        assert_eq!(edge(&p, &p.arch.stairs[0]), Some(Edge::Open));
    }
}
