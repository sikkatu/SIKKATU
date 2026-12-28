// SPDX-License-Identifier: AGPL-3.0-or-later
//! Notes in a column beside a drawing: where each of them points and how high its line stands,
//! so that the lines go through no number of a size, no mark of a cut and no word, and do not
//! cross.

use crate::paper::{note_gap, note_places, strikes, Note, P2};

/// A note, and the other places it may point at as well, the best one first.
#[derive(Clone, Debug)]
pub struct Aimed {
    pub note: Note,
    pub others: Vec<P2>,
}

/// So many of its places a note tries.
const PLACES: usize = 20;
/// How far from where it would stand a line goes, millimetres of paper.
const MOST: i32 = 24;
/// Nearer than this to what it goes past a line looks as if it touched it, millimetres of paper.
const NEAR: f64 = 0.5;

/// How many boxes a line goes through, and how many it comes near to.
type Bad = [usize; 2];
/// The same of some lines; how many of them cross the next one; how far aslant they go,
/// millimetres of paper; and how far down the lists of their notes the places are that they
/// point at.
type Cost = [usize; 5];

/// A place and a height for the line of a note: with it those of all the notes over it.
#[derive(Clone, Copy)]
struct State {
    at: P2,
    y: f64,
    /// The height without the rows of the notes over it: that of no note is more than that of
    /// the one before it.
    free: f64,
    cost: Cost,
    /// Which of the states of the note before it goes with it.
    before: usize,
}

/// Whether the lines of two notes that go to a column at `x`, each from its place to its
/// height, meet, or the one goes over the place of the other.
fn cross((a, ya): (P2, f64), (b, yb): (P2, f64), x: f64, near: f64) -> bool {
    let from = a[0].max(b[0]);
    let at = |p: P2, y: f64| match x - p[0] {
        long if long > 1e-6 => p[1] + (y - p[1]) * (from - p[0]) / long,
        _ => y,
    };
    let apart = at(a, ya) - at(b, yb);
    apart.abs() < near || (apart > 0.0) != (ya > yb)
}

/// The notes whose lines begin at `x`, at the scale 1:`k`, each where its line goes through the
/// fewest of these boxes and crosses no other one, if that can be: they point at others of their
/// places and stand higher or lower, in the same order, all of them as little aslant as can be.
/// Where nothing is in the way they stay as they are.
pub fn clear(mut notes: Vec<Aimed>, x: f64, kept: &[[f64; 4]], k: f64) -> Vec<Aimed> {
    let near = NEAR * k;
    let bad = |at: P2, y: f64| -> Bad {
        let mut out = [0, 0];
        for b in kept {
            let around = [b[0] - near, b[1] - near, b[2] + near, b[3] + near];
            if strikes([at, [x, y]], &around) {
                out[1] += 1;
                out[0] += usize::from(strikes([at, [x, y]], b));
            }
        }
        out
    };
    let all: Vec<Note> = notes.iter().map(|n| n.note.clone()).collect();
    let places = note_places(&all, k);
    let lines: Vec<(P2, f64)> = places.iter().map(|(n, y)| (n.at, *y)).collect();
    let good = |(i, line): (usize, &(P2, f64))| {
        let mut after = lines[i + 1..].iter();
        bad(line.0, line.1) == [0, 0] && !after.any(|o| cross(*line, *o, x, near))
    };
    if lines.iter().enumerate().all(good) {
        return notes;
    }
    // From the upper note down: which one it is, and its states, the best ones first.
    let mut rows: Vec<(usize, Vec<State>)> = Vec::new();
    let mut shift = 0.0;
    for (i, (n, own)) in places.iter().enumerate() {
        let Some(which) = all.iter().position(|o| core::ptr::eq(o, *n)) else {
            continue;
        };
        if i > 0 {
            shift += note_gap(places[i - 1].0, n) * k;
        }
        let points: Vec<P2> = core::iter::once(n.at)
            .chain(notes[which].others.iter().copied())
            .take(PLACES)
            .collect();
        let mut row: Vec<State> = Vec::new();
        for j in -MOST..=MOST {
            let y = own + f64::from(j) * k;
            let free = y + shift;
            // Of its places only those where this line goes through the fewest.
            let here: Vec<Bad> = points.iter().map(|at| bad(*at, y)).collect();
            let least = here.iter().min().copied().unwrap_or_default();
            for (m, at) in points.iter().enumerate().filter(|(m, _)| here[*m] == least) {
                let aslant = ((y - at[1]).abs() / k).round() as usize;
                let with = |over: Cost, meet: bool| {
                    let own = [least[0], least[1], usize::from(meet), aslant, m];
                    [0, 1, 2, 3, 4].map(|c| over[c] + own[c])
                };
                let best = match rows.last() {
                    None => Some((with([0; 5], false), 0)),
                    Some((_, over)) => {
                        let mut best: Option<(Cost, usize)> = None;
                        for (b, s) in over.iter().enumerate() {
                            if best.is_some_and(|(cost, _)| with(s.cost, false) >= cost) {
                                break;
                            }
                            if s.free < free - 1e-6 * k {
                                continue;
                            }
                            let cost = with(s.cost, cross((s.at, s.y), (*at, y), x, near));
                            if best.is_none_or(|(least, _)| cost < least) {
                                best = Some((cost, b));
                            }
                        }
                        best
                    }
                };
                row.extend(best.map(|(cost, before)| State {
                    at: *at,
                    y,
                    free,
                    cost,
                    before,
                }));
            }
        }
        row.sort_by_key(|s| s.cost);
        rows.push((which, row));
    }
    let mut own = 0;
    for (which, row) in rows.iter().rev() {
        let Some(s) = row.get(own) else { break };
        let note = &mut notes[*which].note;
        note.at = s.at;
        note.up = (s.y - s.at[1]) / k;
        own = s.before;
    }
    notes
}

