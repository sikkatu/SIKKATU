// SPDX-License-Identifier: AGPL-3.0-or-later
//! A row of sizes of a plan: a line with a number over every stretch of it. Unlike the rows of a
//! joint ([`Paper::chain`]) it goes among walls, axes and other rows, so each number looks for a
//! place where nothing drawn goes through it: along its own size, beside it where that is too short,
//! at last on the other side of the line.

use crate::paper::{over, room_of, style, Number, Paper, P2};

/// What there is about a row of sizes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Room<'a> {
    /// Whether there is nothing before the row and after it.
    pub open: [bool; 2],
    /// Numbers that have no room over the line go under it, else over the other numbers.
    pub under: bool,
    /// What goes through the row, by from where to where along it that is: an axis, the lines of a
    /// farther row.
    pub lines: &'a [[f64; 2]],
    /// Those of them a number keeps off where it finds no better place too. The others make way for
    /// it: they are broken off beside a word.
    pub firm: &'a [[f64; 2]],
}

/// So near to a line the room of a number may come, millimetres of paper: there is half a
/// millimetre of air in it on each side.
const NEAR_MM: f64 = 0.2;
/// The same where there is no other place for it.
const LEAST_MM: f64 = 0.45;
/// A number under the line stands clear of the ends of the lines that come to it.
const UNDER_MM: f64 = 0.3;
/// Between two rows of numbers.
const ROWS_MM: f64 = 1.0;

/// Where the number of a size stands: its middle along the row, on which line of numbers.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Place {
    mid: f64,
    row: u8,
}

/// The place nearest to `near` within `from` and `to` that is farther than `half` from every line.
fn clear(near: f64, [from, to]: [f64; 2], half: f64, lines: &[[f64; 2]]) -> Option<f64> {
    if from > to {
        return None;
    }
    let near = near.clamp(from, to);
    let free = |v: f64| {
        lines
            .iter()
            .all(|[a, b]| v <= a - half + 1e-6 || v >= b + half - 1e-6)
    };
    let ends = lines.iter().flat_map(|[a, b]| [a - half, b + half]);
    let mut all: Vec<f64> = std::iter::once(near).chain(ends).collect();
    all.retain(|v| from <= *v && *v <= to && free(*v));
    all.sort_by(|a, b| {
        (a - near)
            .abs()
            .total_cmp(&(b - near).abs())
            .then(a.total_cmp(b))
    });
    all.first().copied()
}

