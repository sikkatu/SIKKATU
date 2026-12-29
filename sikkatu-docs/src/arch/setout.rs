// SPDX-License-Identifier: AGPL-3.0-or-later
//! What a house is set out by: the rectangle of its axes one begins with, and every point of the
//! plot, of its axes, its outside walls, its columns and its piles for who has an instrument
//! (`setout.csv`).

use std::cmp::Reverse;

use sikkatu_geom::{joined, Poly, Shape};
use sikkatu_model::design::Design;
use sikkatu_model::facade::{corner, type_of};
use sikkatu_model::terrace::parapet_of;
use sikkatu_model::units::poly;
use sikkatu_model::{cmp_ids, GridAxis, GridDir, Level, Project, Wall};

use super::blocks::{boxed, rect};
use super::storey::Along;
use super::storeys;
use crate::paper::P2;
use crate::quantities::table::{Cell, Table};
use crate::quantities::words::mark;

/// The axes across x and those across y, in their order.
pub(super) fn axes(p: &Project) -> [Vec<&GridAxis>; 2] {
    [GridDir::X, GridDir::Y].map(|dir| {
        let mut own: Vec<&GridAxis> = p.grid.iter().filter(|g| g.dir == dir).collect();
        own.sort_by_key(|g| g.pos_mm.0);
        own
    })
}

/// The outlines of the outside walls of a storey with all that covers them.
pub(super) fn walls(p: &Project, level: &Level) -> Vec<Vec<P2>> {
    let all = joined(&strips(p, level), &[]).unwrap_or_default().shapes;
    all.iter().map(|s| ring(&s.outer)).collect()
}

fn ring(r: &Poly) -> Vec<P2> {
    r.points()
        .iter()
        .map(|q| [q.x as f64, q.y as f64])
        .collect()
}

fn strips(p: &Project, level: &Level) -> Vec<Shape> {
    let own = p
        .arch
        .walls
        .iter()
        .filter(|w| w.external && w.level == level.id);
    let own = own.filter(|w| parapet_of(p, w).is_none());
    own.filter_map(|w| {
        let (line, ty) = (Along::of(w)?, type_of(p, w)?);
        let [inside, core] = ty.faces();
        let face = core + ty.outside_mm() as f64;
        // Round the corners.
        let end = |last: bool| match corner(&p.arch.walls, w, last) {
            Some(true) => face,
            Some(false) => inside,
            None => 0.0,
        };
        Some(boxed(&line.strip(
            [-end(false), line.long + end(true)],
            [-inside, face],
        )))
    })
    .collect()
}