#[cfg(test)]
mod tests {
    use super::*;

    fn aimed(at: P2, others: &[P2]) -> Aimed {
        Aimed {
            note: Note {
                at,
                up: 0.0,
                over: "a\nb".to_owned(),
                under: String::new(),
            },
            others: others.to_vec(),
        }
    }

    /// Where these notes point and their lines stand, from the upper one down.
    fn stand(notes: &[Aimed], k: f64) -> Vec<(P2, f64)> {
        let all: Vec<Note> = notes.iter().map(|n| n.note.clone()).collect();
        let places = note_places(&all, k);
        places.iter().map(|(n, y)| (n.at, *y)).collect()
    }

    #[test]
    fn lines_go_round_the_mark_of_a_cut_together() {
        // The mark stands before the column at the height of its middle.
        let mark = [340.0, -48.0, 391.0, 40.0];
        let at = [
            [-62.0, -27.0],
            [312.0, -164.0],
            [48.0, -34.0],
            [172.0, 47.0],
            [50.0, 43.0],
        ];
        let notes: Vec<Aimed> = at.iter().map(|p| aimed(*p, &[])).collect();
        let (x, k) = (510.0, 10.0);
        let through = |all: &[(P2, f64)]| {
            let own = |(p, y): &&(P2, f64)| strikes([*p, [x, *y]], &mark);
            all.iter().filter(own).count()
        };
        let before = stand(&notes, k);
        assert!(through(&before) > 0);
        let after = stand(&clear(notes.clone(), x, &[mark], k), k);
        assert_eq!(through(&after), 0);
        // In the same order, none nearer to the next one than it was.
        let order = |all: &[(P2, f64)]| all.iter().map(|(p, _)| *p).collect::<Vec<P2>>();
        assert_eq!(order(&after), order(&before));
        let gap = note_gap(&notes[0].note, &notes[1].note) * k;
        assert!(after.windows(2).all(|w| w[0].1 - w[1].1 > gap - 1e-6));
    }

    #[test]
    fn a_note_points_where_its_line_is_clear() {
        let number = [100.0, -10.0, 140.0, 10.0];
        let one = aimed([0.0, 0.0], &[[20.0, 0.0], [160.0, 0.0], [170.0, 0.0]]);
        let after = clear(vec![one.clone()], 300.0, &[number], 10.0);
        assert_eq!(stand(&after, 10.0), [([160.0, 0.0], 0.0)]);
        // With nothing in the way it stays.
        let after = clear(vec![one.clone()], 300.0, &[], 10.0);
        assert_eq!(stand(&after, 10.0), [([0.0, 0.0], 0.0)]);
        // With no other place its line goes aslant, no more than it has to.
        let after = clear(vec![aimed([0.0, 0.0], &[])], 300.0, &[number], 10.0);
        let [(_, y)] = stand(&after, 10.0)[..] else {
            panic!("one note");
        };
        assert!(!strikes([[0.0, 0.0], [300.0, y]], &number));
        assert_eq!(y.abs(), 50.0);
    }

    #[test]
    fn lines_do_not_cross_where_they_need_not() {
        // Four in a heap: the line of the third one goes down past the place of the last one.
        let left = [100.0, 95.0, 90.0].map(|y| aimed([0.0, y], &[]));
        let mut notes = left.to_vec();
        notes.push(aimed([250.0, 88.0], &[[250.0, 60.0], [250.0, 20.0]]));
        let (x, k) = (300.0, 10.0);
        let meet = |all: &[(P2, f64)]| {
            let next = |w: &&[(P2, f64)]| cross(w[0], w[1], x, NEAR * k);
            all.windows(2).filter(next).count()
        };
        assert_eq!(meet(&stand(&notes, k)), 1);
        let after = stand(&clear(notes, x, &[], k), k);
        assert_eq!(meet(&after), 0, "{after:?}");
    }
}