/// The places of the numbers of the sizes between the points `at`, which are in their order.
fn places(at: &[f64], k: f64, room: Room) -> Vec<Place> {
    let sizes: Vec<[f64; 2]> = at.windows(2).map(|w| [w[0], w[1]]).collect();
    let need: Vec<f64> = sizes.iter().map(|[a, b]| room_of(b - a, k)).collect();
    let near = NEAR_MM * k;
    let last = sizes.len().saturating_sub(1);
    let mut out: Vec<Option<Place>> = vec![None; sizes.len()];
    // Which stretches of each line of numbers are taken.
    let mut taken: Vec<Vec<[f64; 2]>> = vec![Vec::new()];
    let own = |i: usize, mid: f64| [mid - need[i] / 2.0 + near, mid + need[i] / 2.0 - near];
    // Beside a size too short for its number the number of the next one goes to its other end where
    // both have room: the places of the two. `old`: where that of the next one stands now.
    let share = |i: usize, j: usize, taken: &[[f64; 2]], old: [f64; 2]| -> Option<[f64; 2]> {
        let (half, other) = (need[i] / 2.0 - near, need[j] / 2.0 - near);
        let [a, b] = sizes[j];
        let mid = if j > i { a + half } else { b - half };
        let within = if j > i {
            [mid + half + other, b - other]
        } else {
            [a + other, mid - half - other]
        };
        // Nobody else stands there.
        let others = taken.iter().filter(|v| **v != old);
        let lines: Vec<[f64; 2]> = room.lines.iter().chain(others).copied().collect();
        let there = clear(mid, [mid, mid], half, &lines)?;
        let to = clear((within[0] + within[1]) / 2.0, within, other, &lines)?;
        Some([there, to])
    };
    // Those that have room in their own sizes come first.
    for (i, [a, b]) in sizes.iter().enumerate() {
        let half = need[i] / 2.0 - near;
        if let Some(mid) = clear((a + b) / 2.0, [a + half, b - half], half, room.lines) {
            taken[0].push(own(i, mid));
            out[i] = Some(Place { mid, row: 0 });
        }
    }
    for (i, [a, b]) in sizes.iter().enumerate() {
        if out[i].is_some() {
            continue;
        }
        let half = need[i] / 2.0 - near;
        // Beyond the end of the row, beside the slanted stroke there.
        let off = need[i] / 2.0 + style().tick_mm() * k / 4.0;
        let far = need[i];
        let mut beside = Vec::new();
        if i == 0 && room.open[0] {
            beside.push((a - off, [a - off - far, a - off]));
        }
        if i == last && room.open[1] {
            beside.push((b + off, [b + off, b + off + far]));
        }
        if i < last {
            beside.push((b + half, [b + half, sizes[i + 1][1] - half]));
        }
        if i > 0 {
            beside.push((a - half, [sizes[i - 1][0] + half, a - half]));
        }
        let mid = beside.into_iter().find_map(|(near, within)| {
            let lines: Vec<[f64; 2]> = room.lines.iter().chain(&taken[0]).copied().collect();
            let mid = clear(near, within, half, &lines)?;
            ((mid - near).abs() <= far).then_some(mid)
        });
        if let Some(mid) = mid {
            taken[0].push(own(i, mid));
            out[i] = Some(Place { mid, row: 0 });
            continue;
        }
        let near = (a + b) / 2.0;
        // On the other lines of numbers, no farther from its size than this and off these lines.
        let raised =
            |far: f64, off: &[[f64; 2]], taken: &mut Vec<Vec<[f64; 2]>>| -> Option<(usize, f64)> {
                let within = [near - far, near + far];
                let mut row = 1;
                loop {
                    if taken.len() <= row {
                        taken.push(Vec::new());
                    }
                    let others = &taken[row];
                    let lines: Vec<[f64; 2]> = off.iter().chain(others).copied().collect();
                    // Between two axes that are near to each other it may touch neither.
                    let least = need[i] / 2.0 - LEAST_MM * k;
                    let mid = clear(near, within, half, &lines);
                    if let Some(mid) = mid.or_else(|| clear(near, within, least, &lines)) {
                        return Some((row, mid));
                    }
                    if others.is_empty() {
                        return None;
                    }
                    row += 1;
                }
            };
        let mut spot = raised(need[i] / 2.0, room.lines, &mut taken);
        if spot.is_none() {
            let beside = [i + 1, i.wrapping_sub(1)].into_iter().filter(|j| {
                out.get(*j)
                    .copied()
                    .flatten()
                    .is_some_and(|p| p.row == 0 && sizes[*j][0] < p.mid && p.mid < sizes[*j][1])
            });
            let two = beside.into_iter().find_map(|j| {
                let old = out[j].map(|p| own(j, p.mid))?;
                Some((j, old, share(i, j, &taken[0], old)?))
            });
            if let Some((j, old, [here, there])) = two {
                taken[0].retain(|v| *v != old);
                taken[0].extend([own(i, here), own(j, there)]);
                out[i] = Some(Place { mid: here, row: 0 });
                out[j] = Some(Place { mid: there, row: 0 });
                continue;
            }
            // Wholly beside its size, then on a line that makes way for it, at last farther off.
            let far = need[i] / 2.0 + (b - a) / 2.0;
            let mut tries = [
                (far, room.lines),
                (far, room.firm),
                (far + need[i], room.firm),
            ]
            .into_iter();
            spot = tries.find_map(|(far, off)| raised(far, off, &mut taken));
        }
        // Where the lines leave it no place at all it stands on one of them.
        let (row, mid) = spot.unwrap_or((1, near));
        taken[row].push(own(i, mid));
        out[i] = Some(Place {
            mid,
            row: row as u8,
        });
    }
    out.into_iter().flatten().collect()
}

/// How far over the line the middle of a number is, millimetres of paper, under it below zero.
fn up(row: u8, under: bool) -> f64 {
    let (high, more) = (style().dim_mm(), f64::from(row));
    match (row, under) {
        (0, _) | (_, false) => style().over_mm() + more * (high + ROWS_MM),
        _ => -(style().beyond_mm() + UNDER_MM + high / 2.0 + (more - 1.0) * (high + ROWS_MM)),
    }
}

