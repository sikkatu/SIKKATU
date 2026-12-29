// SPDX-License-Identifier: AGPL-3.0-or-later
//! Step 6 of the candidates: doors and windows, placed on a plan in the model, so the
//! same rules serve the generator and the local edits (`swap_rooms` places the openings
//! of a storey anew).
//!
//! Doors follow a spanning tree of the rooms from the entrance (the way of the
//! constrained growth method, Lopes et al. 2010: doors first where the brief binds two
//! rooms, rooms entered from the rooms one passes through, a test of reach at the end):
//! the candidate doors are the walls two rooms share with a stretch clear of the
//! columns for the door, each with a cost by the kinds of the two rooms (a bedroom from a
//! hall is cheap, from the living room dearer); a stair and the rooms with no wall
//! between them join at no cost. The tree grows from the outside of the lowest storey
//! only through the rooms one passes through: a bedroom, a bathroom, a kitchen is a leaf
//! of it, but for an ensuite bathroom from its bedroom and the rooms of `entered_from`
//! (a pantry from the kitchen), and there is no door between two bedrooms or from a
//! bedroom into a bathroom not its own (`may_enter` of the check `plan`). The cheapest
//! tree gives the doors; then a door for each pair the brief binds (`must`, an ensuite)
//! that the tree left without one, where the way may go through it. The
//! entrance is a door in an outside wall of a room one passes through, on the side of
//! the entrance when it can be; a living or dining room by a terrace opens to it with a
//! glazed sliding door, else the kitchen, a hall or a bedroom beside it has a door there.
//!
//! Windows go into the outside walls of the rooms that need daylight, centred on the
//! stretches between the columns, the best side first (not west, where the sun of the
//! afternoon is hottest; two sides when the room has two, for the breeze), until their
//! area reaches `daylight_ratio` of the floor (the norm of the pack). Every window is
//! sized to the project: from the sill `window_sill_mm` to the head `window_head_mm`, its
//! width a multiple of `custom_step_mm` and not under `window_min_mm`. A wish of the brief
//! for more glass (`glazing`) fills its share of the outside walls, down to the floor when
//! asked, on the facade it names first (PR 3.15); with a number of sides, the share of the
//! walls of that many sides, the facade named first, a window on each side before more on
//! any (PR 3.15). A bathroom with such a wish gets its windows so too. A wet or service room with an outside wall gets a window for the air,
//! `vent_height_mm` high under the head, its area `vent_ratio` of the floor. A room two
//! storeys high has a second tier in the outside walls of the storey above along the
//! opening over it: a window over each of its own where the wall above has room, then
//! more while it lacks daylight (PR 3.15).
//!
//! A door stands where a person can stand before it on each side one walks through: not
//! onto the side of a flight, nor into a pocket beside a stair (`sikkatu_verify::walk`,
//! PR 3.16); so does the choice of the walls a door may go into.
//!
//! Every opening keeps `node_clear_mm` from the columns, the ends of its wall and the
//! other openings, and its head stays under the storey less `head_margin_mm`.
//!
//! The plan from a sketch ([`place_with`]) brings its own doors and windows; the rules
//! then only add what the plan cannot do without: a door into a room the way does not
//! reach, an entrance when the sketch has no door outside, windows while a room that
//! needs daylight (a kitchen too, PR 3.14) has too little.

use std::collections::{BTreeMap, BTreeSet};

use sikkatu_model::catalog::opening_rules;
use sikkatu_model::frame::{frame_rules, light_frame};
use sikkatu_model::program::{kind_data, plan_rules};
use sikkatu_model::{
    AdjacencyRule, Jamb, Mm, Opening, OpeningKind, OpeningMaterial, OpeningType, Operation, OpnId,
    OtpId, Project, RoomKind, Side, Space, Swing, SwingSide, Wall, WindowOperation,
};
use sikkatu_verify::layout::{
    holds_rect, open_between, open_to_outside, room_at, room_sides, wall_line, WallLine,
};
use sikkatu_verify::plan::{
    ensuite_pairs, fill, goes_out, levels_in_order, may_enter, needs_daylight, plan_texts,
    wall_reach,
};
use sikkatu_verify::walk::{level_floor, plan_of, rects_of, Floor, StairPlan};

/// The openings and the types they take.
#[derive(Clone, Debug, Default)]
pub struct Placed {
    pub openings: Vec<Opening>,
    pub types: Vec<OpeningType>,
}

/// What a type of an opening is before it has an id: a type of the catalogue, or one
/// made to the size of the project.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Spec {
    Catalogue(usize),
    Custom {
        kind: u8,
        width: i64,
        height: i64,
        sill: i64,
        operation: u8,
    },
}

/// An opening the sketch fixes: its wall (an index into `arch.walls`), its stretch on
/// the line of the wall, its kind, sill and head, the type of a door (its key in
/// `data/openings.json`; a window is made to its size), the room a door opens into (an
/// index into `arch.spaces`), the handle of its object in the sketch.
#[derive(Clone, Debug)]
pub struct Given {
    pub wall: usize,
    pub lo: i64,
    pub hi: i64,
    pub kind: OpeningKind,
    pub sill: i64,
    pub head: i64,
    pub door_key: Option<String>,
    pub into: Option<usize>,
    pub handle: String,
}

/// An opening before its id.
#[derive(Clone, Debug)]
struct Hole {
    level: usize,
    wall: usize,
    /// On the line of the wall.
    lo: i64,
    hi: i64,
    kind: OpeningKind,
    sill: i64,
    head: i64,
    spec: Spec,
    /// The room a door opens into (the outside is `spaces.len()`).
    into: Option<usize>,
    swing: Option<Swing>,
    /// The handle of the object of the sketch it comes from.
    handle: Option<String>,
}

/// An inward corner of the outline of the lowest storey, where a valley of the roof ends, and
/// the two walls that meet in it (PR 5.7).
struct Inward {
    at: (i64, i64),
    /// Each along x or not, its line, its stretch.
    walls: [(bool, i64, i64, i64); 2],
}

impl Inward {
    /// Whether the wall on the line `l` is one of the two.
    fn holds(&self, l: &WallLine) -> bool {
        let on = |w: &(bool, i64, i64, i64)| {
            w.0 == l.along_x && w.1 == l.pos && w.2 <= l.lo && l.hi <= w.3
        };
        self.walls.iter().any(on)
    }

    /// Where the corner is along the line `l`, if one of its walls lies there.
    fn along(&self, l: &WallLine) -> Option<i64> {
        self.holds(l)
            .then_some(if l.along_x { self.at.0 } else { self.at.1 })
    }
}

/// The inward corners of the outline round the rooms `ground`.
fn inward_corners(ground: &[&[sikkatu_model::Xy]]) -> Vec<Inward> {
    let ring = crate::sketch::outline_of(ground).unwrap_or_default();
    let pts: Vec<(i64, i64)> = ring.iter().map(|q| (q.0 .0, q.1 .0)).collect();
    let n = pts.len();
    let wall = |a: (i64, i64), b: (i64, i64)| {
        if a.1 == b.1 {
            (true, a.1, a.0.min(b.0), a.0.max(b.0))
        } else {
            (false, a.0, a.1.min(b.1), a.1.max(b.1))
        }
    };
    (0..n)
        .filter_map(|i| {
            let (a, b, c) = (pts[(i + n - 1) % n], pts[i], pts[(i + 1) % n]);
            let turn = i128::from(b.0 - a.0) * i128::from(c.1 - b.1)
                - i128::from(b.1 - a.1) * i128::from(c.0 - b.0);
            (turn < 0).then(|| Inward {
                at: b,
                walls: [wall(a, b), wall(b, c)],
            })
        })
        .collect()
}

/// The stretches of a wall's line where an opening may stand: between its ends and the
/// columns on it, `clear` mm away from each, less what other openings take.
pub fn free_stretches(
    l: &WallLine,
    cols: &[i64],
    taken: &[(i64, i64)],
    clear: i64,
) -> Vec<(i64, i64)> {
    let mut nodes: Vec<i64> = vec![l.lo, l.hi];
    nodes.extend(cols.iter().copied().filter(|&c| l.lo < c && c < l.hi));
    nodes.sort_unstable();
    nodes.dedup();
    let mut out = Vec::new();
    for w in nodes.windows(2) {
        let (a, b) = (w[0] + clear, w[1] - clear);
        if a >= b {
            continue;
        }
        let cover: Vec<(i64, i64)> = taken.iter().map(|&(x, y)| (x - clear, y + clear)).collect();
        out.extend(sikkatu_verify::layout::uncovered(a, b, &cover));
    }
    out
}

