// SPDX-License-Identifier: AGPL-3.0-or-later
//! What follows in a plan when its walls are made of other layers (PR 4.9). The axes of the
//! walls stay and their faces move: outside by all that covers the core now, inside by what the
//! core is thinner or thicker. So
//!
//! - the house may stand too near to the boundary: all of it is moved, by the least that puts it
//!   back inside its setbacks;
//! - a stair goes back against the walls it stood at;
//! - its rooms are measured again, and where one has grown so much that its windows are too small
//!   for its floor, they are made wider;
//! - the drains of its terraces on a roof go after their parapets and keep away from the windows
//!   below (PR 5.7);
//! - its roof is made again over it, as far past the new face as it would be past the old one;
//!   where a person has drawn several roofs they stay as they are.

use sikkatu_geom::ortho::Rect;
use sikkatu_model::catalog::opening_rules;
use sikkatu_model::facade::outside_mm;
use sikkatu_model::frame::{frame_rules, light_frame};
use sikkatu_model::program::plan_rules;
use sikkatu_model::{
    GridDir, Level, Load, LvlId, Mm, OpeningKind, OpeningType, OpnId, OtpId, Project, Space, SpcId,
    StrId, Xy,
};
use sikkatu_verify::layout::{wall_line, WallLine};
use sikkatu_verify::plan::{daylight_mm2, fill, needs_daylight, plan_texts, windows_of};

use crate::edit::{refresh, roof_over, take};
use crate::footprint::{buildable, inside};
use crate::openings::free_stretches;
use crate::stairs::{bbox, inner_box};

/// What was done to a plan besides its walls.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rewalled {
    /// How far the house was moved along X and along Y, mm.
    pub moved_mm: Option<[i64; 2]>,
    /// The windows made wider.
    pub wider: Vec<Wider>,
    /// The stairs that were moved to stand against the walls again, and those the walls leave too
    /// little room for.
    pub stairs: Vec<StrId>,
    pub tight: Vec<StrId>,
}

/// A window made wider, in which room, and how wide it was and is, mm.
#[derive(Clone, Debug, PartialEq)]
pub struct Wider {
    pub id: OpnId,
    pub room: SpcId,
    pub was: i64,
    pub now: i64,
}

/// Brings the plan of `p` in line with its walls, which are other than those of `before`.
pub fn rewalled(p: &mut Project, before: &Project) -> Rewalled {
    let mut done = Rewalled::default();
    if outside_mm(p) != outside_mm(before) {
        done.moved_mm = place(p, before);
        if let Some([dx, dy]) = done.moved_mm {
            shift(p, dx, dy);
        }
        if p.arch.roofs.len() == 1 {
            roof_over(p);
        }
    }
    p.normalize();
    let levels: Vec<LvlId> = p.levels.iter().map(|l| l.id.clone()).collect();
    for level in &levels {
        refresh(p, level);
    }
    (done.stairs, done.tight) = against_walls(p, before, done.moved_mm.unwrap_or_default());
    done.wider = more_light(p, before);
    crate::terrace::drain(p);
    p.number_openings();
    done
}

/// By how much a side of a stair from `a` to `b` moves that stood between two faces of walls, `was`,
/// now that they are `now`: it stays where it is while it is at one of them or has never been,
/// and goes after the one it was at. None when there is too little room for it.
fn again([a, b]: [i64; 2], was: [i64; 2], now: [i64; 2]) -> Option<i64> {
    let (least, most) = (now[0] - a, now[1] - b);
    if least > most {
        return None;
    }
    let by = match (a == was[0], b == was[1]) {
        _ if least == 0 || most == 0 => 0,
        (true, _) => least,
        (false, true) => most,
        (false, false) => 0,
    };
    Some(by.clamp(least, most))
}

