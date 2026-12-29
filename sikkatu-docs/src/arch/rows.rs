// SPDX-License-Identifier: AGPL-3.0-or-later
//! The rows of sizes below a drawing from above and on its left, where no wall is measured: of a
//! roof, of the axes one sets a house out by; and the circles of the axes beyond them.

use sikkatu_model::{GridAxis, Project};

use super::setout::axes;
use super::soft::Soft;
use super::storey::Box4;
use crate::paper::{style, Ink, Paper, Taken, BUBBLE_END, P2};
use crate::row::Room;

/// From the drawing to the first row, from row to row, from the last one to where the axes bend to
/// their circles, and round these, millimetres of paper; the second and the third at the least.
const FIRST_MM: f64 = 10.0;
const NEXT_MM: f64 = 7.0;
const BEND_MM: f64 = 3.7;
const AROUND_MM: f64 = 4.5;
/// Between a number and what is under it.
const AIR_MM: f64 = 0.3;

pub(super) struct Rows {
    /// The box of the drawing.
    reach: Box4,
    /// The axes across x and across y with their places.
    axes: [Vec<(f64, String)>; 2],
    /// The rows below and those on the left, the nearest first.
    rows: [Vec<Vec<f64>>; 2],
}

fn in_order(mut at: Vec<f64>) -> Vec<f64> {
    at.sort_by(f64::total_cmp);
    at.dedup_by(|a, b| (*a - *b).abs() < 1.0);
    at
}

impl Rows {
    /// `rows`: the points of the rows below and of those on the left.
    pub fn new(p: &Project, reach: Box4, rows: [Vec<Vec<f64>>; 2]) -> Rows {
        let own = |g: &&GridAxis| (g.pos_mm.0 as f64, g.label.clone());
        let axes = axes(p).map(|all| all.iter().map(own).collect());
        let rows = rows.map(|all| {
            let all = all.into_iter().map(in_order);
            all.filter(|at| at.len() > 1).collect()
        });
        Rows { reach, axes, rows }
    }

    /// What goes through a row: the lines of the rows beyond it, so many, and the axes, which make
    /// way for a number.
    fn lines(&self, c: usize, n: usize) -> (Vec<[f64; 2]>, usize) {
        let beyond = self.rows[c][n + 1..].iter().flatten().copied();
        let axes = self.axes[c].iter().map(|a| a.0);
        let firm = beyond.clone().count();
        (beyond.chain(axes).map(|v| [v; 2]).collect(), firm)
    }

    /// The room for the numbers of a row below or on the left. One without a place over its line has
    /// it on the side of the next row: below that is under the line, on the left over the others.
    fn room(c: usize, (lines, firm): &(Vec<[f64; 2]>, usize)) -> Room<'_> {
        Room {
            open: [true; 2],
            under: c == 0,
            lines,
            firm: &lines[..*firm],
        }
    }

    /// How far from the drawing each row on a side is, and after the last one where the axes bend to
    /// their circles, millimetres of paper: farther than usual where a number stands between two.
    fn stands(&self, c: usize, k: f64) -> Vec<f64> {
        let s = style();
        // What the next row has on the side of this one: its numbers, or the ends of its strokes.
        let next = match c {
            0 => s.over_mm() + s.dim_mm() / 2.0,
            _ => s.stroke_mm(),
        };
        let mut out = vec![FIRST_MM];
        for (n, row) in self.rows[c].iter().enumerate() {
            let lines = self.lines(c, n);
            let deep = crate::row::deep(row, k, Rows::room(c, &lines)) + AIR_MM;
            let more = match n + 1 == self.rows[c].len() {
                true => BEND_MM.max(deep),
                false => NEXT_MM.max(deep + next),
            };
            out.push(out[n] + more);
        }
        out
    }

    /// How much room they take, millimetres of paper: as much below as on the left.
    pub fn deep(&self, k: f64) -> f64 {
        let ends = [0, 1].map(|c| self.stands(c, k).last().copied().unwrap_or_default());
        ends[0].max(ends[1]) + BUBBLE_END + AROUND_MM
    }

    /// How far beyond the ends of the drawing the numbers go that have no room in a row, millimetres
    /// of paper: above it and on its right.
    pub fn beyond(&self, k: f64) -> f64 {
        let mut far = 0.0f64;
        for (c, rows) in self.rows.iter().enumerate() {
            for at in rows {
                let points: Vec<P2> = at.iter().map(|v| [*v, 0.0]).collect();
                let none = (Vec::new(), 0);
                let room = Rows::room(c, &none);
                let all = crate::row::boxes(&points, [1.0, 0.0], [0.0; 2], k, room);
                let last = all.iter().map(|b| b[2]).fold(f64::MIN, f64::max);
                far = far.max((last - self.reach[c + 2]) / k);
            }
        }
        far
    }

    /// Draws them; an axis goes from its circle `to` the drawing or so far into it, and makes way for
    /// the words of `soft` there.
    pub fn draw(&self, paper: &mut Paper, mut soft: Soft, to: impl Fn(usize) -> f64) {
        let k = paper.scale;
        for (c, axes) in self.axes.iter().enumerate() {
            let out = if c == 0 { [0.0, -1.0] } else { [-1.0, 0.0] };
            let way = if c == 0 { [1.0, 0.0] } else { [0.0, 1.0] };
            let edge = self.reach[1 - c];
            // The point of a row at `v` along it and so far from the drawing.
            let at = |v: f64, off: f64| -> P2 {
                let mut q = [0.0; 2];
                (q[c], q[1 - c]) = (v, edge - off * k);
                q
            };
            let stands = self.stands(c, k);
            for (n, (row, off)) in self.rows[c].iter().zip(&stands).enumerate() {
                let lines = self.lines(c, n);
                let points: Vec<P2> = row.iter().map(|v| at(*v, 1.5)).collect();
                let own = paper.row(&points, way, at(0.0, *off), Rows::room(c, &lines));
                own.into_iter().for_each(|b| soft.word(b));
            }
            let bend = stands.last().copied().unwrap_or_default();
            let circles = bend + BUBBLE_END;
            let all: Vec<(P2, &str)> = axes
                .iter()
                .map(|(v, label)| (at(*v, circles), label.as_str()))
                .collect();
            paper.bubbles(&all, out);
            for (v, _) in axes {
                let mut end = at(*v, 0.0);
                end[1 - c] = to(c);
                let line = [at(*v, bend), end];
                soft.line(line, ("AXIS", Ink::Thin), &[], &mut Taken::default());
            }
        }
        soft.draw(paper, [0.0; 2]);
    }
}