/// A room one passes through.
fn hub(k: RoomKind) -> bool {
    plan_rules().is_hub(k)
}

fn wet(k: RoomKind) -> bool {
    matches!(k, RoomKind::Bathroom | RoomKind::Toilet)
}

fn private(k: RoomKind) -> bool {
    matches!(k, RoomKind::Bedroom | RoomKind::Office)
}

/// The cost of a door between rooms of kinds `a` and `b`; none where there is to be no
/// door.
fn door_cost(a: RoomKind, b: RoomKind) -> f64 {
    let open = |k: RoomKind| plan_rules().is_open(k);
    let pair = |x: fn(RoomKind) -> bool, y: fn(RoomKind) -> bool| (x(a) && y(b)) || (x(b) && y(a));
    if open(a) || open(b) {
        let other = if open(a) { b } else { a };
        // A bedroom, a study, a bathroom from outdoors only when nothing else leads there
        // (PR 3.16).
        return match other {
            RoomKind::Living | RoomKind::Dining | RoomKind::Hall | RoomKind::Corridor => 2.0,
            RoomKind::Kitchen | RoomKind::Utility => 2.5,
            k if private(k) || wet(k) => 50.0,
            _ => 5.0,
        };
    }
    if hub(a) && hub(b) {
        return 1.0;
    }
    if pair(hub, wet) {
        let h = if hub(a) { a } else { b };
        return if matches!(h, RoomKind::Hall | RoomKind::Corridor) {
            1.0
        } else {
            3.0
        };
    }
    // A laundry and a store room from a hall too, where one is as near (PR 5.7).
    let service = |k: RoomKind| matches!(k, RoomKind::Utility | RoomKind::Storage);
    if (hub(a) && service(b)) || (hub(b) && service(a)) {
        let h = if hub(a) { a } else { b };
        return if matches!(h, RoomKind::Hall | RoomKind::Corridor) {
            1.0
        } else {
            1.5
        };
    }
    if pair(hub, private) {
        let h = if hub(a) { a } else { b };
        return if matches!(h, RoomKind::Hall | RoomKind::Corridor) {
            1.0
        } else {
            1.5
        };
    }
    if hub(a) || hub(b) {
        return 1.0;
    }
    let kitchen = |k: RoomKind| k == RoomKind::Kitchen;
    if (kitchen(a) && service(b)) || (kitchen(b) && service(a)) {
        return 1.0;
    }
    if pair(private, wet) {
        return 2.5;
    }
    if pair(private, private) {
        return 6.0;
    }
    if a == RoomKind::Stair || b == RoomKind::Stair {
        return 5.0;
    }
    4.0
}

/// The part of the floor `f` the room `s` lies on most: where it has the most places.
fn main_part(f: &Floor, s: &Space) -> Option<usize> {
    let rects = rects_of(&s.contour)?;
    let mut size: BTreeMap<usize, i64> = BTreeMap::new();
    for r in &rects {
        // Along the middle lines of the rectangle, both ways.
        for (along_x, t, lo, hi) in [
            (true, (r.y0 + r.y1) / 2, r.x0, r.x1),
            (false, (r.x0 + r.x1) / 2, r.y0, r.y1),
        ] {
            for (a, b, c) in f.stretches(along_x, t) {
                let len = b.min(hi) - a.max(lo);
                if len >= 0 {
                    *size.entry(c).or_default() += len + 1;
                }
            }
        }
    }
    size.into_iter()
        .max_by_key(|&(c, n)| (n, std::cmp::Reverse(c)))
        .map(|(c, _)| c)
}

/// The width of a door between rooms of kinds `a` and `b`: the narrower door of the
/// two kinds (`door_width_mm` of `data/room_kinds.json`), 900 when neither has one.
fn door_width(a: RoomKind, b: RoomKind) -> i64 {
    [a, b]
        .iter()
        .filter_map(|&k| kind_data(k).door_width_mm)
        .min()
        .unwrap_or(900)
}

/// The side an outside wall faces, in the frame of the project.
fn facing(l: &WallLine, inside_high: bool) -> Side {
    match (l.along_x, inside_high) {
        (true, true) => Side::S,
        (true, false) => Side::N,
        (false, true) => Side::W,
        (false, false) => Side::E,
    }
}

/// How good a side is for a window, lower better: north and south first (the sun of the
/// tropics stands high over them), east, west last; by the true north of the site.
fn window_rank(side: Side, north_deg: f64) -> u8 {
    let t = north_deg / 180.0 * core::f64::consts::PI;
    let (ex, ey) = (libm::cos(t), libm::sin(t));
    let (nx, ny) = match side {
        Side::N => (0.0, 1.0),
        Side::S => (0.0, -1.0),
        Side::E => (1.0, 0.0),
        Side::W => (-1.0, 0.0),
    };
    // East component of the outward normal.
    let e = nx * ex + ny * ey;
    if e < -core::f64::consts::FRAC_1_SQRT_2 {
        3
    } else if e > core::f64::consts::FRAC_1_SQRT_2 {
        2
    } else {
        1
    }
}

fn floor_to(x: i64, step: i64) -> i64 {
    x - x.rem_euclid(step)
}

fn operation_of(w: Option<WindowOperation>) -> Operation {
    match w {
        Some(WindowOperation::Fixed) => Operation::Fixed,
        Some(WindowOperation::Casement | WindowOperation::Awning) => Operation::Hinged,
        Some(WindowOperation::Sliding) | None => Operation::Sliding,
    }
}

fn op_code(o: Operation) -> u8 {
    match o {
        Operation::Fixed => 0,
        Operation::Hinged => 1,
        Operation::Sliding => 2,
        Operation::LiftSlide => 3,
    }
}

fn op_of_code(c: u8) -> Operation {
    match c {
        0 => Operation::Fixed,
        1 => Operation::Hinged,
        3 => Operation::LiftSlide,
        _ => Operation::Sliding,
    }
}

/// The doors and windows of the plan of `p`, numbered from the counters of its model;
/// the types are named in the current language.
pub fn place(p: &Project) -> Placed {
    place_with(p, None).0
}