/// Puts the stairs of a house that went `dx`, `dy` aside back against the walls round them: those
/// that were moved, and those that have too little room now.
fn against_walls(
    p: &mut Project,
    before: &Project,
    [dx, dy]: [i64; 2],
) -> (Vec<StrId>, Vec<StrId>) {
    let (mut moved, mut tight) = (Vec::new(), Vec::new());
    for s in &before.arch.stairs {
        let (min, max) = (s.rect.min, s.rect.max);
        let body = Rect::new(min.0 .0, min.1 .0, max.0 .0, max.1 .0);
        let rooms = before
            .arch
            .spaces
            .iter()
            .filter(|q| q.level == s.from)
            .map(bbox);
        let round = rooms.filter(|r| r.overlap(&body) == body.area());
        let Some(room) = round.min_by_key(Rect::area) else {
            continue;
        };
        let of = |p: &Project| -> Vec<Level> {
            let on = p.levels.iter().filter(|l| l.id == s.from || l.id == s.to);
            on.cloned().collect()
        };
        let faces = |p: &Project, by: [i64; 2]| -> [[i64; 2]; 2] {
            let r = Rect::new(
                room.x0 + by[0],
                room.y0 + by[1],
                room.x1 + by[0],
                room.y1 + by[1],
            );
            let levels = of(p);
            let b = inner_box(p, &r, &levels.iter().collect::<Vec<&Level>>()).0;
            [[b.x0 - by[0], b.x1 - by[0]], [b.y0 - by[1], b.y1 - by[1]]]
        };
        let (was, now) = (faces(before, [0, 0]), faces(p, [dx, dy]));
        let x = again([body.x0, body.x1], was[0], now[0]);
        let y = again([body.y0, body.y1], was[1], now[1]);
        let Some((x, y)) = x.zip(y) else {
            tight.push(s.id.clone());
            continue;
        };
        let here = p.arch.stairs.iter_mut().find(|q| q.id == s.id);
        if let Some(q) = here.filter(|_| (x, y) != (0, 0)) {
            for v in [&mut q.rect.min, &mut q.rect.max] {
                v.0 .0 += x;
                v.1 .0 += y;
            }
            moved.push(s.id.clone());
        }
    }
    (moved, tight)
}

/// The rooms with the walls round them, as the check of the plan takes them.
fn blocks(p: &Project) -> Vec<Rect> {
    let h = outside_mm(p);
    let of = |s: &Space| {
        let xs = s.contour.iter().map(|v| v.0 .0);
        let ys = s.contour.iter().map(|v| v.1 .0);
        let (x0, x1) = (xs.clone().min()?, xs.max()?);
        let (y0, y1) = (ys.clone().min()?, ys.max()?);
        Some(Rect::new(x0, y0, x1, y1).grow(h))
    };
    p.arch.spaces.iter().filter_map(of).collect()
}

/// By how much to move the house for it to be inside its setbacks again: the least there is, on
/// the lattice. None where it is inside, was not before either or does not fit; nor where pipes
/// and ducts are laid in it, for they go on into the plot.
fn place(p: &Project, before: &Project) -> Option<[i64; 2]> {
    let region = buildable(p)?;
    let fits = |all: &[Rect], dx: i64, dy: i64| {
        let at = |r: &Rect| Rect::new(r.x0 + dx, r.y0 + dy, r.x1 + dx, r.y1 + dy);
        all.iter().all(|r| inside(&region, &at(r)))
    };
    let now = blocks(p);
    if fits(&now, 0, 0) || !fits(&blocks(before), 0, 0) || p.mep.element_count() > 0 {
        return None;
    }
    let step = plan_rules().lattice_mm.max(1);
    let grown = (outside_mm(p) - outside_mm(before)).max(0);
    // Twice as far as the wall has grown: a side of the plot may be aslant.
    let most = 2 * ((grown + step - 1) / step);
    let mut ways: Vec<[i64; 2]> = Vec::new();
    for i in -most..=most {
        ways.extend((-most..=most).map(|j| [i * step, j * step]));
    }
    ways.sort_by_key(|&[x, y]| (x.abs() + y.abs(), x.abs().max(y.abs()), y, x));
    ways.into_iter().find(|&[dx, dy]| fits(&now, dx, dy))
}

