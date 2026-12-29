// SPDX-License-Identifier: AGPL-3.0-or-later
//! Thin lines a word may stand on where it has no better place: what is hidden, what is seen far
//! behind, a stair under the number of its room. They are drawn when all words have their places,
//! and are broken off beside those, as one draws them by hand.

use super::storey::Box4;
use crate::paper::{Ink, Paper, Taken, P2};

/// From a word to where such a line goes on, millimetres of paper.
const AIR_MM: f64 = 0.5;
/// A line may touch the edge of the room of a word so much.
const NEAR_MM: f64 = 0.15;

struct Line {
    ends: [P2; 2],
    layer: &'static str,
    ink: Ink,
    /// What it shows.
    of: Vec<String>,
}

/// The place of a word: where it begins, its way, how long it is and how high.
#[derive(Clone, Copy)]
struct Word {
    at: P2,
    way: P2,
    size: P2,
}

impl Word {
    /// The same with so much more on all its sides.
    fn grown(&self, by: f64) -> Word {
        let up = [-self.way[1], self.way[0]];
        Word {
            at: [0, 1].map(|c| self.at[c] - (self.way[c] + up[c]) * by),
            way: self.way,
            size: self.size.map(|v| v + 2.0 * by),
        }
    }

    /// From which to which part of a line it stands on that.
    fn on(&self, line: [P2; 2]) -> Option<[f64; 2]> {
        let [a, b] = line.map(|q| {
            let d = [q[0] - self.at[0], q[1] - self.at[1]];
            [
                d[0] * self.way[0] + d[1] * self.way[1],
                d[1] * self.way[0] - d[0] * self.way[1],
            ]
        });
        let (mut from, mut to) = (0.0f64, 1.0f64);
        for c in 0..2 {
            let d = b[c] - a[c];
            if d.abs() < 1e-9 {
                if a[c] <= 0.0 || a[c] >= self.size[c] {
                    return None;
                }
                continue;
            }
            let (s, t) = (-a[c] / d, (self.size[c] - a[c]) / d);
            from = from.max(s.min(t));
            to = to.min(s.max(t));
        }
        (from < to).then_some([from, to])
    }
}

#[derive(Default)]
pub(super) struct Soft {
    lines: Vec<Line>,
    words: Vec<Word>,
}

/// The parts of a line outside all words.
fn left(line: [P2; 2], words: &[Word]) -> Vec<[P2; 2]> {
    let [a, b] = line;
    let mut parts = vec![[0.0f64, 1.0f64]];
    for w in words {
        if let Some([from, to]) = w.on(line) {
            let cut = |[s, t]: [f64; 2]| [[s, t.min(from)], [s.max(to), t]];
            parts = parts
                .into_iter()
                .flat_map(cut)
                .filter(|[s, t]| t > s)
                .collect();
        }
    }
    let on = |t: f64| [0, 1].map(|c| a[c] + (b[c] - a[c]) * t);
    parts.into_iter().map(|p| p.map(on)).collect()
}

impl Soft {
    /// A line that is drawn later; words keep off it where they can.
    pub fn line(
        &mut self,
        [a, b]: [P2; 2],
        (layer, ink): (&'static str, Ink),
        of: &[String],
        taken: &mut Taken,
    ) {
        taken.soft(a, b);
        self.lines.push(Line {
            ends: [a, b],
            layer,
            ink,
            of: of.to_vec(),
        });
    }

    /// The place a word has.
    pub fn word(&mut self, b: Box4) {
        self.word_along(([b[0], b[1]], [1.0, 0.0]), b[2] - b[0], b[3] - b[1]);
    }

    /// The same of a word along `way`.
    pub fn word_along(&mut self, (at, way): (P2, P2), long: f64, high: f64) {
        let size = [long, high];
        self.words.push(Word { at, way, size });
    }

    /// Draws the lines, moved by `by`: each is broken off beside the words it goes through, not
    /// beside one that stands next to it.
    pub fn draw(self, paper: &mut Paper, by: P2) {
        let (air, near) = (AIR_MM * paper.scale, NEAR_MM * paper.scale);
        for l in self.lines {
            paper.shows(l.of);
            let through = |w: &&Word| w.grown(-near).on(l.ends).is_some();
            let words = self.words.iter().filter(through);
            let words: Vec<Word> = words.map(|w| w.grown(air)).collect();
            for ends in left(l.ends, &words) {
                let [a, b] = ends.map(|q| [q[0] + by[0], q[1] + by[1]]);
                paper.line(a, b, l.layer, l.ink);
            }
        }
        paper.shows(Vec::new());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word([x0, y0, x1, y1]: Box4) -> Word {
        Word {
            at: [x0, y0],
            way: [1.0, 0.0],
            size: [x1 - x0, y1 - y0],
        }
    }

    #[test]
    fn a_line_goes_round_the_words_on_it() {
        let word = word([40.0, -5.0, 60.0, 5.0]);
        let line = [[0.0, 0.0], [100.0, 0.0]];
        assert_eq!(
            left(line, &[word]),
            [[[0.0, 0.0], [40.0, 0.0]], [[60.0, 0.0], [100.0, 0.0]]]
        );
        // Beside it, and along its edge, the line is whole.
        assert_eq!(left([[0.0, 5.0], [100.0, 5.0]], &[word]).len(), 1);
        assert_eq!(left([[70.0, -9.0], [70.0, 9.0]], &[word]).len(), 1);
        // One that begins in the word begins beside it.
        assert_eq!(
            left([[50.0, 0.0], [50.0, 20.0]], &[word]),
            [[[50.0, 5.0], [50.0, 20.0]]]
        );
        assert!(left([[45.0, 0.0], [55.0, 0.0]], &[word]).is_empty());
        // Two words.
        let other = self::word([80.0, -1.0, 90.0, 1.0]);
        assert_eq!(left(line, &[word, other]).len(), 3);
        // A word up the sheet: it stands on the left of its way.
        let up = Word {
            at: [64.0, -20.0],
            way: [0.0, 1.0],
            size: [40.0, 32.0],
        };
        assert_eq!(
            left([[0.0, 0.0], [128.0, 0.0]], &[up]),
            [[[0.0, 0.0], [32.0, 0.0]], [[64.0, 0.0], [128.0, 0.0]]]
        );
    }
}