/// The doors and windows of the plan of `p` with the openings of a sketch `given`: those
/// first, then what the rules add; with the openings, the handle of the object of the
/// sketch each comes from (none for one the rules added).
pub fn place_with(p: &Project, given: Option<&[Given]>) -> (Placed, Vec<Option<String>>) {
    let sketch = given.is_some();
    let o_rules = opening_rules();
    let clear = o_rules.node_clear_mm;
    let order = levels_in_order(p);
    let level_of: BTreeMap<&str, usize> = order
        .iter()
        .enumerate()
        .map(|(i, l)| (l.id.as_str(), i))
        .collect();
    let spaces: Vec<&Space> = p.arch.spaces.iter().collect();
    let walls: Vec<&Wall> = p.arch.walls.iter().collect();
    let frame = light_frame(&p.levels, &p.grid, &p.arch, &frame_rules());
    let rooms_on: Vec<Vec<usize>> = order
        .iter()
        .map(|l| {
            (0..spaces.len())
                .filter(|&i| spaces[i].level == l.id)
                .collect()
        })
        .collect();
    let walls_on: Vec<Vec<&Wall>> = order
        .iter()
        .map(|l| walls.iter().copied().filter(|w| w.level == l.id).collect())
        .collect();
    let lines: Vec<Option<WallLine>> = walls.iter().map(|w| wall_line(w)).collect();
    let cols_on = |l: &WallLine| -> Vec<i64> {
        frame
            .columns
            .iter()
            .filter_map(|&(x, y)| {
                let (t, q) = if l.along_x { (x, y) } else { (y, x) };
                (q == l.pos).then_some(t)
            })
            .collect()
    };
    // The rooms on the two sides of each wall, and the storey of the wall.
    let sides: Vec<(Option<usize>, Option<usize>, Option<usize>)> = walls
        .iter()
        .zip(&lines)
        .map(|(w, l)| {
            let (Some(l), Some(&lv)) = (l, level_of.get(w.level.as_str())) else {
                return (None, None, None);
            };
            let low = room_at(&spaces, &rooms_on[lv], l.along_x, l.pos, l.lo, l.hi, false);
            let high = room_at(&spaces, &rooms_on[lv], l.along_x, l.pos, l.lo, l.hi, true);
            (low, high, Some(lv))
        })
        .collect();
    let program: BTreeMap<&str, &sikkatu_model::ProgramRoom> =
        p.brief.program.iter().map(|r| (r.id.as_str(), r)).collect();
    let index: BTreeMap<&str, usize> = spaces
        .iter()
        .enumerate()
        .map(|(i, s)| (s.id.as_str(), i))
        .collect();
    let ensuite: BTreeMap<usize, usize> = ensuite_pairs(p);
    // The way may go from `a` into `b` (the outside is `spaces.len()`).
    let enter = |a: usize, b: usize| may_enter(p, &ensuite, a, b);
    let mut musts: BTreeSet<(usize, usize)> = BTreeSet::new();
    for r in &p.brief.program {
        for a in r.adjacent.iter().filter(|a| a.rel == AdjacencyRule::Must) {
            if let (Some(&x), Some(&y)) = (index.get(r.id.as_str()), index.get(a.to.as_str())) {
                musts.insert((x.min(y), x.max(y)));
            }
        }
    }
    for (&b, &bed) in &ensuite {
        musts.insert((b.min(bed), b.max(bed)));
    }
    let outside = spaces.len();
    let mut taken: Vec<Vec<(i64, i64)>> = vec![Vec::new(); walls.len()];
    let mut holes: Vec<Hole> = Vec::new();
    let catalogue = |key: &str| -> Spec {
        Spec::Catalogue(
            o_rules
                .types
                .iter()
                .position(|t| t.key == key)
                .unwrap_or_else(|| panic!("data/openings.json has no type {key}")),
        )
    };
    // The openings of the sketch, as drawn.
    for g in given.unwrap_or_default() {
        let Some(lv) = sides.get(g.wall).and_then(|s| s.2) else {
            continue;
        };
        let spec = match (&g.door_key, g.kind) {
            (Some(key), OpeningKind::Door) => catalogue(key),
            _ => Spec::Custom {
                kind: 1,
                width: g.hi - g.lo,
                height: g.head - g.sill,
                sill: g.sill,
                operation: op_code(Operation::Sliding),
            },
        };
        holes.push(Hole {
            level: lv,
            wall: g.wall,
            lo: g.lo,
            hi: g.hi,
            kind: g.kind,
            sill: g.sill,
            head: g.head,
            spec,
            into: g.into,
            swing: None,
            handle: Some(g.handle.clone()),
        });
        taken[g.wall].push((g.lo, g.hi));
    }
    // Where a person stands before a door, on each side one walks through (PR 3.16): the
    // floor of each storey less its walls and stairs, and of its parts those that hang
    // together with a room one walks through or with the end of a stair, not a pocket
    // beside a flight.
    let person = o_rules.passage_min_mm / 2 * 2;
    let heights: BTreeMap<&str, i64> = order
        .iter()
        .map(|l| (l.id.as_str(), l.elevation_mm.0))
        .collect();
    let rise = |s: &sikkatu_model::Stair| -> i64 {
        let at = |id: &str| heights.get(id).copied().unwrap_or(0);
        at(s.to.as_str()) - at(s.from.as_str())
    };
    let floors: Vec<(Floor, BTreeSet<usize>)> = order
        .iter()
        .enumerate()
        .map(|(lv, l)| {
            let on: Vec<(&sikkatu_model::Stair, StairPlan)> = p
                .arch
                .stairs
                .iter()
                .filter(|s| s.from == l.id || s.to == l.id)
                .map(|s| (s, plan_of(s, rise(s), person)))
                .collect();
            let bodies: Vec<sikkatu_geom::ortho::Rect> = on.iter().map(|(_, q)| q.body).collect();
            let f = level_floor(p, &l.id, &bodies);
            let mut good: BTreeSet<usize> = BTreeSet::new();
            for (s, q) in &on {
                let at = if s.from == l.id { &q.start } else { &q.arrive };
                good.extend(f.meets(at));
            }
            for &i in &rooms_on[lv] {
                if spaces[i].kind != RoomKind::Stair {
                    good.extend(main_part(&f, spaces[i]));
                }
            }
            (f, good)
        })
        .collect();
    // The places on the line of wall `k` where the middle of a door `width` wide may be so
    // that a person stands before it on each side one walks through.
    let before_door = |k: usize, l: &WallLine, lv: usize, width: i64| -> Vec<(i64, i64)> {
        let play = (width - person).abs() / 2;
        let (f, good) = &floors[lv];
        let mut out = vec![(l.lo, l.hi)];
        for (room, high) in [(sides[k].0, false), (sides[k].1, true)] {
            let Some(i) = room else { continue };
            if !plan_rules().is_transit(spaces[i].kind) {
                continue;
            }
            let d = wall_reach(p, walls[k], high) + person / 2;
            let t = if high { l.pos + d } else { l.pos - d };
            let may: Vec<(i64, i64)> = f
                .stretches(l.along_x, t)
                .into_iter()
                .filter(|(_, _, c)| good.contains(c))
                .map(|(a, b, _)| (a - play, b + play))
                .collect();
            out = out
                .iter()
                .flat_map(|&(a, b)| {
                    may.iter()
                        .map(move |&(x, y)| (a.max(x), b.min(y)))
                        .filter(|(x, y)| x <= y)
                })
                .collect();
        }
        out
    };
    let ground: Vec<&[sikkatu_model::Xy]> = rooms_on
        .first()
        .into_iter()
        .flatten()
        .map(|&i| spaces[i].contour.as_slice())
        .collect();
    let inward = inward_corners(&ground);
    // The free stretches of wall `k` for a door `width` wide: clear of its ends, the
    // columns and the other openings, a person before the door.
    let door_stretches =
        |k: usize, l: &WallLine, lv: usize, taken: &[(i64, i64)], width: i64| -> Vec<(i64, i64)> {
            let half = width / 2;
            let mid = before_door(k, l, lv, width);
            free_stretches(l, &cols_on(l), taken, clear)
                .into_iter()
                .flat_map(|(a, b)| {
                    mid.iter()
                        .map(move |&(x, y)| (a.max(x - half), b.min(y + half)))
                        .collect::<Vec<_>>()
                })
                .filter(|(a, b)| b - a >= width)
                .collect()
        };
    // A door of `want` (else `fallback`) width centred in the longest free stretch of wall
    // `k`; false when none holds it.
    let door_in = |k: usize,
                   into: usize,
                   taken: &mut Vec<Vec<(i64, i64)>>,
                   holes: &mut Vec<Hole>,
                   types: &[(Spec, i64)],
                   dry: bool|
     -> bool {
        let Some(l) = lines[k] else {
            return false;
        };
        let Some(lv) = sides[k].2 else {
            return false;
        };
        // Under the end of a valley all the water of two slopes comes down.
        let mut kept = taken[k].clone();
        if dry && lv == 0 && (sides[k].0.is_none() || sides[k].1.is_none()) {
            let wet = o_rules.valley_clear_mm;
            let of = inward.iter().filter_map(|c| c.along(&l));
            kept.extend(of.map(|v| (v - wet, v + wet)));
        }
        for (spec, width) in types {
            let free = door_stretches(k, &l, lv, &kept, *width);
            let best = free.iter().max_by_key(|(a, b)| (b - a, -a));
            if let Some(&(a, b)) = best {
                let lo = a + (b - a - width) / 2;
                let lo = floor_to(lo, 50).max(a);
                let t = match spec {
                    Spec::Catalogue(i) => &o_rules.types[*i],
                    Spec::Custom { .. } => unreachable!("doors come from the catalogue"),
                };
                holes.push(Hole {
                    level: lv,
                    wall: k,
                    lo,
                    hi: lo + width,
                    kind: OpeningKind::Door,
                    sill: 0,
                    head: t.height_mm,
                    spec: spec.clone(),
                    into: Some(into),
                    swing: None,
                    handle: None,
                });
                taken[k].push((lo, lo + width));
                return true;
            }
        }
        false
    };
    let roofed = |i: usize| spaces[i].open_sky.is_none();
    let door_types = |a: RoomKind, b: RoomKind, on_roof: bool| -> Vec<(Spec, i64)> {
        let mut v = Vec::new();
        // Onto a terrace on a roof one goes from a bedroom by a glazed door too (PR 5.7).
        let garden = |k: RoomKind| {
            let upstairs = on_roof && matches!(k, RoomKind::Bedroom | RoomKind::Office);
            matches!(k, RoomKind::Living | RoomKind::Dining) || upstairs
        };
        let terrace = |k: RoomKind| k == RoomKind::Terrace;
        if (garden(a) && terrace(b)) || (garden(b) && terrace(a)) {
            let g = o_rules.by_key("garden");
            v.push((catalogue("garden"), g.width_mm));
        }
        let w = door_width(a, b);
        let d = o_rules.door(w);
        v.push((catalogue(&d.key), d.width_mm));
        // A narrower door when the wall is short.
        for t in o_rules.types.iter().filter(|t| {
            t.kind == OpeningKind::Door && t.key.starts_with("door-") && t.width_mm < d.width_mm
        }) {
            v.push((catalogue(&t.key), t.width_mm));
        }
        v
    };
    // ---------------------------------------------------------------- the entrance
    let entry = p
        .brief
        .entry_side
        .as_ref()
        .map(|e| e.value)
        .unwrap_or(Side::S);
    let open = |r: usize| plan_rules().is_open(spaces[r].kind);
    // The side, how good the room is, whether through a terrace, the wall, the room.
    let mut entries: Vec<(u8, u8, bool, usize, usize)> = Vec::new();
    for (k, (low, high, lv)) in sides.iter().enumerate() {
        if *lv != Some(0) || !walls[k].external {
            continue;
        }
        let (room, inside_high, porch) = match (*low, *high) {
            (Some(r), None) => (r, false, false),
            (None, Some(r)) => (r, true, false),
            (Some(a), Some(b)) if open(b) && !open(a) => (a, false, true),
            (Some(a), Some(b)) if open(a) && !open(b) => (b, true, true),
            _ => continue,
        };
        let Some(l) = lines[k] else { continue };
        let kind = spaces[room].kind;
        // From a terrace or a carport, open to the outside, one comes into a hall (PR 5.7).
        if porch && !matches!(kind, RoomKind::Hall | RoomKind::Corridor) {
            continue;
        }
        let rank = [
            RoomKind::Hall,
            RoomKind::Corridor,
            RoomKind::Living,
            RoomKind::Dining,
        ]
        .iter()
        .position(|&x| x == kind)
        .unwrap_or(9) as u8;
        if plan_rules().is_open(kind) || wet(kind) || private(kind) || kind == RoomKind::Stair {
            continue;
        }
        let side = u8::from(facing(&l, inside_high) != entry);
        entries.push((side, rank, porch, k, room));
    }
    entries.sort();
    let mut entry_room: Option<usize> = None;
    // A door of the sketch in an outside wall of the lowest storey is the entrance: to the
    // street, or to a terrace or a carport open to it.
    for g in given.unwrap_or_default() {
        if g.kind != OpeningKind::Door || !walls[g.wall].external {
            continue;
        }
        let (low, high, lv) = sides[g.wall];
        if lv != Some(0) {
            continue;
        }
        let room = match (low, high) {
            (Some(r), None) | (None, Some(r)) => Some(r),
            (Some(a), Some(b)) if open(a) && !open(b) => Some(b),
            (Some(a), Some(b)) if open(b) && !open(a) => Some(a),
            _ => None,
        };
        if room.is_some() {
            entry_room = entry_room.or(room);
        }
    }
    if entry_room.is_some() {
        entries.clear();
    }
    // Of the walls of rooms as good first one with a place away from the end of a valley
    // (PR 5.7); to come in through the hall matters more.
    let mut tries: Vec<(u8, u8, bool, bool, usize, usize)> = Vec::new();
    for &(side, rank, porch, k, room) in &entries {
        let of = |wet| (side, rank, porch, wet, k, room);
        tries.extend([of(false), of(true)]);
    }
    tries.sort_unstable();
    let mut porch_of: Option<(usize, usize)> = None;
    for (_, _, porch, wet, k, room) in tries {
        let ty = vec![
            (catalogue("entry"), o_rules.by_key("entry").width_mm),
            (catalogue("door-900"), o_rules.by_key("door-900").width_mm),
        ];
        if door_in(k, room, &mut taken, &mut holes, &ty, !wet) {
            entry_room = Some(room);
            if let (Some(a), Some(b), true) = (sides[k].0, sides[k].1, porch) {
                porch_of = Some((a.min(b), a.max(b)));
            }
            break;
        }
    }
    // ---------------------------------------------------------------- the tree
    // Edges: (cost, a, b, wall or none for a passage).
    let mut edges: Vec<(f64, usize, usize, Option<usize>)> = Vec::new();
    if let Some(r) = entry_room {
        edges.push((0.0, outside, r, None));
    }
    // The doors of the sketch join their rooms as they are.
    let mut given_between: BTreeSet<(usize, usize)> = porch_of.into_iter().collect();
    for g in given.unwrap_or_default() {
        if g.kind != OpeningKind::Door {
            continue;
        }
        let Some((low, high, Some(_))) = sides.get(g.wall).copied() else {
            continue;
        };
        let (a, b) = (low.unwrap_or(outside), high.unwrap_or(outside));
        if a != b {
            edges.push((0.0, a.min(b), a.max(b), None));
            given_between.insert((a.min(b), a.max(b)));
        }
    }
    let min_pass = o_rules.passage_min_mm;
    for (lv, rooms) in rooms_on.iter().enumerate() {
        for (x, &i) in rooms.iter().enumerate() {
            for &j in &rooms[x + 1..] {
                if open_between(spaces[i], spaces[j], &walls_on[lv]) >= min_pass {
                    edges.push((0.0, i, j, None));
                }
            }
            if lv == 0 {
                let others: Vec<&Space> = rooms
                    .iter()
                    .filter(|&&j| j != i)
                    .map(|&j| spaces[j])
                    .collect();
                if open_to_outside(spaces[i], &others, &walls_on[lv]) >= min_pass {
                    edges.push((0.0, i, outside, None));
                }
            }
        }
    }
    for s in &p.arch.stairs {
        let room_on = |lvl: &sikkatu_model::LvlId| {
            spaces.iter().position(|sp| {
                &sp.level == lvl
                    && sikkatu_verify::layout::holds_rect(
                        &sp.contour,
                        s.rect.min.0 .0,
                        s.rect.min.1 .0,
                        s.rect.max.0 .0,
                        s.rect.max.1 .0,
                    )
            })
        };
        if let (Some(a), Some(b)) = (room_on(&s.from), room_on(&s.to)) {
            edges.push((0.0, a, b, None));
        }
    }
    for (k, (low, high, _)) in sides.iter().enumerate() {
        let (Some(a), Some(b)) = (*low, *high) else {
            continue;
        };
        let (ka, kb) = (spaces[a].kind, spaces[b].kind);
        // No door where the way may not go either way: between two bedrooms, from a
        // bedroom into a bathroom not its own, from a kitchen into a bedroom.
        if !enter(a, b) && !enter(b, a) {
            continue;
        }
        let ens = |x: usize, y: usize| ensuite.get(&x) == Some(&y);
        let cost = if ens(a, b) || ens(b, a) {
            0.5
        } else if ensuite.contains_key(&a) || ensuite.contains_key(&b) {
            continue;
        } else {
            door_cost(ka, kb)
        };
        // A door needs a free stretch as wide as the narrowest door the pair can take.
        let (Some(l), Some(lv)) = (lines[k], sides[k].2) else {
            continue;
        };
        let on_roof = !(roofed(a) && roofed(b));
        let need = door_types(ka, kb, on_roof).iter().map(|t| t.1).min();
        let need = need.unwrap_or(700);
        if door_stretches(k, &l, lv, &taken[k], need).is_empty() {
            continue;
        }
        edges.push((cost, a, b, Some(k)));
    }
    edges.sort_by(|x, y| {
        x.0.total_cmp(&y.0)
            .then(x.1.cmp(&y.1))
            .then(x.2.cmp(&y.2))
            .then(x.3.cmp(&y.3))
    });
    let mut in_tree = vec![false; outside + 1];
    in_tree[outside] = true;
    let mut doors_between: BTreeSet<(usize, usize)> = given_between;
    loop {
        // The cheapest edge out of the tree into a room the way may go into from there.
        let next = edges
            .iter()
            .find(|e| {
                in_tree[e.1] != in_tree[e.2]
                    && if in_tree[e.1] {
                        enter(e.1, e.2)
                    } else {
                        enter(e.2, e.1)
                    }
            })
            .cloned();
        let Some((_, a, b, wall)) = next else {
            break;
        };
        if let Some(k) = wall {
            let on_roof = !(roofed(a) && roofed(b));
            let tys = door_types(spaces[a].kind, spaces[b].kind, on_roof);
            // The door opens into the room the tree reaches through it.
            let into = if in_tree[a] { b } else { a };
            if door_in(k, into, &mut taken, &mut holes, &tys, false) {
                doors_between.insert((a.min(b), a.max(b)));
            } else {
                // The stretch went to another opening: drop the edge and look again.
                edges.retain(|e| e.3 != Some(k));
                continue;
            }
        }
        in_tree[a] = true;
        in_tree[b] = true;
    }
    // Pairs the brief binds, and a living room by a terrace (the generator's; the plan of
    // a sketch keeps the doors it has).
    let mut extra: BTreeSet<(usize, usize)> = if sketch {
        BTreeSet::new()
    } else {
        musts.clone()
    };
    for (_, low, high) in sides.iter().map(|s| (s.2, s.0, s.1)).filter(|_| !sketch) {
        if let (Some(a), Some(b)) = (low, high) {
            let g = |k: RoomKind| matches!(k, RoomKind::Living | RoomKind::Dining);
            let o = |k: RoomKind| k == RoomKind::Terrace;
            let (ka, kb) = (spaces[a].kind, spaces[b].kind);
            // Every room beside a terrace on a roof one goes out of has its door to it (PR 5.7).
            let out = |a: usize, b: usize| !roofed(a) && roofed(b) && goes_out(spaces[b].kind);
            if (g(ka) && o(kb)) || (g(kb) && o(ka)) || out(a, b) || out(b, a) {
                extra.insert((a.min(b), a.max(b)));
            }
        }
    }
    for (a, b) in extra {
        if doors_between.contains(&(a, b)) || !(enter(a, b) || enter(b, a)) {
            continue;
        }
        let on_roof = !(roofed(a) && roofed(b));
        let tys = door_types(spaces[a].kind, spaces[b].kind, on_roof);
        // Into the room one does not pass through, else into the smaller one.
        let into = match (hub(spaces[a].kind), hub(spaces[b].kind)) {
            (true, false) => b,
            (false, true) => a,
            _ if spaces[b].net_area_m2.0 < spaces[a].net_area_m2.0 => b,
            _ => a,
        };
        for (k, s) in sides.iter().enumerate() {
            let between = (s.0 == Some(a) && s.1 == Some(b)) || (s.0 == Some(b) && s.1 == Some(a));
            if between && door_in(k, into, &mut taken, &mut holes, &tys, false) {
                doors_between.insert((a, b));
                break;
            }
        }
    }
    // A terrace no living or dining room opens to has a door from the room beside it one
    // would come from: the kitchen, a hall, a bedroom (PR 3.16).
    for (t, _) in (spaces.iter().enumerate())
        .filter(|(_, x)| !sketch && x.kind == RoomKind::Terrace)
        .collect::<Vec<_>>()
    {
        let shut = |j: usize| !plan_rules().is_open(spaces[j].kind);
        if doors_between
            .iter()
            .any(|&(a, b)| (a == t && shut(b)) || (b == t && shut(a)))
        {
            continue;
        }
        let rank = [
            RoomKind::Kitchen,
            RoomKind::Hall,
            RoomKind::Corridor,
            RoomKind::Bedroom,
        ];
        let mut beside: Vec<(usize, usize, usize)> = Vec::new();
        for (k, s) in sides.iter().enumerate() {
            let j = match (s.0, s.1) {
                (Some(a), Some(b)) if a == t => b,
                (Some(a), Some(b)) if b == t => a,
                _ => continue,
            };
            if let Some(r) = rank.iter().position(|&x| x == spaces[j].kind) {
                beside.push((r, j, k));
            }
        }
        beside.sort_unstable();
        for (_, j, k) in beside {
            let tys = door_types(spaces[j].kind, RoomKind::Terrace, !roofed(t));
            if door_in(k, j, &mut taken, &mut holes, &tys, false) {
                doors_between.insert((j.min(t), j.max(t)));
                break;
            }
        }
    }
    // An L looks into its yard: a glazed door from the living room, else from the dining
    // room, the kitchen or the hall, in a wall at an inward corner of the outline (PR 5.7).
    if !sketch {
        let rank = [
            RoomKind::Living,
            RoomKind::Dining,
            RoomKind::Kitchen,
            RoomKind::Hall,
        ];
        let mut walls_of: Vec<(usize, i64, usize, usize)> = Vec::new();
        for (k, s) in sides.iter().enumerate() {
            let (room, l) = match (s.0, s.1, s.2, lines[k]) {
                (Some(r), None, Some(0), Some(l)) | (None, Some(r), Some(0), Some(l)) => (r, l),
                _ => continue,
            };
            let on = inward.iter().any(|c| c.holds(&l));
            if let (true, Some(r)) = (on, rank.iter().position(|&x| x == spaces[room].kind)) {
                walls_of.push((r, -l.len(), k, room));
            }
        }
        walls_of.sort_unstable();
        let has = holes.iter().any(|h| {
            h.kind == OpeningKind::Door && walls_of.iter().any(|w| w.2 == h.wall && w.0 < 3)
        });
        for &(_, _, k, room) in walls_of.iter().filter(|_| !has) {
            let tys = door_types(RoomKind::Living, RoomKind::Terrace, false);
            if door_in(k, room, &mut taken, &mut holes, &tys, true) {
                break;
            }
        }
    }
    // ---------------------------------------------------------------- the windows
    let north = p.site.north_angle_deg.as_ref().map_or(0.0, |a| a.value.0);
    let ratio = o_rules.daylight_ratio;
    let step = o_rules.custom_step_mm;
    let least = o_rules.window_min_mm;
    let up_to = |x: i64| (x + step - 1).div_euclid(step) * step;
    for (i, s) in spaces.iter().enumerate() {
        let Some(&lv) = level_of.get(s.level.as_str()) else {
            continue;
        };
        let kind = s.kind;
        if plan_rules().is_open(kind) {
            continue;
        }
        // Windows where the check asks for daylight and where the kind of the room wants
        // it (`needs_daylight` of `data/room_kinds.json`: the kitchen too), in a plan of a
        // sketch as well (PR 3.14). A room the user wants without windows gets none, not
        // even one for the air.
        let dark = p.brief.program.iter().any(|r| {
            r.id == s.id
                && r.daylight.as_ref().is_some_and(|d| {
                    !d.value && matches!(d.source, sikkatu_model::Source::User { .. })
                })
        });
        // A room the user wants glazed (a window down to the floor, a share of its walls)
        // gets its windows like a room that needs daylight, a bathroom too (PR 3.15).
        let glazed_wish = p.brief.program.iter().any(|r| {
            r.id == s.id
                && r.glazing.as_ref().is_some_and(|g| {
                    g.value.to_floor == Some(true)
                        || g.value.share.is_some()
                        || g.value.sides.is_some()
                })
        });
        // A large room of kind `other` (a gym, a playroom) has windows like a living room,
        // though no norm asks for them (PR 3.16).
        let large = kind == RoomKind::Other && s.net_area_m2.0 >= o_rules.other_lit_from_m2;
        let wants = !dark
            && (needs_daylight(p, s) || kind_data(kind).needs_daylight || glazed_wish || large);
        let small = !wants && !dark && (wet(kind) || kind == RoomKind::Utility);
        let hall = !wants
            && !dark
            && !sketch
            && matches!(kind, RoomKind::Hall | RoomKind::Corridor)
            && s.net_area_m2.0 >= o_rules.hall_lit_from_m2;
        if !wants && !small && !hall {
            continue;
        }
        // The outside walls of the room, the side each faces.
        let mut outer: Vec<(usize, Side)> = Vec::new();
        for (k, (low, high, wlv)) in sides.iter().enumerate() {
            if *wlv != Some(lv) || !walls[k].external {
                continue;
            }
            let Some(l) = lines[k] else { continue };
            if *low == Some(i) {
                outer.push((k, facing(&l, false)));
            } else if *high == Some(i) {
                outer.push((k, facing(&l, true)));
            }
        }
        if outer.is_empty() {
            continue;
        }
        let storey = order[lv].height_mm.0;
        let max_head = storey - o_rules.head_margin_mm;
        let head = o_rules.window_head_mm.min(max_head);
        let add = |k: usize,
                   lo: i64,
                   width: i64,
                   sill: i64,
                   operation: Operation,
                   taken: &mut Vec<Vec<(i64, i64)>>,
                   holes: &mut Vec<Hole>| {
            holes.push(Hole {
                level: lv,
                wall: k,
                lo,
                hi: lo + width,
                kind: OpeningKind::Window,
                sill,
                head,
                spec: Spec::Custom {
                    kind: 1,
                    width,
                    height: head - sill,
                    sill,
                    operation: op_code(operation),
                },
                into: None,
                swing: None,
                handle: None,
            });
            taken[k].push((lo, lo + width));
        };
        // Free stretches by side, the best side first, the longest stretch first.
        let stretches = |taken: &Vec<Vec<(i64, i64)>>| -> Vec<(u8, Side, usize, i64, i64)> {
            let mut v: Vec<(u8, Side, usize, i64, i64)> = Vec::new();
            for &(k, side) in &outer {
                let Some(l) = lines[k] else { continue };
                for (a, b) in free_stretches(&l, &cols_on(&l), &taken[k], clear) {
                    if b - a >= least {
                        v.push((window_rank(side, north), side, k, a, b));
                    }
                }
            }
            v.sort_by_key(|&(r, side, k, a, b)| (r, std::cmp::Reverse(b - a), side as u8, k, a));
            v
        };
        // A window of `want` mm, or as much of it as the stretch holds, centred on it.
        let fit = |a: i64, b: i64, want: i64| -> Option<(i64, i64)> {
            let width = floor_to(want.max(least).min(b - a), step);
            (width >= least).then(|| (floor_to(a + (b - a - width) / 2, 50).max(a), width))
        };
        if hall {
            // One window, not behind a stair (PR 3.16).
            let mut busy = taken.clone();
            for &(k, _) in &outer {
                let Some(l) = lines[k] else { continue };
                let stairs = p.arch.stairs.iter();
                for q in stairs.filter(|q| q.from == s.level || q.to == s.level) {
                    let (lo, hi) = (q.rect.min, q.rect.max);
                    let ((n0, n1), (a, b)) = if l.along_x {
                        ((lo.1 .0, hi.1 .0), (lo.0 .0, hi.0 .0))
                    } else {
                        ((lo.0 .0, hi.0 .0), (lo.1 .0, hi.1 .0))
                    };
                    let near = (n0 - l.pos).abs().min((n1 - l.pos).abs());
                    if near < o_rules.passage_min_mm {
                        busy[k].push((a, b));
                    }
                }
                busy[k].sort_unstable();
            }
            let best = stretches(&busy)
                .into_iter()
                .find(|x| x.4 - x.3 >= o_rules.hall_window_mm);
            if let Some((_, _, k, a, b)) = best {
                if let Some((lo, width)) = fit(a, b, o_rules.hall_window_mm) {
                    let sill = o_rules.window_sill_mm;
                    add(
                        k,
                        lo,
                        width,
                        sill,
                        Operation::Hinged,
                        &mut taken,
                        &mut holes,
                    );
                }
            }
            continue;
        }
        if small && sketch {
            // A wet room of a sketch keeps the windows it has (or none: an extract fan).
            continue;
        }
        if small {
            // A window for the air: `vent_height_mm` high under the head, its area
            // `vent_ratio` of the floor.
            let sill = head - o_rules.vent_height_mm;
            let want = up_to(
                (o_rules.vent_ratio * s.net_area_m2.0 * 1e6 / o_rules.vent_height_mm as f64).ceil()
                    as i64,
            );
            if let Some(&(_, _, k, a, b)) = stretches(&taken).first() {
                if let Some((lo, width)) = fit(a, b, want) {
                    add(
                        k,
                        lo,
                        width,
                        sill,
                        Operation::Hinged,
                        &mut taken,
                        &mut holes,
                    );
                }
            }
            continue;
        }
        let need = ratio * s.net_area_m2.0 * 1e6;
        let glazing = program
            .get(s.id.as_str())
            .and_then(|r| r.glazing.as_ref())
            .map(|g| &g.value);
        let to_floor = glazing.and_then(|g| g.to_floor).unwrap_or(false);
        let share = glazing.and_then(|g| g.share).map(|x| x.0);
        // The facade the user wants the windows on, its stretches first (PR 3.15).
        let facade = glazing
            .and_then(|g| g.side)
            .map(|f| crate::zoning::facade_side(f, crate::footprint::entry_side(p)));
        let op = operation_of(glazing.and_then(|g| g.operation));
        // The windows and glazed sliding doors of the sketch in the outside walls of the
        // room count first.
        let lets_light = |g: &&Given| match (&g.door_key, g.kind) {
            (_, OpeningKind::Window) => true,
            (Some(key), OpeningKind::Door) => matches!(
                o_rules.by_key(key).operation,
                Operation::Sliding | Operation::LiftSlide
            ),
            (None, OpeningKind::Door) => false,
        };
        let mut area: f64 = given
            .unwrap_or_default()
            .iter()
            .filter(|g| outer.iter().any(|&(k, _)| k == g.wall))
            .filter(lets_light)
            .map(|g| ((g.hi - g.lo) * (g.head - g.sill)) as f64)
            .sum();
        // The sides the user names the number of (PR 3.15): the facade named first, then
        // the best sides.
        let chosen: Option<Vec<Side>> = glazing.and_then(|g| g.sides).map(|n| {
            let mut order: Vec<Side> = Vec::new();
            if let Some(f) = facade {
                if outer.iter().any(|&(_, sd)| sd == f) {
                    order.push(f);
                }
            }
            for x in stretches(&taken) {
                if !order.contains(&x.1) {
                    order.push(x.1);
                }
            }
            order.truncate(usize::from(n));
            order
        });
        if !sketch && glazing.is_some() && (to_floor || share.is_some()) {
            // Windows over the share of the outside walls the brief asks for (all of
            // each free stretch for a window down to the floor); of the walls of the
            // sides named, when the user names how many.
            let on = |sd: Side| chosen.as_ref().is_none_or(|c| c.contains(&sd));
            let total: i64 = outer
                .iter()
                .filter(|&&(_, sd)| on(sd))
                .filter_map(|&(k, _)| lines[k].map(|l| l.len()))
                .sum();
            let mut want = share.map_or(i64::MAX, |sh| (sh * total as f64) as i64);
            let sill = if to_floor { 0 } else { o_rules.window_sill_mm };
            // Down to the floor without a share: the walls towards an open room (a
            // terrace), else the walls of the best side; with a share, the best stretches
            // first, those towards an open room before the others.
            let to_open = |k: usize| sides[k].0.is_some() && sides[k].1.is_some();
            let mut st = stretches(&taken);
            if let Some(c) = &chosen {
                st.retain(|x| c.contains(&x.1));
            } else if let Some(f) = facade {
                if st.iter().any(|x| x.1 == f) {
                    st.retain(|x| x.1 == f);
                }
            }
            if to_floor {
                st.sort_by_key(|&(r, _, k, a, b)| (!to_open(k), r, std::cmp::Reverse(b - a), k, a));
                if share.is_none() && chosen.is_none() {
                    let first = st.first().map(|x| (to_open(x.2), x.1));
                    st.retain(|x| {
                        first.is_some_and(
                            |(open, side)| {
                                if open {
                                    to_open(x.2)
                                } else {
                                    x.1 == side
                                }
                            },
                        )
                    });
                }
            }
            let mut used_side: BTreeSet<usize> = BTreeSet::new();
            if let Some(c) = &chosen {
                // A window on each side named first, the longest stretch of each with its
                // part of the share, then the other stretches of those sides in turn.
                let with: Vec<Side> = c
                    .iter()
                    .copied()
                    .filter(|sd| st.iter().any(|x| x.1 == *sd))
                    .collect();
                let mut used: BTreeSet<usize> = BTreeSet::new();
                let mut left = with.len() as i64;
                for sd in &with {
                    let Some(i) = st.iter().position(|x| x.1 == *sd) else {
                        continue;
                    };
                    let part = if share.is_some() {
                        (want.max(0) + left - 1) / left.max(1)
                    } else {
                        i64::MAX
                    };
                    left -= 1;
                    let (_, _, k, a, b) = st[i];
                    let width = floor_to((b - a).min(part), step);
                    if width < least {
                        continue;
                    }
                    let lo = floor_to(a + (b - a - width) / 2, 50).max(a);
                    add(k, lo, width, sill, op, &mut taken, &mut holes);
                    used.insert(i);
                    area += (width * (head - sill)) as f64;
                    want -= width;
                }
                for (i, &(_, _, k, a, b)) in st.iter().enumerate() {
                    if want <= 0 {
                        break;
                    }
                    if used.contains(&i) {
                        continue;
                    }
                    let width = floor_to((b - a).min(want), step);
                    if width < least {
                        continue;
                    }
                    let lo = floor_to(a + (b - a - width) / 2, 50).max(a);
                    add(k, lo, width, sill, op, &mut taken, &mut holes);
                    area += (width * (head - sill)) as f64;
                    want -= width;
                }
                st.clear();
            }
            for (_, _, k, a, b) in st {
                if want <= 0 {
                    break;
                }
                // Down to the floor without a share, every stretch of the chosen walls;
                // otherwise one window a wall.
                if used_side.contains(&k) && !(to_floor && share.is_none()) {
                    continue;
                }
                let width = floor_to((b - a).min(want), step);
                if width < least {
                    continue;
                }
                let lo = floor_to(a + (b - a - width) / 2, 50).max(a);
                add(k, lo, width, sill, op, &mut taken, &mut holes);
                used_side.insert(k);
                area += (width * (head - sill)) as f64;
                want -= width;
            }
        }
        // Windows from the sill to the head: one on each of the two best sides (the
        // breeze), the width the daylight still asks for shared between them, then more
        // on the next stretches until the floor has its daylight.
        let sill = o_rules.window_sill_mm;
        let h = (head - sill).max(1);
        let st = stretches(&taken);
        let mut sides_of: Vec<Side> = Vec::new();
        for x in &st {
            if !sides_of.contains(&x.1) {
                sides_of.push(x.1);
            }
        }
        if let Some(f) = facade {
            if let Some(at) = sides_of.iter().position(|&x| x == f) {
                let f = sides_of.remove(at);
                sides_of.insert(0, f);
            }
        }
        // As many sides as the user names, two at least (the breeze), PR 3.15.
        if let Some(c) = &chosen {
            for (at, sd) in c.iter().enumerate() {
                if let Some(from) = sides_of.iter().position(|x| x == sd) {
                    let sd = sides_of.remove(from);
                    sides_of.insert(at.min(sides_of.len()), sd);
                }
            }
        }
        let first = sides_of
            .len()
            .min(chosen.as_ref().map_or(2, |c| c.len().max(2)));
        if !sketch && area < need && first > 0 {
            let width = up_to(((need - area) / h as f64).ceil() as i64);
            let each = up_to((width + first as i64 - 1) / first as i64);
            for side in sides_of.iter().take(first) {
                let found = stretches(&taken).into_iter().find(|x| x.1 == *side);
                let Some((_, _, k, a, b)) = found else {
                    continue;
                };
                if let Some((lo, w)) = fit(a, b, each) {
                    add(k, lo, w, sill, op, &mut taken, &mut holes);
                    area += (w * h) as f64;
                }
            }
        }
        while area < need {
            let Some(&(_, _, k, a, b)) = stretches(&taken).first() else {
                break;
            };
            let want = up_to(((need - area) / h as f64).ceil() as i64);
            let Some((lo, w)) = fit(a, b, want) else {
                break;
            };
            add(k, lo, w, sill, op, &mut taken, &mut holes);
            area += (w * h) as f64;
        }
        // A room two storeys high has a second tier of windows in the outside walls of
        // the storey above along the opening over it, the second light (PR 3.15): one
        // over each window of the room where the wall above has room for it, one as wide as
        // the widest of them where none stands so (PR 3.16), then more while the room lacks
        // daylight.
        let high = program
            .get(s.id.as_str())
            .and_then(|r| r.double_height.as_ref())
            .is_some_and(|d| d.value);
        if !sketch && high && lv + 1 < order.len() {
            let up = lv + 1;
            let room_sides = room_sides(&s.contour);
            let mut up_walls: Vec<(usize, Side)> = Vec::new();
            for (k, (low, high, wlv)) in sides.iter().enumerate() {
                if *wlv != Some(up) || !walls[k].external || low.is_some() || high.is_some() {
                    continue;
                }
                let Some(l) = lines[k] else { continue };
                let along = room_sides.iter().find(|sd| {
                    sd.along_x == l.along_x && sd.pos == l.pos && sd.lo <= l.lo && l.hi <= sd.hi
                });
                if let Some(sd) = along {
                    up_walls.push((k, facing(&l, sd.inside_high)));
                }
            }
            let up_storey = order[up].height_mm.0;
            let up_head = o_rules
                .window_head_mm
                .min(up_storey - o_rules.head_margin_mm);
            let up_sill = o_rules.window_sill_mm;
            let up_h = (up_head - up_sill).max(1);
            let upper = |k: usize, lo: i64, width: i64| Hole {
                level: up,
                wall: k,
                lo,
                hi: lo + width,
                kind: OpeningKind::Window,
                sill: up_sill,
                head: up_head,
                spec: Spec::Custom {
                    kind: 1,
                    width,
                    height: up_head - up_sill,
                    sill: up_sill,
                    operation: op_code(op),
                },
                into: None,
                swing: None,
                handle: None,
            };
            let below: Vec<(usize, i64, i64)> = holes
                .iter()
                .filter(|h| {
                    h.level == lv
                        && h.kind == OpeningKind::Window
                        && outer.iter().any(|&(k, _)| k == h.wall)
                })
                .map(|h| (h.wall, h.lo, h.hi))
                .collect();
            let widest = below.iter().map(|&(_, a, b)| b - a).max().unwrap_or(least);
            let mut tier = 0usize;
            for (kb, lo, hi) in below {
                let Some(lb) = lines[kb] else { continue };
                for &(k, _) in &up_walls {
                    let Some(l) = lines[k] else { continue };
                    if l.along_x != lb.along_x || l.pos != lb.pos {
                        continue;
                    }
                    let free = free_stretches(&l, &cols_on(&l), &taken[k], clear);
                    if free.iter().any(|&(a, b)| a <= lo && hi <= b) {
                        holes.push(upper(k, lo, hi - lo));
                        tier += 1;
                        taken[k].push((lo, hi));
                        area += ((hi - lo) * up_h) as f64;
                    }
                }
            }
            let mut free: Vec<(u8, usize, i64, i64)> = Vec::new();
            for &(k, side) in &up_walls {
                let Some(l) = lines[k] else { continue };
                for (a, b) in free_stretches(&l, &cols_on(&l), &taken[k], clear) {
                    if b - a >= least {
                        free.push((window_rank(side, north), k, a, b));
                    }
                }
            }
            free.sort_by_key(|&(r, k, a, b)| (r, std::cmp::Reverse(b - a), k, a));
            for (_, k, a, b) in free {
                if area >= need && tier > 0 {
                    break;
                }
                let lacks = up_to(((need - area).max(0.0) / up_h as f64).ceil() as i64);
                let want = if tier == 0 { lacks.max(widest) } else { lacks };
                let Some((lo, width)) = fit(a, b, want) else {
                    continue;
                };
                tier += 1;
                holes.push(upper(k, lo, width));
                taken[k].push((lo, lo + width));
                area += (width * up_h) as f64;
            }
        }
    }
    // ---------------------------------------------------------------- the swings
    for h in holes.iter_mut().filter(|h| h.kind == OpeningKind::Door) {
        let hinged = match &h.spec {
            Spec::Catalogue(i) => o_rules.types[*i].operation == Operation::Hinged,
            Spec::Custom { operation, .. } => op_of_code(*operation) == Operation::Hinged,
        };
        if !hinged {
            continue;
        }
        let (Some(l), Some(into)) = (lines[h.wall], h.into) else {
            continue;
        };
        let (low, high, _) = sides[h.wall];
        h.swing = swing(&l, h.lo, h.hi, into, low, high, &spaces);
    }
    finish(p, holes, &walls, &lines)
}