/// Moves the house with its frame and all that is reckoned on it; the plot stays.
fn shift(p: &mut Project, dx: i64, dy: i64) {
    let go = |q: &mut Xy| {
        q.0 .0 += dx;
        q.1 .0 += dy;
    };
    for g in &mut p.grid {
        let (across, along) = match g.dir {
            GridDir::X => (dx, dy),
            GridDir::Y => (dy, dx),
        };
        g.pos_mm.0 += across;
        g.from_mm.0 += along;
        g.to_mm.0 += along;
    }
    let a = &mut p.arch;
    for s in &mut a.spaces {
        s.contour.iter_mut().for_each(go);
        let drains = s.open_sky.iter_mut().flat_map(|k| &mut k.drains);
        drains.for_each(|d| go(&mut d.at));
    }
    for w in &mut a.walls {
        go(&mut w.a);
        go(&mut w.b);
    }
    for s in &mut a.stairs {
        go(&mut s.rect.min);
        go(&mut s.rect.max);
    }
    let planes = a.roofs.iter_mut().flat_map(|r| &mut r.planes);
    for q in planes.flat_map(|s| &mut s.points) {
        q.0 .0 += dx;
        q.1 .0 += dy;
    }
    let s = &mut p.structure;
    s.slabs.iter_mut().flat_map(|s| &mut s.contour).for_each(go);
    let contours = s.footings.iter_mut().filter_map(|f| f.contour.as_mut());
    contours.flatten().for_each(go);
    for q in &mut s.piles {
        q.x_mm.0 += dx;
        q.y_mm.0 += dy;
    }
    for l in p.loads.cases.iter_mut().flat_map(|c| &mut c.loads) {
        match l {
            Load::Area { contour, holes, .. } => {
                contour
                    .iter_mut()
                    .chain(holes.iter_mut().flatten())
                    .for_each(go);
            }
            Load::Line { a, b, .. } => {
                go(a);
                go(b);
            }
            Load::Point { at, .. } => go(at),
            Load::Height { .. } => {}
        }
    }
    let things = p.design_settings.things.iter_mut().flatten();
    things.filter_map(|t| t.at.as_mut()).for_each(go);
}

/// Makes the windows wider in the rooms that had enough daylight in `before` and have too little
/// now, each about its middle and as far as the columns and the other openings let it.
fn more_light(p: &mut Project, before: &Project) -> Vec<Wider> {
    let rules = opening_rules();
    let short = |p: &Project, id: &SpcId| {
        let s = p.arch.spaces.iter().find(|s| &s.id == id);
        s.is_some_and(|s| {
            let need = rules.daylight_ratio * s.net_area_m2.0 * 1e6;
            needs_daylight(p, s) && (daylight_mm2(p, s) as f64) < need
        })
    };
    let ids: Vec<SpcId> = p.arch.spaces.iter().map(|s| s.id.clone()).collect();
    let mut done: Vec<Wider> = Vec::new();
    for id in ids.iter().filter(|id| !short(before, id)) {
        while short(p, id) {
            let Some((which, lo, hi)) = wider(p, id, rules.custom_step_mm) else {
                break;
            };
            let was = resize(p, &which, lo, hi);
            match done.iter_mut().find(|d| d.id == which) {
                Some(d) => d.now = hi - lo,
                None => done.push(Wider {
                    id: which,
                    room: id.clone(),
                    was,
                    now: hi - lo,
                }),
            }
        }
    }
    done
}

