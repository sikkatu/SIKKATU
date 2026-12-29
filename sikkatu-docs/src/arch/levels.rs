// SPDX-License-Identifier: AGPL-3.0-or-later
//! The heights beside a side of the house and beside a section: each on a line that goes out from
//! what it is the height of, one over another where there is room, else in the next column.

use crate::paper::{style, wide, Ink, Paper, Stand, Taken, P2};
use crate::rafters::metres;

/// From the drawing to the first column, and between two of them, millimetres of paper.
const FIRST_MM: f64 = 5.0;
const GAP_MM: f64 = 2.5;
/// A line goes out from so near to the drawing, and a little beyond its mark.
const FROM_MM: f64 = 1.5;
const BEYOND_MM: f64 = 2.0;
/// Two heights that are nearer to each other than this are one, millimetres.
const SAME_MM: f64 = 5.0;

/// A height in a frame, as plans have it, about the first of these places with room; its frame.
pub(super) fn framed(
    text: &str,
    about: &[P2],
    paper: &mut Paper,
    taken: &mut Taken,
) -> Option<[f64; 4]> {
    let k = paper.scale;
    let high = style().letters_mm.usual;
    let (w, h) = ((wide(text) * high + 1.6) * k, (high + 1.6) * k);
    let places: Vec<(P2, P2)> = about
        .iter()
        .map(|c| ([c[0] - w / 2.0, c[1] - h / 2.0], [1.0, 0.0]))
        .collect();
    let (at, _) = taken.airy(&places, [w, h], 0.8 * k)?;
    let ring = [
        at,
        [at[0] + w, at[1]],
        [at[0] + w, at[1] + h],
        [at[0], at[1] + h],
    ];
    paper.path(&ring, true, "TEXT", Ink::Thin);
    paper.text(
        text,
        [at[0] + w / 2.0, at[1] + 0.8 * k],
        high,
        Stand::Middle,
        "TEXT",
    );
    Some([at[0], at[1], at[0] + w, at[1] + h])
}

/// Where the mark of a height stands.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Mark {
    z: f64,
    column: usize,
    up: bool,
}

/// The heights on one side of a drawing.
pub(super) struct Levels {
    marks: Vec<Mark>,
    /// How wide a column is, millimetres of paper.
    wide: f64,
    pub columns: usize,
}

impl Levels {
    /// The heights `z` at the scale 1:`k`.
    pub fn new(mut z: Vec<f64>, k: f64) -> Levels {
        z.sort_by(f64::total_cmp);
        z.dedup_by(|a, b| (*a - *b).abs() < SAME_MM);
        let high = style().letters_mm.usual;
        let widest = z.iter().map(|z| wide(&metres(*z))).fold(0.0, f64::max);
        let column = widest * high + 1.5 + BEYOND_MM + GAP_MM;
        // The line of every height goes to the first column at the least.
        let end = |m: usize| (FIRST_MM + m as f64 * column + BEYOND_MM) * k;
        let mut taken = Taken::default();
        for v in &z {
            taken.line([0.0, *v], [end(0), *v]);
        }
        let mut marks: Vec<Mark> = Vec::new();
        for v in &z {
            let mut places = Vec::new();
            for column in 0..4 {
                places.extend([true, false].map(|up| Mark { z: *v, column, up }));
            }
            let own = |m: &Mark| {
                let at = [end(m.column) - BEYOND_MM * k, m.z];
                Paper::level_box(k, at, &metres(m.z), m.up, true)
            };
            let free = |m: &&Mark| {
                let [x0, y0, x1, y1] = own(m);
                let air = 0.1 * k;
                // Its own line goes along the edge of its box, and through none of the others.
                let box_free = taken.under(&[x0, y0 + air, x1, y1 - air]) == (false, 0);
                let line = [[0.0, m.z], [end(m.column), m.z]];
                box_free && !marks.iter().any(|o| crate::paper::strikes(line, &own(o)))
            };
            let best = places.iter().find(free).copied();
            let best = best.unwrap_or(places[0]);
            let [x0, y0, x1, y1] = own(&best);
            taken.take([x0, y0], [x1, y1]);
            taken.line([0.0, *v], [end(best.column), *v]);
            marks.push(best);
        }
        let columns = marks.iter().map(|m| m.column + 1).max().unwrap_or(0);
        Levels {
            marks,
            wide: column,
            columns,
        }
    }

    /// How far from the drawing the marks go, millimetres of paper.
    pub fn deep(&self) -> f64 {
        match self.columns {
            0 => 0.0,
            n => FIRST_MM + n as f64 * self.wide - GAP_MM,
        }
    }

    /// Draws them beside `x`, on its right or on its left; the height 0 is at `zero`.
    pub fn draw(&self, p: &mut Paper, x: f64, zero: f64, right: bool) {
        let k = p.scale;
        let side = if right { 1.0 } else { -1.0 };
        let on = |off: f64, z: f64| -> P2 { [x + side * off * k, zero + z] };
        for m in &self.marks {
            let off = FIRST_MM + m.column as f64 * self.wide;
            p.line(
                on(FROM_MM, m.z),
                on(off + BEYOND_MM, m.z),
                "TEXT",
                Ink::Thin,
            );
            p.level_low(on(off, m.z), &metres(m.z), m.up, right);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// At 1:100 the sills and heads of two storeys stand in one column, each over its line or under it;
    /// heights 300 mm apart do not.
    #[test]
    fn near_heights_find_their_places() {
        let of = |z: &[f64]| Levels::new(z.to_vec(), 100.0);
        let one = of(&[900.0, 2100.0, 4100.0, 5300.0]);
        assert_eq!(one.columns, 1);
        assert!(one.marks.iter().all(|m| m.up));
        // The lower of two hangs under its line.
        let two = of(&[0.0, 300.0]);
        assert_eq!(two.columns, 1);
        assert_eq!(
            two.marks.iter().map(|m| m.up).collect::<Vec<_>>(),
            [false, true]
        );
        let three = of(&[0.0, 300.0, 600.0]);
        assert_eq!(three.columns, 2);
        // A small window under the head of the others.
        assert_eq!(of(&[900.0, 1500.0, 2100.0]).columns, 1);
        // Told once.
        assert_eq!(of(&[0.0, 2.0]).marks.len(), 1);
        assert_eq!(of(&[]).deep(), 0.0);
    }
}