/// How a hinged door between the rooms `low` and `high` of the wall's line swings: into
/// the room `into` when its leaf, `hi - lo` wide, sweeps inside that room, else into the
/// other room when it does there; the hinges at the jamb nearer the end of the room's
/// side, so the open leaf rests along the wall.
fn swing(
    l: &WallLine,
    lo: i64,
    hi: i64,
    into: usize,
    low: Option<usize>,
    high: Option<usize>,
    spaces: &[&Space],
) -> Option<Swing> {
    let leaf = hi - lo;
    let sweeps = |room: Option<usize>, up: bool| -> bool {
        let Some(r) = room else { return false };
        let (a, b) = if up {
            (l.pos, l.pos + leaf)
        } else {
            (l.pos - leaf, l.pos)
        };
        if l.along_x {
            holds_rect(&spaces[r].contour, lo, a, hi, b)
        } else {
            holds_rect(&spaces[r].contour, a, lo, b, hi)
        }
    };
    let want_high = high == Some(into);
    let up = if sweeps(if want_high { high } else { low }, want_high) {
        want_high
    } else if sweeps(if want_high { low } else { high }, !want_high) {
        !want_high
    } else {
        want_high
    };
    let room = if up { high } else { low }?;
    let side = room_sides(&spaces[room].contour).into_iter().find(|s| {
        s.along_x == l.along_x && s.pos == l.pos && s.inside_high == up && s.lo <= lo && hi <= s.hi
    })?;
    let hinge_lo = lo - side.lo <= side.hi - hi;
    // Looking from `a` to `b`, the high side is on the left of a line along x run
    // upwards, and on the right of a line along y run upwards.
    let left = if l.along_x {
        up == l.a_low
    } else {
        up != l.a_low
    };
    Some(Swing {
        side: if left {
            SwingSide::Left
        } else {
            SwingSide::Right
        },
        hinge: if hinge_lo == l.a_low {
            Jamb::A
        } else {
            Jamb::B
        },
    })
}