/// The window of room `id` with the most free wall beside it, and its place when it is `step`
/// wider; none when no window of the room has so much.
fn wider(p: &Project, id: &SpcId, step: i64) -> Option<(OpnId, i64, i64)> {
    let clear = opening_rules().node_clear_mm;
    let s = p.arch.spaces.iter().find(|s| &s.id == id)?;
    let frame = light_frame(&p.levels, &p.grid, &p.arch, &frame_rules());
    let at = |id: &sikkatu_model::GrdId| p.grid.iter().find(|g| &g.id == id).map(|g| g.pos_mm.0);
    let made = p.structure.columns.iter();
    let made = made.filter_map(|c| Some((at(&c.node.x)?, at(&c.node.y)?)));
    let columns: Vec<(i64, i64)> = frame.columns.iter().copied().chain(made).collect();
    let on = |l: &WallLine| -> Vec<i64> {
        let of = |&(x, y): &(i64, i64)| {
            let (t, q) = if l.along_x { (x, y) } else { (y, x) };
            (q == l.pos).then_some(t)
        };
        columns.iter().filter_map(of).collect()
    };
    let windows = windows_of(p, s).into_iter();
    let windows = windows.filter(|(o, ..)| o.kind == OpeningKind::Window);
    let best = windows.filter_map(|(o, w, l, side)| {
        let others = p.arch.openings.iter();
        let others = others.filter(|x| x.host == w.id && x.id != o.id);
        let taken: Vec<(i64, i64)> = others.map(|x| l.span_of(x)).collect();
        let (lo, hi) = l.span_of(o);
        let free = free_stretches(&l, &on(&l), &taken, clear);
        // It stays in its room.
        let free = free
            .into_iter()
            .map(|(a, b)| (a.max(side.lo + clear), b.min(side.hi - clear)));
        let (a, b) = free.into_iter().find(|&(a, b)| a <= lo && hi <= b)?;
        let spare = (b - a) - (hi - lo);
        (spare >= step).then(|| {
            let wide = hi - lo + step;
            let from = (lo - step / 2).clamp(a, b - wide);
            (spare, o.id.clone(), from, from + wide)
        })
    });
    let best = best.max_by(|x, y| x.0.cmp(&y.0).then(y.1.number().cmp(&x.1.number())));
    best.map(|(_, id, lo, hi)| (id, lo, hi))
}

/// Puts the opening `id` from `lo` to `hi` along the line of its wall, with a type as wide; how
/// wide it was.
fn resize(p: &mut Project, id: &OpnId, lo: i64, hi: i64) -> i64 {
    let Some(i) = p.arch.openings.iter().position(|o| &o.id == id) else {
        return 0;
    };
    let o = &p.arch.openings[i];
    let was = o.width_mm.0;
    let line = p
        .arch
        .walls
        .iter()
        .find(|w| w.id == o.host)
        .and_then(wall_line);
    let Some(line) = line else { return was };
    let offset = line.from_a(lo).min(line.from_a(hi));
    let old = o.opening_type.clone();
    let ty = p.lib.opening_types.iter().find(|t| t.id == old).cloned();
    let o = &mut p.arch.openings[i];
    (o.offset_mm, o.width_mm) = (Mm(offset), Mm(hi - lo));
    if let Some(ty) = ty {
        let id = type_as_wide(p, &ty, hi - lo);
        p.arch.openings[i].opening_type = id;
        let used = p.arch.openings.iter().any(|o| o.opening_type == old);
        if ty.custom && !used {
            p.lib.opening_types.retain(|t| t.id != old);
        }
    }
    was
}

/// The type of the model that is `like` but `mm` wide, made when there is none.
fn type_as_wide(p: &mut Project, like: &OpeningType, mm: i64) -> OtpId {
    let vars = [("w", mm.to_string()), ("h", like.height_mm.0.to_string())];
    let mut t = OpeningType {
        width_mm: Mm(mm),
        custom: true,
        name: fill(&plan_texts().custom_window, &vars),
        mark: None,
        ..like.clone()
    };
    let same = |x: &&OpeningType| {
        **x == OpeningType {
            id: x.id.clone(),
            mark: x.mark,
            origin: x.origin.clone(),
            ..t.clone()
        }
    };
    if let Some(x) = p.lib.opening_types.iter().find(same) {
        return x.id.clone();
    }
    t.id = OtpId::new(take(p, "otp"));
    let id = t.id.clone();
    p.lib.opening_types.push(t);
    id
}

#[cfg(test)]
mod tests {
    use super::*;
    use sikkatu_model::walls::{lay, made, CoreSaid, Facing, FacingSaid, WallsSaid};
    use sikkatu_model::{Code, Masonry, Origin, Source};
    use sikkatu_verify::plan_issues;

