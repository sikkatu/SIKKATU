// SPDX-License-Identifier: AGPL-3.0-or-later
//! Step 7 of the candidates: the stair in the room of the stair, one between each two
//! storeys, all in one rectangle. Its risers and tread come from the height of the
//! storey (`stair_shapes`); its kind and its turn from the room: a U-shaped stair (two
//! flights side by side and a landing) or a straight one (flights in line with a landing
//! between them), along the room's long side or across it, the first riser on the side
//! the stair opens to (a hall, a corridor, a living room without a wall between them),
//! the arrival towards the side it opens to upstairs, the first flight along a wall. The
//! rectangle lies inside the room by the inner faces of its walls, the free part of the
//! room in front of the first riser.

use sikkatu_geom::ortho::Rect;
use sikkatu_model::catalog::{opening_rules, stair_extent};
use sikkatu_model::program::{plan_rules, stair_shapes};
use sikkatu_model::{
    Mm, Project, RoomKind, Space, Stair, StairHand, StairKind, StairStart, StrId, Wall, Xy,
};
use sikkatu_verify::layout::{uncovered, wall_line};
use sikkatu_verify::plan::{levels_in_order, wall_thickness};

fn bbox(s: &Space) -> Rect {
    let xs = s.contour.iter().map(|v| v.0 .0);
    let ys = s.contour.iter().map(|v| v.1 .0);
    Rect::new(
        xs.clone().min().unwrap_or(0),
        ys.clone().min().unwrap_or(0),
        xs.max().unwrap_or(0),
        ys.max().unwrap_or(0),
    )
}

/// For each side of `r` (x min, x max, y min, y max): the half of the thickest wall on
/// it, and whether it is open (a stretch of a passage without a wall).
fn sides_of(r: &Rect, walls: &[&Wall], p: &Project) -> [(i64, bool); 4] {
    let min = opening_rules().passage_min_mm;
    let side = |along_x: bool, pos: i64, lo: i64, hi: i64| -> (i64, bool) {
        let on: Vec<&&Wall> = walls
            .iter()
            .filter(|w| {
                wall_line(w)
                    .is_some_and(|l| l.along_x == along_x && l.pos == pos && l.lo < hi && lo < l.hi)
            })
            .collect();
        let half = on.iter().map(|w| wall_thickness(p, w)).max().unwrap_or(0) / 2;
        let cover: Vec<(i64, i64)> = on
            .iter()
            .filter_map(|w| wall_line(w).map(|l| (l.lo, l.hi)))
            .collect();
        let open = uncovered(lo, hi, &cover).iter().any(|(a, b)| b - a >= min);
        (half, open)
    };
    [
        side(false, r.x0, r.y0, r.y1),
        side(false, r.x1, r.y0, r.y1),
        side(true, r.y0, r.x0, r.x1),
        side(true, r.y1, r.x0, r.x1),
    ]
}

/// The side index of a start: 0 x min, 1 x max, 2 y min, 3 y max.
fn index(s: StairStart) -> usize {
    match s {
        StairStart::XMin => 0,
        StairStart::XMax => 1,
        StairStart::YMin => 2,
        StairStart::YMax => 3,
    }
}

fn opposite(s: StairStart) -> StairStart {
    match s {
        StairStart::XMin => StairStart::XMax,
        StairStart::XMax => StairStart::XMin,
        StairStart::YMin => StairStart::YMax,
        StairStart::YMax => StairStart::YMin,
    }
}

/// The rectangle of a stair `run` long and `across` wide in `b`, starting at `start`,
/// the first flight on `hand`: pushed to the far end and to the side of the first flight.
fn place_rect(b: &Rect, start: StairStart, hand: StairHand, run: i64, across: i64) -> Rect {
    // The direction up the first flight and the side it lies on.
    let (along_x, forward) = match start {
        StairStart::XMin => (true, true),
        StairStart::XMax => (true, false),
        StairStart::YMin => (false, true),
        StairStart::YMax => (false, false),
    };
    // Right of +x is low y, of -x high y, of +y high x, of -y low x.
    let right_low = match (along_x, forward) {
        (true, true) => true,
        (true, false) => false,
        (false, true) => false,
        (false, false) => true,
    };
    let to_low = match hand {
        StairHand::Right => right_low,
        StairHand::Left => !right_low,
    };
    let (a0, a1, c0, c1) = if along_x {
        (b.x0, b.x1, b.y0, b.y1)
    } else {
        (b.y0, b.y1, b.x0, b.x1)
    };
    let (r0, r1) = if forward {
        (a1 - run, a1)
    } else {
        (a0, a0 + run)
    };
    let (s0, s1) = if to_low {
        (c0, c0 + across)
    } else {
        (c1 - across, c1)
    };
    if along_x {
        Rect::new(r0, s0, r1, s1)
    } else {
        Rect::new(s0, r0, s1, r1)
    }
}

