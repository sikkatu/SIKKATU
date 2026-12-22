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
use sikkatu_verify::walk::{level_floor, stair_plan, Place};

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

/// A way a stair may stand in its room: its kind, the side of its first riser, the hand
/// of its first flight, and whether it stands at the near end of the room (the side it
/// starts from, the free floor beyond it) or at the far one (the free floor before it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Way {
    pub kind: StairKind,
    pub start: StairStart,
    pub hand: StairHand,
    pub near: bool,
}

/// Every way, in a fixed order: a set of them is a mask, bit `k` for the way `k`.
pub fn ways() -> Vec<Way> {
    let mut out = Vec::with_capacity(32);
    for kind in [StairKind::UShape, StairKind::Straight] {
        for start in [
            StairStart::XMin,
            StairStart::XMax,
            StairStart::YMin,
            StairStart::YMax,
        ] {
            for near in [false, true] {
                for hand in [StairHand::Right, StairHand::Left] {
                    out.push(Way {
                        kind,
                        start,
                        hand,
                        near,
                    });
                }
            }
        }
    }
    out
}

/// The steps of the stairs of a storey `height` mm high.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Steps {
    pub risers: i64,
    pub tread_mm: i64,
    pub width_mm: i64,
    pub height_mm: i64,
}

impl Steps {
    pub fn of(height_mm: i64) -> Steps {
        let s = stair_shapes(height_mm);
        Steps {
            risers: s.risers,
            tread_mm: s.tread_mm,
            width_mm: plan_rules().stair.flight_width_mm,
            height_mm,
        }
    }

    /// How long a stair of `kind` is and how wide.
    pub fn extent(&self, kind: StairKind) -> (i64, i64) {
        stair_extent(
            kind,
            self.risers as u32,
            self.tread_mm,
            self.width_mm,
            self.height_mm,
        )
    }
}

/// The rectangle of the stair that stands the way `w` in the box `b`; none when it does
/// not fit.
pub fn way_rect(b: &Rect, w: &Way, s: &Steps) -> Option<Rect> {
    let (run, across) = s.extent(w.kind);
    let along_x = matches!(w.start, StairStart::XMin | StairStart::XMax);
    let (len, side) = if along_x {
        (b.width(), b.height())
    } else {
        (b.height(), b.width())
    };
    (len >= run && side >= across).then(|| place_rect(b, w, run, across))
}