/// Whether every number of such a row has room in its own size; `at` in order.
pub fn fits(at: &[f64], k: f64, room: Room) -> bool {
    let all = places(at, k, room);
    all.iter()
        .zip(at.windows(2))
        .all(|(p, w)| p.row == 0 && w[0] < p.mid && p.mid < w[1])
}

/// How far the numbers of such a row go beyond its line, millimetres of paper: on its other side
/// where some have to go there, else on their own.
pub fn deep(at: &[f64], k: f64, room: Room) -> f64 {
    let half = style().dim_mm() / 2.0;
    let all = places(at, k, room);
    let all = all.iter().map(|p| up(p.row, room.under));
    let far = all.map(|v| if room.under { -v + half } else { v + half });
    far.fold(0.0, f64::max)
}

fn dot(a: P2, b: P2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

/// The way a row along `way` is read: to the right, or upwards. The lines about a row are told by
/// their places along it.
pub fn forth(way: P2) -> P2 {
    let back = way[0] < -1e-9 || way[0].abs() < 1e-9 && way[1] < 0.0;
    // Less than nothing: no zero gets a sign.
    if back {
        way.map(|v| 0.0 - v)
    } else {
        way
    }
}

/// The points in the order such a row is read, and that way.
fn read(points: &[P2], way: P2) -> (Vec<P2>, P2) {
    let way = forth(way);
    let mut points = points.to_vec();
    points.sort_by(|a, b| dot(*a, way).total_cmp(&dot(*b, way)));
    points.dedup_by(|a, b| (dot(*a, way) - dot(*b, way)).abs() < 0.5);
    (points, way)
}

/// The boxes the numbers of such a row stand in ([`Paper::row`]), with the air they need.
pub fn boxes(points: &[P2], way: P2, on: P2, k: f64, room: Room) -> Vec<[f64; 4]> {
    let (points, way) = read(points, way);
    let at: Vec<f64> = points.iter().map(|p| dot(*p, way)).collect();
    let across = over(way);
    let half = style().dim_mm() * k / 2.0;
    let one = |(p, w): (&Place, &[f64])| {
        let long = room_of(w[1] - w[0], k) / 2.0 - NEAR_MM * k;
        let high = dot(on, across) + up(p.row, room.under) * k;
        let mid = [0, 1].map(|c| way[c] * p.mid + across[c] * high);
        let [x, y] = [0, 1].map(|c| (way[c] * long).abs() + (across[c] * half).abs());
        [mid[0] - x, mid[1] - y, mid[0] + x, mid[1] + y]
    };
    places(&at, k, room)
        .iter()
        .zip(at.windows(2))
        .map(one)
        .collect()
}

impl Paper {
    /// A row of sizes from point to point along `way`, its line through `on`. The boxes its numbers
    /// stand in.
    pub fn row(&mut self, points: &[P2], way: P2, on: P2, room: Room) -> Vec<[f64; 4]> {
        let k = self.scale;
        let (all, along) = read(points, way);
        let at: Vec<f64> = all.iter().map(|p| dot(*p, along)).collect();
        let over_it = style().beyond_mm() * k;
        for (p, i) in places(&at, k, room).iter().zip(0..) {
            let (a, b) = (at[i], at[i + 1]);
            let half = room_of(b - a, k) / 2.0;
            // The line goes on under a number that stands beyond the end of the row.
            let first = if i == 0 { a - (p.mid - half) } else { 0.0 };
            let last = if i + 2 == at.len() {
                p.mid + half - b
            } else {
                0.0
            };
            let more = if p.row == 0 { [first, last] } else { [0.0; 2] };
            let number = Number {
                along: p.mid - a,
                up: up(p.row, room.under) * k,
                beyond: more.map(|v| v.max(over_it)),
            };
            self.size([all[i], all[i + 1]], along, on, number);
        }
        boxes(points, way, on, k, room)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const K: f64 = 10.0;

    fn told(at: &[f64], room: Room) -> Vec<(f64, u8)> {
        places(at, K, room).iter().map(|p| (p.mid, p.row)).collect()
    }

    /// At 1:10 a number of four digits needs some 80 mm, one of two digits 45.
    #[test]
    fn a_number_keeps_off_the_lines_that_go_through_the_row() {
        let at = [0.0, 1000.0];
        assert_eq!(told(&at, Room::default()), [(500.0, 0)]);
        // An axis in the middle: the number goes beside it, no farther than it has to.
        let half = room_of(1000.0, K) / 2.0 - NEAR_MM * K;
        let lines = [[500.0; 2]];
        let own = told(
            &at,
            Room {
                lines: &lines,
                ..Room::default()
            },
        );
        assert_eq!(own, [(500.0 - half, 0)]);
        // Something wide there, and another line beside it with no room between the two.
        let lines = [[480.0, 600.0], [450.0; 2]];
        let own = told(
            &at,
            Room {
                lines: &lines,
                ..Room::default()
            },
        );
        assert_eq!(own, [(450.0 - half, 0)]);
        let lines = [[480.0, 520.0], [420.0; 2]];
        let own = told(
            &at,
            Room {
                lines: &lines,
                ..Room::default()
            },
        );
        assert_eq!(own, [(520.0 + half, 0)]);
    }

    /// A size too short for its number has it before the row or after it where nothing is there, in
    /// the size beside it where there is room, else on the other side of the line.
    #[test]
    fn a_short_size_has_its_number_beside_it() {
        let open = Room {
            open: [true; 2],
            ..Room::default()
        };
        let at = [0.0, 20.0, 400.0, 420.0];
        let own = told(&at, open);
        assert!(own[0].0 < -20.0 && own[2].0 > 440.0, "{own:?}");
        assert!(own.iter().all(|p| p.1 == 0));
        let own = told(&at, Room::default());
        assert!(
            (20.0..60.0).contains(&own[0].0) && (360.0..400.0).contains(&own[2].0),
            "{own:?}"
        );
        // No room beside it: both its neighbours are full.
        let own = told(&[0.0, 60.0, 80.0, 140.0], Room::default());
        assert_eq!(own[1], (70.0, 1));
        assert!(!fits(&at, K, open) && fits(&[0.0, 60.0, 120.0], K, open));
        assert_eq!(
            deep(
                &[0.0, 60.0, 120.0],
                K,
                Room {
                    under: true,
                    ..open
                }
            ),
            0.0
        );
    }

    /// Between two short sizes a long one gives a place to the number of each of them. Where no place
    /// is clear a number stands on what makes way for it, off what does not.
    #[test]
    fn a_long_size_makes_room_at_both_ends() {
        let all = told(&[0.0, 400.0, 440.0, 740.0, 780.0, 1200.0], Room::default());
        let mids: Vec<f64> = all.iter().map(|p| p.0).collect();
        assert!(mids.windows(2).all(|w| w[0] < w[1]), "{all:?}");
        // Lines go through everywhere; one of them makes no way for a number.
        let lines: Vec<[f64; 2]> = (0..15).map(|i| [f64::from(i) * 10.0; 2]).collect();
        let room = Room {
            lines: &lines,
            firm: &lines[6..7],
            ..Room::default()
        };
        let own = told(&[0.0, 60.0, 80.0, 140.0], room)[1];
        let half = room_of(20.0, K) / 2.0 - LEAST_MM * K;
        assert!(own.1 > 0 && (own.0 - 60.0).abs() >= half - 1e-6, "{own:?}");
    }

    /// The lines of two sizes that are drawn go as far as the boxes say, and a row that is given
    /// against the way it is read is the same.
    #[test]
    fn a_row_is_the_same_both_ways() {
        let points = [[0.0, 0.0], [20.0, 0.0], [400.0, 0.0]];
        let room = Room {
            open: [true; 2],
            under: true,
            ..Room::default()
        };
        let draw = |way: P2| {
            let mut p = Paper::new(K).unwrap();
            let boxes = p.row(&points, way, [0.0, 50.0], room);
            (boxes, String::from_utf8(p.bytes().unwrap()).unwrap())
        };
        assert_eq!(draw([1.0, 0.0]), draw([-1.0, 0.0]));
        let first = draw([1.0, 0.0]).0[0];
        assert!(first[2] < 0.0 && first[1] > 50.0, "{first:?}");
    }
}