/// The stairs of the plan of `p`, numbered from the counter of its model.
pub fn place(p: &Project) -> Vec<Stair> {
    let order = levels_in_order(p);
    if order.len() < 2 {
        return Vec::new();
    }
    let rooms: Vec<Option<&Space>> = order
        .iter()
        .map(|l| {
            p.arch
                .spaces
                .iter()
                .find(|s| s.level == l.id && s.kind == RoomKind::Stair)
        })
        .collect();
    if rooms.iter().any(|r| r.is_none()) {
        return Vec::new();
    }
    let rooms: Vec<&Space> = rooms.into_iter().flatten().collect();
    let r = bbox(rooms[0]);
    if rooms.iter().any(|s| bbox(s) != r) {
        return Vec::new();
    }
    // The box every storey leaves inside the walls, and the open sides of each storey.
    let mut inner = r;
    let mut open: Vec<[bool; 4]> = Vec::new();
    for l in &order {
        let walls: Vec<&Wall> = p.arch.walls.iter().filter(|w| w.level == l.id).collect();
        let s = sides_of(&r, &walls, p);
        inner = Rect::new(
            inner.x0.max(r.x0 + s[0].0),
            inner.y0.max(r.y0 + s[2].0),
            inner.x1.min(r.x1 - s[1].0),
            inner.y1.min(r.y1 - s[3].0),
        );
        open.push([s[0].1, s[1].1, s[2].1, s[3].1]);
    }
    let height = order[1].elevation_mm.0 - order[0].elevation_mm.0;
    let shapes = stair_shapes(height);
    let w = plan_rules().stair.flight_width_mm;
    let (n, tread) = (shapes.risers, shapes.tread_mm);
    let (bw, bd) = (inner.width(), inner.height());
    // Every arrangement that fits, with its score; the best one.
    let mut best: Option<(i64, StairKind, StairStart, StairHand, Rect)> = None;
    let starts = [
        StairStart::XMin,
        StairStart::XMax,
        StairStart::YMin,
        StairStart::YMax,
    ];
    for kind in [StairKind::UShape, StairKind::Straight] {
        let (run, across) = stair_extent(kind, n as u32, tread, w, height);
        for start in starts {
            let along_x = matches!(start, StairStart::XMin | StairStart::XMax);
            let (len, side) = if along_x { (bw, bd) } else { (bd, bw) };
            if len < run || side < across {
                continue;
            }
            let arrive = match kind {
                StairKind::UShape => start,
                StairKind::Straight => opposite(start),
            };
            // The first riser toward the room it opens to below, the arrival toward the
            // room it opens to above; a landing of the free part of the room otherwise.
            let free = len - run;
            let mut score = 0i64;
            score += if open[0][index(start)] {
                6
            } else if free >= w {
                2
            } else {
                0
            };
            let top = open.len() - 1;
            score += if open[top][index(arrive)] {
                4
            } else if kind == StairKind::UShape && free >= w {
                1
            } else {
                0
            };
            if kind == StairKind::UShape {
                score += 1;
            }
            for hand in [StairHand::Right, StairHand::Left] {
                let rect = place_rect(&inner, start, hand, run, across);
                let better = match &best {
                    None => true,
                    Some(b) => score > b.0,
                };
                if better {
                    best = Some((score, kind, start, hand, rect));
                }
            }
        }
    }
    let Some((_, kind, start, hand, rect)) = best else {
        return Vec::new();
    };
    let str0 = p.meta.next_id.get("str").copied().unwrap_or(1).max(1);
    (0..order.len() - 1)
        .map(|k| Stair {
            id: StrId::new(str0 + k as u64),
            from: order[k].id.clone(),
            to: order[k + 1].id.clone(),
            kind,
            rect: sikkatu_model::Rect {
                min: Xy::new(rect.x0, rect.y0),
                max: Xy::new(rect.x1, rect.y1),
            },
            risers: n as u32,
            tread_mm: Mm(tread),
            width_mm: Mm(w),
            start: Some(start),
            hand: Some(hand),
            origin: None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rectangle_goes_to_the_far_end_and_the_hand() {
        let b = Rect::new(0, 0, 4000, 2100);
        // Up along +x from x min, first flight on the right: low y.
        assert_eq!(
            place_rect(&b, StairStart::XMin, StairHand::Right, 3385, 2100),
            Rect::new(615, 0, 4000, 2100)
        );
        // A straight flight from y max going down -y, on the left: low x... right of -y
        // is low x, so the left is high x.
        let c = Rect::new(0, 0, 1500, 6000);
        assert_eq!(
            place_rect(&c, StairStart::YMax, StairHand::Left, 5505, 1000),
            Rect::new(500, 0, 1500, 5505)
        );
    }
}