    fn house() -> Project {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../tests/fixtures/house-a/project.json"
        );
        sikkatu_model::from_json_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    /// The walls of `p` made of panels 100 mm thick with a facing of bricks.
    fn faced(p: &Project) -> Project {
        let mut q = p.clone();
        q.design_settings.wall_layers = Some(WallsSaid {
            outer: Some(CoreSaid {
                of: Masonry::RcPanel,
                thickness_mm: Some(Mm(100)),
            }),
            inner: None,
            insulation: None,
            gap_mm: None,
            facing: Some(FacingSaid {
                of: Facing::Brick,
                thickness_mm: None,
                kg_m2: None,
                frame: None,
            }),
            source: Source::Assumption {
                reason: "test".into(),
            },
        });
        let m = made(&q);
        lay(&mut q, &m, &Origin::new(1, "walls.set"));
        q
    }

    fn codes(p: &Project) -> Vec<Code> {
        plan_issues(p).0.iter().map(|i| i.code).collect()
    }

    /// The house stands at its southern setback; its face goes 210 mm farther out (100 mm of the
    /// panel, 50 more to the columns, 40 of air and 120 of brick from the axis), and all of it is
    /// moved by 300 mm to the north. Where it has no room there, it stays, and the check says so.
    #[test]
    fn a_house_goes_back_inside_its_setbacks() {
        let mut p = house();
        p.site.setbacks.as_mut().unwrap().value[0] = Mm(3900);
        let had = codes(&p);
        assert!(!had.contains(&Code::PlanOutsideBuildable));
        let mut q = faced(&p);
        assert_eq!((outside_mm(&p), outside_mm(&q)), (100, 310));
        assert!(codes(&q).contains(&Code::PlanOutsideBuildable));
        let done = rewalled(&mut q, &p);
        assert_eq!(done.moved_mm, Some([0, 300]));
        assert!(!codes(&q).contains(&Code::PlanOutsideBuildable));
        // Everything has gone the same way: the walls, their axes, the stair and the roof.
        for (w, v) in p.arch.walls.iter().zip(&q.arch.walls) {
            assert_eq!((v.a.0, v.a.1 .0), (w.a.0, w.a.1 .0 + 300), "{}", w.id);
        }
        for (g, h) in p.grid.iter().zip(&q.grid) {
            let (across, along) = if g.dir == GridDir::X {
                (0, 300)
            } else {
                (300, 0)
            };
            assert_eq!(h.pos_mm.0, g.pos_mm.0 + across, "{}", g.id);
            assert_eq!(h.from_mm.0, g.from_mm.0 + along, "{}", g.id);
        }
        // The stair 100 mm more: it stands at the northern wall, whose panel is as much farther out.
        assert_eq!(
            q.arch.stairs[0].rect.min.1 .0,
            p.arch.stairs[0].rect.min.1 .0 + 300 + 100
        );
        let north = |p: &Project| {
            let all = p.arch.roofs[0].planes.iter().flat_map(|q| &q.points);
            all.map(|q| q.1 .0).max().unwrap()
        };
        // The roof is as far past the new face as one made for the old one.
        let mut old = p.clone();
        roof_over(&mut old);
        assert_eq!(north(&q), north(&old) + 300 + 210);
        // 13 000 is the northern line: now the house stands at both.
        p.site.setbacks.as_mut().unwrap().value[2] = Mm(3700);
        let mut q = faced(&p);
        assert_eq!(rewalled(&mut q, &p).moved_mm, None);
        assert!(codes(&q).contains(&Code::PlanOutsideBuildable));
    }

    /// A stair 900 wide between faces 1000 apart, at the lower one: it stays while it is at one of
    /// them, goes after the one it was at, and has no room between faces 800 apart.
    #[test]
    fn a_stair_goes_after_its_wall() {
        let was = [100, 1100];
        assert_eq!(again([100, 1000], was, was), Some(0));
        assert_eq!(again([100, 1000], was, [0, 1100]), Some(-100));
        assert_eq!(again([100, 1000], was, [100, 1200]), Some(0));
        assert_eq!(again([100, 1000], was, [150, 1100]), Some(50));
        assert_eq!(again([200, 1100], was, [100, 1200]), Some(100));
        // Between both of them: the other one is still there.
        assert_eq!(again([100, 1100], was, [0, 1100]), Some(0));
        // At neither: only as far as it has to.
        assert_eq!(again([150, 1050], was, [0, 1200]), Some(0));
        assert_eq!(again([150, 1050], was, [160, 1200]), Some(10));
        assert_eq!(again([100, 1000], was, [200, 1000]), None);
    }