/// Numbers the openings and their types from the counters of the model.
fn finish(
    p: &Project,
    mut holes: Vec<Hole>,
    walls: &[&Wall],
    lines: &[Option<WallLine>],
) -> (Placed, Vec<Option<String>>) {
    let o_rules = opening_rules();
    let next = |prefix: &str| p.meta.next_id.get(prefix).copied().unwrap_or(1).max(1);
    // Types: the catalogue in its order, then those made to order by their sizes.
    let mut specs: Vec<Spec> = holes.iter().map(|h| h.spec.clone()).collect();
    specs.sort();
    specs.dedup();
    let otp0 = next("otp");
    let t = plan_texts();
    let mut types = Vec::new();
    let mut id_of: BTreeMap<Spec, OtpId> = BTreeMap::new();
    for (n, spec) in specs.iter().enumerate() {
        let id = OtpId::new(otp0 + n as u64);
        let ty = match spec {
            Spec::Catalogue(i) => {
                let d = &o_rules.types[*i];
                let op = d.operation;
                OpeningType {
                    id: id.clone(),
                    name: d.name(sikkatu_model::lang::current()).to_string(),
                    kind: d.kind,
                    width_mm: Mm(d.width_mm),
                    height_mm: Mm(d.height_mm),
                    sill_mm: Mm(d.sill_mm),
                    material: Some(d.material),
                    operation: Some(op),
                    depth_mm: Some(Mm(sikkatu_model::fill_depth_mm(d.kind, op, d.material))),
                    custom: false,
                    u_w_m2k: None,
                    shgc: None,
                    transfer_cm2: None,
                    mark: None,
                    origin: None,
                }
            }
            Spec::Custom {
                kind,
                width,
                height,
                sill,
                operation,
            } => {
                let k = if *kind == 0 {
                    OpeningKind::Door
                } else {
                    OpeningKind::Window
                };
                let op = op_of_code(*operation);
                let vars = [("w", width.to_string()), ("h", height.to_string())];
                OpeningType {
                    id: id.clone(),
                    name: fill(&t.custom_window, &vars),
                    kind: k,
                    width_mm: Mm(*width),
                    height_mm: Mm(*height),
                    sill_mm: Mm(*sill),
                    material: Some(OpeningMaterial::Aluminium),
                    operation: Some(op),
                    depth_mm: Some(Mm(sikkatu_model::fill_depth_mm(
                        k,
                        op,
                        OpeningMaterial::Aluminium,
                    ))),
                    custom: true,
                    u_w_m2k: None,
                    shgc: None,
                    transfer_cm2: None,
                    mark: None,
                    origin: None,
                }
            }
        };
        id_of.insert(spec.clone(), id);
        types.push(ty);
    }
    holes.sort_by_key(|h| (h.level, walls[h.wall].id.number(), h.lo));
    let opn0 = next("opn");
    let handles: Vec<Option<String>> = holes
        .iter()
        .filter(|h| lines[h.wall].is_some())
        .map(|h| h.handle.clone())
        .collect();
    let openings = holes
        .iter()
        .enumerate()
        .filter_map(|(n, h)| {
            let l = lines[h.wall]?;
            let offset = l.from_a(h.lo).min(l.from_a(h.hi));
            Some(Opening {
                id: OpnId::new(opn0 + n as u64),
                host: walls[h.wall].id.clone(),
                kind: h.kind,
                offset_mm: Mm(offset),
                width_mm: Mm(h.hi - h.lo),
                sill_mm: Mm(h.sill),
                head_mm: Mm(h.head),
                opening_type: id_of[&h.spec].clone(),
                swing: h.swing,
                origin: None,
            })
        })
        .collect();
    (Placed { openings, types }, handles)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn free_stretches_keep_clear_of_columns_and_openings() {
        let l = WallLine {
            along_x: true,
            pos: 0,
            lo: 0,
            hi: 6000,
            a_low: true,
        };
        // A column at 3000 and a door at 1000..1900.
        let f = free_stretches(&l, &[3000], &[(1000, 1900)], 250);
        assert_eq!(f, vec![(250, 750), (2150, 2750), (3250, 5750)]);
        assert_eq!(door_width(RoomKind::Hall, RoomKind::Bathroom), 700);
        assert_eq!(door_width(RoomKind::Hall, RoomKind::Living), 900);
        assert_eq!(door_width(RoomKind::Stair, RoomKind::Terrace), 900);
        assert!(
            door_cost(RoomKind::Hall, RoomKind::Bedroom)
                < door_cost(RoomKind::Bedroom, RoomKind::Bedroom)
        );
        assert_eq!(window_rank(Side::W, 0.0), 3);
        assert_eq!(window_rank(Side::N, 0.0), 1);
    }

    fn room(x0: i64, y0: i64, x1: i64, y1: i64) -> Space {
        Space {
            id: sikkatu_model::SpcId::new(1),
            level: sikkatu_model::LvlId::new(1),
            kind: RoomKind::Bedroom,
            name: String::new(),
            contour: [(x0, y0), (x1, y0), (x1, y1), (x0, y1)]
                .iter()
                .map(|&(x, y)| sikkatu_model::Xy::new(x, y))
                .collect(),
            net_area_m2: sikkatu_model::Real(0.0),
            open_sides: Vec::new(),
            open_sky: None,
            origin: None,
        }
    }

    #[test]
    fn a_door_swings_into_its_room_against_the_near_wall() {
        // A wall along x at y = 3000 from a = (0, 3000) to b = (4000, 3000): a hall below,
        // a bedroom above; a door 800 wide 300 from the corner at x = 0.
        let l = WallLine {
            along_x: true,
            pos: 3000,
            lo: 0,
            hi: 4000,
            a_low: true,
        };
        let hall = room(0, 0, 4000, 3000);
        let bed = room(0, 3000, 4000, 6000);
        let spaces = [&hall, &bed];
        // Into the bedroom (the high side, left of a -> b), hinges at the jamb near x = 0.
        let s = swing(&l, 300, 1100, 1, Some(0), Some(1), &spaces).unwrap();
        assert_eq!((s.side, s.hinge), (SwingSide::Left, Jamb::A));
        // Near the far corner the hinges go to the jamb nearer b.
        let s = swing(&l, 2900, 3700, 1, Some(0), Some(1), &spaces).unwrap();
        assert_eq!((s.side, s.hinge), (SwingSide::Left, Jamb::B));
        // The same wall drawn from b to a: the sides and the jambs trade names.
        let back = WallLine { a_low: false, ..l };
        let s = swing(&back, 300, 1100, 1, Some(0), Some(1), &spaces).unwrap();
        assert_eq!((s.side, s.hinge), (SwingSide::Right, Jamb::B));
        // A room too shallow for the leaf: the door opens the other way.
        let shallow = room(0, 3000, 4000, 3600);
        let spaces = [&hall, &shallow];
        let s = swing(&l, 300, 1100, 1, Some(0), Some(1), &spaces).unwrap();
        assert_eq!(s.side, SwingSide::Right);
    }
}
