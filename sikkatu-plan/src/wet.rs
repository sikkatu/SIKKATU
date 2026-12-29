// SPDX-License-Identifier: AGPL-3.0-or-later
//! Where the waste pipes of a storey go down, and how far its wet rooms are from there (PR
//! 5.7).
//!
//! A house keeps its bathrooms, its toilet, its laundry and its kitchen round one riser, two
//! at the most: the riser stands at the wall between two wet rooms, hidden in it or in a
//! casing beside it, the pipes to it are short and lie under the floor, and none crosses the
//! house below a living room. Upstairs the wet rooms stand over wet rooms, halls and store
//! rooms: no waste pipe runs below the ceiling, in the walls or in the floor of a room one
//! lives in, nor below the ceiling of a kitchen. A riser from upstairs goes on down through
//! every storey below: it stands over a wall of the one under it, so that its casing is in a
//! corner or at a wall and not in the middle of a room. And it goes on up, for the air, through
//! the roof of the house: under the terraces on the wings of a U there is none, and people sit
//! there, so the wet rooms of a wing have their risers in the bar.

use sikkatu_geom::ortho::Rect;
use sikkatu_model::program::plan_rules;
use sikkatu_model::RoomKind;

use crate::weights::Wet;

/// A room of the kind `k` that needs its riser close by: a bathroom, a toilet, a laundry.
/// The pipe of a kitchen sink is thin and may go further.
pub fn heavy(k: RoomKind) -> bool {
    matches!(k, RoomKind::Bathroom | RoomKind::Toilet | RoomKind::Utility)
}

/// A bathroom or a toilet.
pub fn closet(k: RoomKind) -> bool {
    matches!(k, RoomKind::Bathroom | RoomKind::Toilet)
}

/// A room below whose ceiling no waste pipe runs.
pub fn lived_in(k: RoomKind) -> bool {
    matches!(
        k,
        RoomKind::Living
            | RoomKind::Dining
            | RoomKind::Bedroom
            | RoomKind::Kitchen
            | RoomKind::Office
    )
}

/// What a metre of pipe to a room of the kind `k` weighs; none for a dry room.
pub fn weight(w: &Wet, k: RoomKind) -> Option<f64> {
    match k {
        RoomKind::Bathroom | RoomKind::Toilet => Some(w.closet),
        RoomKind::Utility => Some(w.laundry),
        RoomKind::Kitchen => Some(w.kitchen),
        _ => None,
    }
}

/// The risers of a storey and the pipes to them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Drains {
    pub risers: Vec<(i64, i64)>,
    /// Weighted metres from the rooms to the nearest riser, with what a second riser costs.
    pub metres: f64,
}

/// How far a riser at `p` is from a room, along the walls, mm.
pub fn far(p: (i64, i64), r: &Rect) -> i64 {
    (r.x0 - p.0).max(p.0 - r.x1).max(0) + (r.y0 - p.1).max(p.1 - r.y1).max(0)
}

/// What two rectangles have in common, which may be a line or a point.
fn common(a: &Rect, b: &Rect) -> Option<Rect> {
    let c = Rect::new(
        a.x0.max(b.x0),
        a.y0.max(b.y0),
        a.x1.min(b.x1),
        a.y1.min(b.y1),
    );
    (c.x0 <= c.x1 && c.y0 <= c.y1).then_some(c)
}

/// The sides of a room, each a rectangle without breadth.
fn sides(r: &Rect) -> [Rect; 4] {
    [
        Rect::new(r.x0, r.y0, r.x1, r.y0),
        Rect::new(r.x1, r.y0, r.x1, r.y1),
        Rect::new(r.x0, r.y1, r.x1, r.y1),
        Rect::new(r.x0, r.y0, r.x0, r.y1),
    ]
}