    /// The stair of the house stands at its northern wall as before. Between walls so thick that
    /// 1800 mm are left of the 3600 between their axes it has no room.
    #[test]
    fn a_stair_stands_against_its_walls() {
        let p = house();
        let mut q = faced(&p);
        let done = rewalled(&mut q, &p);
        assert_eq!(done.tight, []);
        let levels = |p: &Project| p.levels.clone();
        let (of, s) = (levels(&q), &q.arch.stairs[0]);
        let body = Rect::new(
            s.rect.min.0 .0,
            s.rect.min.1 .0,
            s.rect.max.0 .0,
            s.rect.max.1 .0,
        );
        let room = q
            .arch
            .spaces
            .iter()
            .find(|r| r.level == s.from && bbox(r).overlap(&body) == body.area());
        let free = inner_box(
            &q,
            &bbox(room.unwrap()),
            &of.iter().collect::<Vec<&Level>>(),
        )
        .0;
        assert_eq!(free.overlap(&body), body.area());
        assert_eq!(free.y1, body.y1, "{free:?} {body:?}");
        let mut thick = p.clone();
        thick.lib.wall_types[1].thickness_mm = Mm(1800);
        let done = rewalled(&mut thick, &p);
        assert_eq!(done.tight, [p.arch.stairs[0].id.clone()]);
        assert_eq!(thick.arch.stairs, p.arch.stairs);
    }

    /// A bedroom with a window just large enough: thinner walls make it larger, and its window
    /// goes with it.
    #[test]
    fn a_window_grows_with_its_room() {
        let mut p = house();
        let room = p
            .arch
            .spaces
            .iter()
            .find(|s| s.id.to_string() == "spc-8")
            .cloned()
            .unwrap();
        let ids: Vec<OpnId> = windows_of(&p, &room)
            .iter()
            .map(|w| w.0.id.clone())
            .collect();
        p.arch.openings.retain(|o| !ids[1..].contains(&o.id));
        let need = 0.125 * room.net_area_m2.0 * 1e6 / 1200.0;
        let wide = (need / 10.0).ceil() as i64 * 10;
        let o = p.arch.openings.iter_mut().find(|o| o.id == ids[0]).unwrap();
        let middle = o.offset_mm.0 + o.width_mm.0 / 2;
        o.width_mm = Mm(wide);
        o.offset_mm = Mm(middle - wide / 2);
        assert!(
            !codes(&p).contains(&Code::RoomNoDaylight),
            "{:?}",
            codes(&p)
        );
        let mut q = faced(&p);
        let done = rewalled(&mut q, &p);
        assert_eq!(done.moved_mm, None);
        assert_eq!(done.wider.len(), 1, "{done:?}");
        let w = &done.wider[0];
        assert_eq!(
            (&w.id, &w.room, w.was, w.now),
            (&ids[0], &room.id, wide, wide + 100)
        );
        assert!(!codes(&q).contains(&Code::RoomNoDaylight));
        let o = q.arch.openings.iter().find(|o| o.id == ids[0]).unwrap();
        assert!((o.offset_mm.0 + o.width_mm.0 / 2 - middle).abs() <= 1);
        let t = q
            .lib
            .opening_types
            .iter()
            .find(|t| t.id == o.opening_type)
            .unwrap();
        assert_eq!((t.width_mm, t.custom), (o.width_mm, true));
        // Every other window keeps its place and its type.
        for (a, b) in p.arch.openings.iter().zip(&q.arch.openings) {
            assert!(a == b || b.id == ids[0]);
        }
    }
}