/// The rectangle of a stair `run` long and `across` wide in `b` that stands the way `w`:
/// pushed to the end the way names and to the side of the first flight.
fn place_rect(b: &Rect, w: &Way, run: i64, across: i64) -> Rect {
    // The direction up the first flight and the side it lies on.
    let (along_x, forward) = match w.start {
        StairStart::XMin => (true, true),
        StairStart::XMax => (true, false),
        StairStart::YMin => (false, true),
        StairStart::YMax => (false, false),
    };
    // Right of +x is low y, of -x high y, of +y high x, of -y low x.
    let right_low = along_x == forward;
    let to_low = match w.hand {
        StairHand::Right => right_low,
        StairHand::Left => !right_low,
    };
    let (a0, a1, c0, c1) = if along_x {
        (b.x0, b.x1, b.y0, b.y1)
    } else {
        (b.y0, b.y1, b.x0, b.x1)
    };
    let (r0, r1) = if forward != w.near {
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

/// How a stair stands in its rectangle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Arranged {
    pub kind: StairKind,
    pub start: StairStart,
    pub hand: StairHand,
    /// The rectangle of the flights and landings.
    pub rect: Rect,
    pub risers: i64,
    pub tread_mm: i64,
    pub width_mm: i64,
}

/// The box `r` leaves inside the walls on its sides on the storeys `order`, and for each
/// storey which of its sides (x min, x max, y min, y max) are open.
pub fn inner_box(p: &Project, r: &Rect, order: &[&sikkatu_model::Level]) -> (Rect, Vec<[bool; 4]>) {
    let mut inner = *r;
    let mut open: Vec<[bool; 4]> = Vec::new();
    for l in order {
        let walls: Vec<&Wall> = p.arch.walls.iter().filter(|w| w.level == l.id).collect();
        let s = sides_of(r, &walls, p);
        inner = Rect::new(
            inner.x0.max(r.x0 + s[0].0),
            inner.y0.max(r.y0 + s[2].0),
            inner.x1.min(r.x1 - s[1].0),
            inner.y1.min(r.y1 - s[3].0),
        );
        open.push([s[0].1, s[1].1, s[2].1, s[3].1]);
    }
    (inner, open)
}

/// The ways a stair from the first of `order` to the next may go up in the rectangle `r`
/// (by the axes of the walls around it, or inside a room), the best first: a way whose
/// two ends have the floor a person needs on every storey (`sikkatu_verify::walk`, PR
/// 3.16) before one whose ends stand at a wall; then the first riser toward the room it
/// opens to below and the arrival toward the room it opens to above; then a U-shaped
/// stair. Empty when no stair of either kind fits in it.
pub fn arrangements(p: &Project, r: &Rect, order: &[&sikkatu_model::Level]) -> Vec<Arranged> {
    if order.len() < 2 {
        return Vec::new();
    }
    let (inner, open) = inner_box(p, r, order);
    let steps = Steps::of(order[1].elevation_mm.0 - order[0].elevation_mm.0);
    let w = steps.width_mm;
    let side = opening_rules().passage_min_mm / 2 * 2;
    let (bottom, top) = (0, order.len() - 1);
    let mut all: Vec<(i64, usize, Arranged)> = Vec::new();
    for (k, way) in ways().iter().enumerate() {
        let Some(rect) = way_rect(&inner, way, &steps) else {
            continue;
        };
        let Way {
            kind, start, hand, ..
        } = *way;
        let along_x = matches!(start, StairStart::XMin | StairStart::XMax);
        let len = if along_x {
            inner.width()
        } else {
            inner.height()
        };
        let (run, across) = steps.extent(kind);
        let free = len - run;
        let arrive = match kind {
            StairKind::UShape => start,
            StairKind::Straight => opposite(start),
        };
        // Whether the free floor of the room lies before the first riser and at the
        // arrival.
        let at_start = !way.near;
        let at_arrival = (kind == StairKind::UShape) != way.near;
        let mut score = 0i64;
        if open[bottom][index(start)] {
            score += 6;
        } else if free >= w && at_start {
            score += 2;
        }
        if open[top][index(arrive)] {
            score += 4;
        } else if free >= w && at_arrival {
            score += 1;
        }
        if kind == StairKind::UShape {
            score += 1;
        }
        let plan = stair_plan(kind, &rect, start, hand, w, run, across, side);
        let stands = |l: &sikkatu_model::Level, at: &Place| {
            !level_floor(p, &l.id, &[plan.body]).meets(at).is_empty()
        };
        // Up from every storey but the highest, and arriving on every one but the lowest.
        if order[..top].iter().all(|l| stands(l, &plan.start))
            && order[1..].iter().all(|l| stands(l, &plan.arrive))
        {
            score += 100;
        }
        all.push((
            score,
            k,
            Arranged {
                kind,
                start,
                hand,
                rect,
                risers: steps.risers,
                tread_mm: steps.tread_mm,
                width_mm: w,
            },
        ));
    }
    all.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    let mut out: Vec<Arranged> = Vec::new();
    for (_, _, a) in all {
        if !out.contains(&a) {
            out.push(a);
        }
    }
    out
}

/// The best of [`arrangements`], or `None` when no stair of either kind fits.
pub fn arrange(p: &Project, r: &Rect, order: &[&sikkatu_model::Level]) -> Option<Arranged> {
    arrangements(p, r, order).into_iter().next()
}

/// The stair of `a` from storey `from` to `to`, numbered `id`.
pub fn stair_of(
    a: &Arranged,
    id: StrId,
    from: &sikkatu_model::LvlId,
    to: &sikkatu_model::LvlId,
) -> Stair {
    Stair {
        id,
        from: from.clone(),
        to: to.clone(),
        kind: a.kind,
        rect: sikkatu_model::Rect {
            min: Xy::new(a.rect.x0, a.rect.y0),
            max: Xy::new(a.rect.x1, a.rect.y1),
        },
        risers: a.risers as u32,
        tread_mm: Mm(a.tread_mm),
        width_mm: Mm(a.width_mm),
        start: Some(a.start),
        hand: Some(a.hand),
        origin: None,
    }
}

/// The stairs of the plan of `p`, numbered from the counter of its model, in every way
/// they may stand, the best first.
pub fn options(p: &Project) -> Vec<Vec<Stair>> {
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
    let str0 = p.meta.next_id.get("str").copied().unwrap_or(1).max(1);
    arrangements(p, &r, &order)
        .iter()
        .map(|a| {
            (0..order.len() - 1)
                .map(|k| {
                    stair_of(
                        a,
                        StrId::new(str0 + k as u64),
                        &order[k].id,
                        &order[k + 1].id,
                    )
                })
                .collect()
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
        let way = |kind, start, hand, near| Way {
            kind,
            start,
            hand,
            near,
        };
        let u = way(StairKind::UShape, StairStart::XMin, StairHand::Right, false);
        assert_eq!(
            place_rect(&b, &u, 3385, 2100),
            Rect::new(615, 0, 4000, 2100)
        );
        // At the near end: the free floor beyond it.
        assert_eq!(
            place_rect(&b, &Way { near: true, ..u }, 3385, 2100),
            Rect::new(0, 0, 3385, 2100)
        );
        // A straight flight from y max going down -y, on the left: low x... right of -y
        // is low x, so the left is high x.
        let c = Rect::new(0, 0, 1500, 6000);
        let s = way(
            StairKind::Straight,
            StairStart::YMax,
            StairHand::Left,
            false,
        );
        assert_eq!(
            place_rect(&c, &s, 5505, 1000),
            Rect::new(500, 0, 1500, 5505)
        );
        assert_eq!(ways().len(), 32);
    }
}