/// What is left of the line `l` without the stretches of it in `gaps`, lines along it or
/// places it runs through.
fn less<'a>(l: Rect, gaps: impl Iterator<Item = &'a Rect>) -> Vec<Rect> {
    let long = |l: &Rect| l.x1 > l.x0 || l.y1 > l.y0;
    let through = |g: &&Rect| match (g.is_proper(), l.x0 == l.x1) {
        (false, _) => true,
        (true, true) => g.x0 < l.x0 && l.x0 < g.x1,
        (true, false) => g.y0 < l.y0 && l.y0 < g.y1,
    };
    let mut left = vec![l];
    for gap in gaps.filter(through) {
        let cut = |l: Rect| match common(&l, gap).filter(|g| long(g)) {
            Some(g) => vec![
                Rect::new(l.x0, l.y0, g.x0, g.y0),
                Rect::new(g.x1, g.y1, l.x1, l.y1),
            ],
            None => vec![l],
        };
        left = left.into_iter().flat_map(cut).filter(long).collect();
    }
    left
}

/// The axes of the walls of a storey, each a rectangle without breadth, without the
/// stretches in `gaps`: none between a stair and the room it opens to, none round a terrace.
fn walls(rooms: &[(RoomKind, Rect)], gaps: &[Rect]) -> Vec<Rect> {
    let rules = plan_rules();
    let mut out = Vec::new();
    for (k, r) in rooms.iter().filter(|(k, _)| !rules.is_open(*k)) {
        let open = rooms.iter().filter(|(q, _)| rules.merged(*k, *q));
        let open: Vec<Rect> = open.filter_map(|(_, q)| common(r, q)).collect();
        for side in sides(r) {
            out.append(&mut less(side, open.iter().chain(gaps)));
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// The point of the line `l` nearest to the line `to`, the middle of what they share.
fn nearest(l: &Rect, to: &Rect) -> (i64, i64) {
    let along = |a: (i64, i64), b: (i64, i64)| {
        let (lo, hi) = (a.0.max(b.0), a.1.min(b.1));
        match lo <= hi {
            true => (lo + hi).div_euclid(2),
            false if b.1 < a.0 => a.0,
            false => a.1,
        }
    };
    (
        along((l.x0, l.x1), (to.x0, to.x1)),
        along((l.y0, l.y1), (to.y0, to.y1)),
    )
}

/// The places a riser can stand at: first the middles of the walls two wet rooms share, then
/// the corners of the bathrooms and toilets inside the house, then those in its outside
/// walls, where a pipe may freeze.
fn places(wet: &[(RoomKind, Rect)], all: &[(RoomKind, Rect)]) -> Vec<(u8, (i64, i64))> {
    let mut out: Vec<(u8, (i64, i64))> = Vec::new();
    for (k, (_, a)) in wet.iter().enumerate() {
        for (_, b) in &wet[k + 1..] {
            let (x0, x1) = (a.x0.max(b.x0), a.x1.min(b.x1));
            let (y0, y1) = (a.y0.max(b.y0), a.y1.min(b.y1));
            if (x0 == x1 && y1 > y0) || (y0 == y1 && x1 > x0) {
                out.push((0, ((x0 + x1).div_euclid(2), (y0 + y1).div_euclid(2))));
            }
        }
    }
    for (_, r) in wet.iter().filter(|(k, _)| closet(*k)) {
        for p in [(r.x0, r.y0), (r.x1, r.y0), (r.x0, r.y1), (r.x1, r.y1)] {
            out.push((if inside(p, all) { 1 } else { 2 }, p));
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// Whether there are rooms on every side of the point `p`: it is inside the house.
fn inside(p: (i64, i64), all: &[(RoomKind, Rect)]) -> bool {
    let quarters = [(-1, -1), (1, -1), (1, 1), (-1, 1)];
    quarters.iter().all(|(dx, dy)| {
        let q = (p.0 + dx, p.1 + dy);
        let holds = |r: &Rect| r.x0 <= q.0 && q.0 <= r.x1 && r.y0 <= q.1 && q.1 <= r.y1;
        all.iter().any(|(_, r)| holds(r))
    })
}

/// Whether two rooms have a wall in common.
fn beside(a: &Rect, b: &Rect) -> bool {
    let across = a.x1.min(b.x1) - a.x0.max(b.x0);
    let along = a.y1.min(b.y1) - a.y0.max(b.y0);
    across.min(along) == 0 && across.max(along) > 0
}

/// The only two bathrooms or toilets of a storey share no wall.
pub fn parted(rooms: &[(RoomKind, Rect)]) -> bool {
    let closets = rooms.iter().filter(|(k, _)| closet(*k));
    let closets: Vec<&Rect> = closets.map(|(_, r)| r).collect();
    matches!(closets[..], [a, b] if !beside(a, b))
}

/// How far apart two risers are, along the walls, mm.
fn apart(p: (i64, i64), q: (i64, i64)) -> i64 {
    (p.0 - q.0).abs() + (p.1 - q.1).abs()
}

/// How far the axis of a waste pipe in its casing stays from the jamb of a door or a window
/// along the wall, and how much floor in front of one is free of it, mm.
const CASING_MM: [i64; 2] = [100, 900];

/// A storey a riser goes down through.
struct Floor {
    risers: Vec<(i64, i64)>,
    /// The axes of the walls, without the doors and windows in them.
    walls: Vec<Rect>,
    /// The doors and windows with the floor before them, which no riser stands on.
    gaps: Vec<Rect>,
}

/// The place an opening keeps free of a casing, on both sides of its wall.
fn kept(o: &Rect) -> Rect {
    let [along, out] = CASING_MM;
    let (dx, dy) = match o.x1 > o.x0 {
        true => (along, out),
        false => (out, along),
    };
    Rect::new(o.x0 - dx, o.y0 - dy, o.x1 + dx, o.y1 + dy)
}

/// Whether a riser at `p` stands in one of `gaps`.
fn shut(p: (i64, i64), gaps: &[Rect]) -> bool {
    let within = |r: &Rect| r.x0 < p.0 && p.0 < r.x1 && r.y0 < p.1 && p.1 < r.y1;
    gaps.iter().any(within)
}

/// The way of a riser down through the storeys below.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Way {
    /// It stands in a door or a window.
    shut: bool,
    /// How far from the nearest walls it comes down, mm.
    aside: i64,
    /// It goes to the ground by itself, and not into a riser it meets.
    own: bool,
}

/// A place for a riser in a finished plan, a better one before a worse.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Place {
    way: Way,
    /// How far from it the riser below stands that it goes on into, mm.
    off: i64,
    /// Between two wet rooms, inside the house, in its outside wall ([`places`]).
    class: u8,
    p: (i64, i64),
}

/// The way of a riser at `p` through the storeys `below`, the lowest first, and how far from
/// it the riser stands that it goes on into.
fn way(p: (i64, i64), below: &[Floor]) -> (Way, i64) {
    let mut w = Way {
        shut: false,
        aside: 0,
        own: true,
    };
    for f in below.iter().rev() {
        let near = f.risers.iter().map(|q| apart(p, *q)).min();
        if let Some(mm) = near.filter(|mm| *mm <= SAME_MM) {
            w.own = false;
            return (w, mm);
        }
        w.shut |= shut(p, &f.gaps);
        w.aside += f.walls.iter().map(|l| far(p, l)).min().unwrap_or(0);
    }
    (w, 0)
}

/// The places that go on up through the storey above, whose closed rooms are `over`, and its roof:
/// inside or at the walls of those rooms. Where none of them does, the nearest there to the wet
/// rooms are taken.
fn through(
    at: Vec<(u8, (i64, i64))>,
    wet: &[(RoomKind, Rect)],
    over: Option<&[Rect]>,
) -> Vec<(u8, (i64, i64))> {
    let Some(over) = over.filter(|o| !o.is_empty()) else {
        return at;
    };
    let within = |p: &(i64, i64)| {
        let of = |r: &Rect| r.x0 <= p.0 && p.0 <= r.x1 && r.y0 <= p.1 && p.1 <= r.y1;
        over.iter().any(of)
    };
    let some: Vec<(u8, (i64, i64))> = at.into_iter().filter(|(_, p)| within(p)).collect();
    if !some.is_empty() {
        return some;
    }
    (wet.iter())
        .flat_map(|(_, r)| over.iter().map(move |o| (1u8, nearest(o, r))))
        .collect()
}

/// The best risers for the rooms of a storey: one, or two where that saves more pipe than
/// the second costs. The dry rooms do not count. `over`: the closed rooms of the storey above,
/// where some of it is a terrace ([`through`]).
pub fn drains(w: &Wet, rooms: &[(RoomKind, Rect)], over: Option<&[Rect]>) -> Drains {
    let wet: Vec<(RoomKind, Rect)> = (rooms.iter())
        .filter(|(k, _)| weight(w, *k).is_some())
        .copied()
        .collect();
    let at = through(places(&wet, rooms), &wet, over);
    let at: Vec<((i64, i64), i64)> = at.into_iter().map(|(_, p)| (p, 0)).collect();
    least(w, &wet, &at)
}

/// The same for a storey of a finished plan, whose doors and windows are `gaps`, that stands
/// on the storeys `below`, the lowest first. Its risers may also stand anywhere along the
/// walls of its bathrooms and toilets: over a riser or a wall of the storey below, and in no
/// door or window on the way down. One that comes down in a room costs so much a metre from
/// its walls; of places as good the first is one over a riser, then one inside the house. `over`
/// as of [`drains`].
fn drains_over(
    w: &Wet,
    rooms: &[(RoomKind, Rect)],
    gaps: &[Rect],
    below: &[Floor],
    over: Option<&[Rect]>,
) -> Drains {
    let wet: Vec<(RoomKind, Rect)> = (rooms.iter())
        .filter(|(k, _)| weight(w, *k).is_some())
        .copied()
        .collect();
    let mut at = places(&wet, rooms);
    let to: Vec<Rect> = (below.last().iter())
        .flat_map(|f| {
            let risers = f.risers.iter().map(|q| Rect::new(q.0, q.1, q.0, q.1));
            risers.chain(f.walls.iter().copied())
        })
        .collect();
    for (_, r) in wet.iter().filter(|(k, _)| closet(*k)) {
        for l in sides(r).into_iter().flat_map(|l| less(l, gaps.iter())) {
            at.extend(to.iter().map(|t| {
                let p = nearest(&l, t);
                (if inside(p, rooms) { 1 } else { 2 }, p)
            }));
        }
    }
    let at = through(at, &wet, over);
    let mut at: Vec<Place> = (at.into_iter())
        .map(|(class, p)| {
            let (mut way, off) = way(p, below);
            way.shut |= shut(p, gaps);
            Place { way, off, class, p }
        })
        .collect();
    at.sort_unstable();
    at.dedup();
    // Where every place is in a door the least of evils stays.
    let open = at.iter().filter(|x| !x.way.shut).count();
    if open > 0 {
        at.truncate(open);
    }
    let at: Vec<((i64, i64), i64)> = at.iter().map(|x| (x.p, x.way.aside)).collect();
    least(w, &wet, &at)
}

/// The best risers for the wet rooms `wet` of the places `at`, each with how far from a wall
/// it comes down: of places as good the first.
fn least(w: &Wet, wet: &[(RoomKind, Rect)], at: &[((i64, i64), i64)]) -> Drains {
    if at.is_empty() || wet.len() < 2 {
        return Drains {
            risers: at.first().map(|x| x.0).into_iter().collect(),
            metres: 0.0,
        };
    }
    let aside: Vec<f64> = (at.iter())
        .map(|(_, mm)| w.aside * *mm as f64 / 1000.0)
        .collect();
    let at: Vec<(i64, i64)> = at.iter().map(|x| x.0).collect();
    let to: Vec<Vec<f64>> = at
        .iter()
        .map(|&p| {
            wet.iter()
                .map(|(k, r)| weight(w, *k).unwrap_or(0.0) * far(p, r) as f64 / 1000.0)
                .collect()
        })
        .collect();
    // Two of them stand back to back in every house that can have it so; of three one is
    // often by the bedrooms.
    let closets = wet.iter().filter(|(k, _)| closet(*k)).count();
    let split = if parted(wet) { w.split_metres } else { 0.0 };
    let mut best = Drains {
        risers: Vec::new(),
        metres: f64::INFINITY,
    };
    for ((p, row), aside) in at.iter().zip(&to).zip(&aside) {
        let m: f64 = split + row.iter().sum::<f64>() + aside;
        if m < best.metres {
            best = Drains {
                risers: vec![*p],
                metres: m,
            };
        }
    }
    let many = usize::from(closets > 2);
    let (second, between) = (w.second_metres[many], w.between[many]);
    if best.metres - split <= second {
        return best;
    }
    for (i, (p, a)) in at.iter().zip(&to).enumerate() {
        for (j, (q, b)) in at.iter().zip(&to).enumerate().skip(i + 1) {
            let gap = apart(*p, *q) as f64 / 1000.0;
            let nearest: f64 = a.iter().zip(b).map(|(x, y)| x.min(*y)).sum();
            let m = split + second + between * gap + nearest + aside[i] + aside[j];
            if m < best.metres {
                best = Drains {
                    risers: vec![*p, *q],
                    metres: m,
                };
            }
        }
    }
    best
}

/// The metres of pipe of a storey with what stands `below` it: its risers go on into a wet
/// room below, and a wet room over a room one lives in counts `over_metres` more. `over` as of
/// [`drains`].
pub fn metres(
    w: &Wet,
    rooms: &[(RoomKind, Rect)],
    below: Option<&[(RoomKind, Rect)]>,
    over: Option<&[Rect]>,
) -> f64 {
    let d = drains(w, rooms, over);
    let Some(below) = below else { return d.metres };
    let mut out = d.metres;
    for p in &d.risers {
        let near = below
            .iter()
            .filter(|(k, _)| heavy(*k))
            .map(|(_, r)| far(*p, r))
            .min();
        out += near.map_or(w.over_metres, |m| m as f64 / 1000.0);
    }
    for (k, r) in rooms.iter().filter(|(k, _)| heavy(*k)) {
        let over: i128 = below
            .iter()
            .filter(|(k, _)| lived_in(*k))
            .map(|(_, q)| q.overlap(r))
            .sum();
        out += w.over_metres * weight(w, *k).unwrap_or(0.0) * over as f64 / r.area() as f64;
    }
    out
}

/// A storey of a finished plan: its rooms with their numbers in the program, and its doors
/// and windows, each a line from one jamb to the other along the axis of the wall.
#[derive(Clone, Debug, Default)]
pub struct Storey {
    pub rooms: Vec<(usize, RoomKind, Rect)>,
    pub openings: Vec<Rect>,
}

/// What the user is told of the pipes of a house.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Told {
    /// How many risers it has: one that stands over one below it is the same.
    pub risers: usize,
    /// The wet room farthest from the risers of its storey and how far it is, mm.
    pub farthest: Option<(usize, i64)>,
    /// The bathrooms, toilets and laundries upstairs that stand for the most part over a room
    /// one lives in, each with that room.
    pub over: Vec<(usize, usize)>,
    /// The risers of every storey, those that come down from above too.
    pub at: Vec<Vec<(i64, i64)>>,
}

/// A riser goes on into the one of the storey below that is no farther than this.
const SAME_MM: i64 = 1000;

/// The risers of the storeys, the lowest first: those that come down from above, and those
/// the wet rooms of the storey want besides.
fn risers(w: &Wet, storeys: &[Storey]) -> Vec<Vec<(i64, i64)>> {
    let mut floors: Vec<Floor> = Vec::new();
    for (l, s) in storeys.iter().enumerate() {
        let rooms: Vec<(RoomKind, Rect)> = s.rooms.iter().map(|&(_, k, r)| (k, r)).collect();
        let gaps: Vec<Rect> = s.openings.iter().map(kept).collect();
        let over = storeys.get(l + 1).and_then(roofed);
        floors.push(Floor {
            risers: drains_over(w, &rooms, &gaps, &floors, over.as_deref()).risers,
            walls: walls(&rooms, &gaps),
            gaps,
        });
    }
    let mut at: Vec<Vec<(i64, i64)>> = floors.into_iter().map(|f| f.risers).collect();
    let mut above: Vec<(i64, i64)> = Vec::new();
    for (v, s) in at.iter_mut().zip(storeys).rev() {
        let one = |p: &(i64, i64), q: &(i64, i64)| apart(*p, *q) <= SAME_MM;
        // Those that go on from above, in its own risers or beside them.
        let (go_on, by_itself): (Vec<_>, Vec<_>) =
            v.iter().partition(|q| above.iter().any(|p| one(p, q)));
        let through = above.iter().filter(|p| !go_on.iter().any(|q| one(p, q)));
        let mut all: Vec<(i64, i64)> = go_on.iter().chain(through).copied().collect();
        // A room near one of them needs no other.
        let closets = s.rooms.iter().filter(|x| closet(x.1)).count();
        let costs = w.second_metres[usize::from(closets > 2)];
        let metres = |risers: &[(i64, i64)]| -> f64 {
            let to = |r: &Rect| risers.iter().map(|&p| far(p, r)).min();
            let of = |x: &(usize, RoomKind, Rect)| Some(weight(w, x.1)? * to(&x.2)? as f64);
            s.rooms.iter().filter_map(of).sum::<f64>() / 1000.0
        };
        for q in by_itself {
            let more = [&all[..], &[q]].concat();
            if all.is_empty() || metres(&all) > metres(&more) + costs {
                all = more;
            }
        }
        above.clone_from(&all);
        *v = all;
    }
    at
}

/// The closed rooms of a storey some of which is a terrace.
fn roofed(s: &Storey) -> Option<Vec<Rect>> {
    let rules = plan_rules();
    let open = |x: &&(usize, RoomKind, Rect)| rules.is_open(x.1);
    let any = s.rooms.iter().any(|x| open(&x));
    any.then(|| s.rooms.iter().filter(|x| !open(x)).map(|x| x.2).collect())
}

/// What there is to tell of the pipes of the storeys, the lowest first.
pub fn told(w: &Wet, storeys: &[Storey]) -> Told {
    let at = risers(w, storeys);
    let mut out = Told {
        risers: at.first().map_or(0, Vec::len),
        ..Told::default()
    };
    for (l, s) in storeys.iter().enumerate() {
        for &(i, k, r) in s.rooms.iter().filter(|x| weight(w, x.1).is_some()) {
            let Some(mm) = at[l].iter().map(|&p| far(p, &r)).min() else {
                continue;
            };
            if out.farthest.is_none_or(|(_, m)| mm > m) {
                out.farthest = Some((i, mm));
            }
            if l == 0 || !heavy(k) {
                continue;
            }
            let below = storeys[l - 1].rooms.iter().filter(|x| lived_in(x.1));
            let most = below
                .map(|(j, _, q)| (q.overlap(&r), *j))
                .max_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)));
            if let Some((_, j)) = most.filter(|(a, _)| 2 * a > r.area()) {
                out.over.push((i, j));
            }
        }
    }
    out.at = at;
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wet() -> &'static Wet {
        &crate::weights::base().wet
    }

    fn room(k: RoomKind, x0: i64, y0: i64, x1: i64, y1: i64) -> (RoomKind, Rect) {
        (k, Rect::new(x0, y0, x1, y1))
    }

    fn storey(v: &[(RoomKind, Rect)]) -> Storey {
        Storey {
            rooms: v.iter().enumerate().map(|(i, &(k, r))| (i, k, r)).collect(),
            openings: Vec::new(),
        }
    }

    #[test]
    fn rooms_back_to_back_share_a_riser() {
        let rooms = [
            room(RoomKind::Bathroom, 0, 0, 2100, 2400),
            room(RoomKind::Toilet, 2100, 0, 3000, 2400),
            room(RoomKind::Bedroom, 3000, 0, 7000, 4000),
        ];
        let d = drains(wet(), &rooms, None);
        assert_eq!(d.risers, [(2100, 1200)]);
        assert_eq!(d.metres, 0.0);
        assert!(!parted(&rooms));
    }

    /// A bathroom in the wing of a U has its riser in the bar: over the wing there is a terrace
    /// (PR 5.7).
    #[test]
    fn no_riser_comes_out_on_a_terrace() {
        let ground = storey(&[
            room(RoomKind::Bathroom, 1500, 0, 3600, 2400),
            room(RoomKind::Bedroom, 3600, 0, 5000, 2400),
            room(RoomKind::Living, 0, 5000, 5000, 11_000),
        ]);
        let up = |k: RoomKind| {
            storey(&[
                room(k, 0, 0, 5000, 5000),
                room(RoomKind::Bedroom, 0, 5000, 5000, 11_000),
            ])
        };
        let t = told(wet(), &[ground.clone(), up(RoomKind::Terrace)]);
        // At the wall of the bar that is the nearest to it, 2.6 m away.
        assert_eq!(t.at[0], [(2550, 5000)]);
        assert_eq!(t.farthest, Some((0, 2600)));
        // Under a room it stands where it stood.
        let t = told(wet(), &[ground, up(RoomKind::Office)]);
        assert_eq!(t.farthest, Some((0, 0)));
    }

    #[test]
    fn a_toilet_at_the_other_end_of_the_house_is_far() {
        // Two closets keep to one riser unless they are twelve metres apart.
        let near = [
            room(RoomKind::Bathroom, 0, 0, 2100, 2400),
            room(RoomKind::Toilet, 5000, 0, 5900, 2400),
        ];
        let d = drains(wet(), &near, None);
        assert_eq!((d.risers.len(), d.metres), (1, 2.9 + 3.0));
        assert!(parted(&near));
        let far_off = [
            room(RoomKind::Bathroom, 0, 0, 2100, 2400),
            room(RoomKind::Toilet, 30_000, 0, 30_900, 2400),
        ];
        let d = drains(wet(), &far_off, None);
        assert_eq!(d.risers.len(), 2);
        assert!(d.metres > 15.0);
    }

    #[test]
    fn three_bathrooms_may_have_two_risers() {
        let rooms = [
            room(RoomKind::Bathroom, 0, 0, 2100, 2400),
            room(RoomKind::Bathroom, 2100, 0, 4200, 2400),
            room(RoomKind::Bathroom, 12_000, 0, 14_100, 2400),
        ];
        let d = drains(wet(), &rooms, None);
        assert_eq!(d.risers.len(), 2);
        assert!(d.metres < 6.0, "{}", d.metres);
        assert!(!parted(&rooms));
    }

    #[test]
    fn the_pipes_are_told() {
        let ground = storey(&[
            room(RoomKind::Bathroom, 0, 0, 2100, 2400),
            room(RoomKind::Kitchen, 5000, 0, 8000, 4000),
            room(RoomKind::Living, 2100, 4000, 8000, 9000),
        ]);
        let up = |x: i64, y: i64| Storey {
            rooms: vec![(3, RoomKind::Bathroom, Rect::new(x, y, x + 2100, y + 2400))],
            openings: Vec::new(),
        };
        let t = told(wet(), &[ground.clone(), up(0, 0)]);
        assert_eq!((t.risers, t.farthest), (1, Some((1, 2900))));
        assert!(t.over.is_empty());
        // The bathroom below is near enough to the riser from the one upstairs, then too far.
        let t = told(wet(), &[ground.clone(), up(3000, 5000)]);
        assert_eq!((t.risers, t.over), (1, vec![(3, 2)]));
        assert_eq!(told(wet(), &[ground, up(12_000, 5000)]).risers, 2);
        assert_eq!(told(wet(), &[Storey::default()]).risers, 0);
    }

    /// Two bathrooms back to back over a living room and a study.
    fn two_storeys() -> [Storey; 2] {
        let below = storey(&[
            room(RoomKind::Living, 0, 0, 6000, 5000),
            room(RoomKind::Office, 0, 5000, 6000, 9000),
            room(RoomKind::Hall, 6000, 0, 8000, 9000),
        ]);
        let up = storey(&[
            room(RoomKind::Bathroom, 1000, 2500, 3000, 5500),
            room(RoomKind::Bathroom, 3000, 2500, 5000, 5500),
            room(RoomKind::Bedroom, 0, 5500, 8000, 9000),
            room(RoomKind::Hall, 0, 0, 8000, 2500),
            room(RoomKind::Storage, 0, 2500, 1000, 5500),
            room(RoomKind::Storage, 5000, 2500, 8000, 5500),
        ]);
        [below, up]
    }

    #[test]
    fn a_riser_from_upstairs_comes_down_at_a_wall() {
        // The middle of the wall between the bathrooms is a metre from the partition below:
        // their riser is where the two cross.
        let [below, up] = two_storeys();
        let bare: Vec<(RoomKind, Rect)> = up.rooms.iter().map(|x| (x.1, x.2)).collect();
        assert_eq!(drains(wet(), &bare, None).risers, [(3000, 4000)]);
        let at = risers(wet(), &[below.clone(), up.clone()]);
        assert_eq!(at, [vec![(3000, 5000)], vec![(3000, 5000)]]);
        // Over a riser it goes on into it, and one that goes through is told where it does.
        let toilet = storey(&[
            room(RoomKind::Toilet, 2500, 3500, 3500, 5000),
            room(RoomKind::Living, 0, 5000, 8000, 9000),
            room(RoomKind::Hall, 0, 0, 8000, 3500),
        ]);
        let at = risers(wet(), &[toilet.clone(), up.clone()]);
        assert_eq!((at[0].len(), at[1].len()), (1, 1));
        assert!(apart(at[0][0], at[1][0]) <= SAME_MM, "{at:?}");
        let at = risers(wet(), &[toilet, below, up]);
        assert_eq!(at[1], at[2]);
        assert!(at.iter().all(|v| v.len() == 1), "{at:?}");
    }

    #[test]
    fn no_riser_stands_in_a_door() {
        // A door below where the walls cross: the riser is beside it, over the same wall, or
        // at another.
        let [mut below, mut up] = two_storeys();
        below.openings = vec![Rect::new(2600, 5000, 3500, 5000)];
        let shut_out = |at: &[Vec<(i64, i64)>], s: &[&Storey]| {
            for (v, s) in at.iter().zip(s) {
                let gaps: Vec<Rect> = s.openings.iter().map(kept).collect();
                assert!(v.iter().all(|p| !shut(*p, &gaps)), "{at:?}");
            }
        };
        let at = risers(wet(), &[below.clone(), up.clone()]);
        assert_eq!(at[0], at[1]);
        shut_out(&at, &[&below, &up]);
        let on = walls(&[(RoomKind::Living, below.rooms[0].2)], &[]);
        assert!(on.iter().any(|l| far(at[0][0], l) == 0), "{at:?}");
        // Nor in one of its own storey.
        up.openings = vec![Rect::new(3000, 3500, 3000, 4400)];
        let at = risers(wet(), std::slice::from_ref(&up));
        shut_out(&at, &[&up]);
        assert_eq!(at[0].len(), 1);
    }

    #[test]
    fn between_a_stair_and_the_hall_it_opens_to_there_is_no_wall() {
        let open = [
            room(RoomKind::Hall, 0, 0, 3000, 9000),
            room(RoomKind::Stair, 3000, 0, 8000, 5000),
            room(RoomKind::Storage, 3000, 5000, 8000, 9000),
        ];
        let between = |l: &&Rect| l.x0 == 3000 && l.x1 == 3000;
        let lines = walls(&open, &[]);
        let at: Vec<&Rect> = lines.iter().filter(between).collect();
        assert_eq!(at, [&Rect::new(3000, 5000, 3000, 9000)]);
        // A door in the rest of it leaves two stretches, and a terrace has no walls.
        let lines = walls(&open, &[kept(&Rect::new(3000, 6000, 3000, 6900))]);
        let at: Vec<&Rect> = lines.iter().filter(between).collect();
        let [low, high] = [(5000, 5900), (7000, 9000)];
        let two = [low, high].map(|(a, b)| Rect::new(3000, a, 3000, b));
        assert_eq!(at, [&two[0], &two[1]]);
        assert!(walls(&[room(RoomKind::Terrace, 0, 0, 4000, 3000)], &[]).is_empty());
    }

    #[test]
    fn upstairs_a_bathroom_stands_over_a_hall_and_not_over_a_living_room() {
        let up = [room(RoomKind::Bathroom, 0, 0, 2100, 2400)];
        let over = |k| {
            let below = [
                room(k, 0, 0, 6000, 4000),
                room(RoomKind::Toilet, 0, 4000, 900, 6000),
            ];
            metres(wet(), &up, Some(&below), None)
        };
        assert_eq!(over(RoomKind::Hall), over(RoomKind::Storage));
        assert_eq!(over(RoomKind::Living), over(RoomKind::Hall) + 3.0);
        assert_eq!(over(RoomKind::Kitchen), over(RoomKind::Living));
    }
}