/// Four axes with the house on all of the rectangle between them: one sets out its corners, checks
/// them by the diagonals and measures everything else from its sides.
pub(super) struct Base<'p> {
    pub x: [&'p GridAxis; 2],
    pub y: [&'p GridAxis; 2],
}

impl<'p> Base<'p> {
    /// The largest one; of a house that covers none, that of its outermost axes. None without two
    /// axes each way.
    pub fn of(p: &'p Project) -> Option<Base<'p>> {
        let ground = storeys(p).first().copied()?;
        let [x, y] = axes(p);
        let pairs = |all: &[&'p GridAxis]| -> Vec<[&'p GridAxis; 2]> {
            let from = all.iter().enumerate();
            from.flat_map(|(i, a)| all[i + 1..].iter().map(|b| [*a, *b]))
                .collect()
        };
        let (xs, ys) = (pairs(&x), pairs(&y));
        let all = xs
            .iter()
            .flat_map(|x| ys.iter().map(|y| Base { x: *x, y: *y }));
        let mut all: Vec<Base> = all.collect();
        all.sort_by_key(|b| Reverse(b.sides()[0] * b.sides()[1]));
        // The rooms with the walls round them.
        let mut house = strips(p, ground);
        let own = p.arch.spaces.iter().filter(|s| s.level == ground.id);
        house.extend(own.map(|s| poly(&s.contour).into()));
        let covered = |b: &Base| {
            let [[x0, y0], _, [x1, y1], _] = b.at();
            let bare = joined(&[rect([x0, x1], [y0, y1])], &house);
            bare.is_ok_and(|r| r.shapes.is_empty())
        };
        let first = all.iter().position(covered).unwrap_or(0);
        all.into_iter().nth(first)
    }

    /// How long its sides along x and along y are.
    pub fn sides(&self) -> [i64; 2] {
        [self.x, self.y].map(|[a, b]| b.pos_mm.0 - a.pos_mm.0)
    }

    /// Its corners from the lower left one, counterclockwise.
    pub fn at(&self) -> [P2; 4] {
        let ([a, b], [c, d]) = (self.x, self.y);
        [(a, c), (b, c), (b, d), (a, d)].map(|(x, y)| [x.pos_mm.0 as f64, y.pos_mm.0 as f64])
    }

    /// What they are called: `1/A`.
    pub fn names(&self) -> [String; 4] {
        let ([a, b], [c, d]) = (self.x, self.y);
        [(a, c), (b, c), (b, d), (a, d)].map(|(x, y)| crossing(x, y))
    }

    /// `1–4/A–C`.
    pub fn name(&self) -> String {
        let [x, y] = [self.x, self.y].map(|[a, b]| format!("{}\u{2013}{}", a.label, b.label));
        format!("{x}/{y}")
    }
}

/// A coordinate or a length in metres, to the millimetre.
pub(super) fn metres_of(mm: f64) -> String {
    let v = format!("{:.3}", mm.round() / 1000.0);
    let v = if v == "-0.000" {
        "0.000".to_string()
    } else {
        v
    };
    match sikkatu_model::lang::current().decimal_comma() {
        true => v.replace('.', ","),
        false => v,
    }
}

/// What the place where two axes meet is called.
fn crossing(x: &GridAxis, y: &GridAxis) -> String {
    format!("{}/{}", x.label, y.label)
}

fn meet(x: &GridAxis, y: &GridAxis) -> bool {
    let on = |a: &GridAxis, at: i64| {
        let (from, to) = (a.from_mm.0.min(a.to_mm.0), a.from_mm.0.max(a.to_mm.0));
        from <= at && at <= to
    };
    on(x, y.pos_mm.0) && on(y, x.pos_mm.0)
}

/// Every point one sets the house out by, whole millimetres of the project: by its kind, then by its
/// name. The corners of the plot (`control-point`) are what an instrument finds its own place by.
/// Marks are those of the design, none before there is one.
pub fn points(p: &Project, design: Option<&Design>) -> Table {
    let heads = ["id", "type", "layer", "x", "y", "z", "annotation"];
    let mut t = Table::new("setout", &heads);
    let mut put = |id: String, kind: [&str; 2], at: [i64; 2], z: Option<i64>, says: String| {
        let says = if says.is_empty() {
            Cell::None
        } else {
            Cell::Text(says)
        };
        t.put(vec![
            Cell::Text(id),
            Cell::text(kind[0]),
            Cell::text(kind[1]),
            Cell::Whole(at[0]),
            Cell::Whole(at[1]),
            z.map_or(Cell::None, Cell::Whole),
            says,
        ]);
    };
    let marked = |sort: &str, n: Option<u32>| {
        n.filter(|n| *n > 0)
            .map(|n| mark(sort, n))
            .unwrap_or_default()
    };
    let s = &p.structure;
    let node = |id: &sikkatu_model::GrdId| p.grid.iter().find(|g| &g.id == id);
    let mut columns: Vec<_> = s.columns.iter().collect();
    columns.sort_by(|a, b| cmp_ids(a.id.as_str(), b.id.as_str()));
    for c in columns {
        let Some((x, y)) = node(&c.node.x).zip(node(&c.node.y)) else {
            continue;
        };
        let own = design.and_then(|d| d.columns.iter().find(|q| q.id == c.id));
        let mark = marked("column", own.map(|q| q.mark));
        let says = format!("{mark} {}", crossing(x, y));
        let at = [x.pos_mm.0, y.pos_mm.0];
        let id = c.id.to_string();
        put(
            id,
            ["column", "COL"],
            at,
            Some(c.bottom_z_mm.0),
            says.trim().into(),
        );
    }
    for (n, q) in p.site.boundary.iter().flat_map(|b| &b.value).enumerate() {
        let id = format!("plot-{}", n + 1);
        put(
            id,
            ["control-point", "PLOT"],
            [q.0 .0, q.1 .0],
            None,
            String::new(),
        );
    }
    let zero = storeys(p).first().map(|l| l.elevation_mm.0);
    let [x, y] = axes(p);
    for a in &x {
        for b in y.iter().filter(|b| meet(a, b)) {
            let at = [a.pos_mm.0, b.pos_mm.0];
            put(
                crossing(a, b),
                ["grid-intersection", "AXIS"],
                at,
                zero,
                String::new(),
            );
        }
    }
    let mut piles: Vec<_> = s.piles.iter().collect();
    piles.sort_by(|a, b| cmp_ids(a.id.as_str(), b.id.as_str()));
    for q in piles {
        let own = design.and_then(|d| d.piles.iter().find(|s| s.id == q.id));
        let mark = marked("pile", own.map(|s| s.mark));
        let at = [q.x_mm.0, q.y_mm.0];
        put(
            q.id.to_string(),
            ["pile", "PILE"],
            at,
            Some(q.head_z_mm.0),
            mark,
        );
    }
    let mut walls: Vec<&Wall> = p.arch.walls.iter().filter(|w| w.external).collect();
    walls.sort_by(|a, b| cmp_ids(a.id.as_str(), b.id.as_str()));
    for w in walls {
        let z = p
            .levels
            .iter()
            .find(|l| l.id == w.level)
            .map(|l| l.elevation_mm.0);
        let [a, b] = [&w.a, &w.b].map(|q| [q.0 .0, q.1 .0]);
        let (lo, hi) = (
            [a[0].min(b[0]), a[1].min(b[1])],
            [a[0].max(b[0]), a[1].max(b[1])],
        );
        let says = p.axes_over(lo, hi).unwrap_or_default();
        for (end, at) in [("a", a), ("b", b)] {
            let id = format!("{}/{end}", w.id);
            put(id, ["wall-centreline", "WALL"], at, z, says.clone());
        }
    }
    t
}
