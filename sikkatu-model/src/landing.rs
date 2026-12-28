// SPDX-License-Identifier: AGPL-3.0-or-later
//! What a stair is poured of, and what the far edge of the landing of a U-shaped one rests on
//! (PR 4.9). The landing goes into the wall there and lies on it, where it is a wall of blocks or
//! bricks so thick that enough of it is left behind the landing. A panel made in a factory comes
//! when the frame stands and has no room for a landing, and a thin wall would be cut through:
//! there the landing ends at the face of the wall, and its edge has to be held by something of its
//! own.
//!
//! That are two posts (PR 5.4), one under each end of the edge, their faces those of the landing.
//! They go down to the floor under the stair: to a slab, to the raft, to a cap, or to the grade
//! beam along the wall. Of that they are only partly over it: it has a ledge under what is beside
//! it, as deep as the beam. Where stairs stand over each other the posts of the upper one stand on
//! the landing of the lower one, over its own. Beside a column of the house a post stands next to
//! that.

use sikkatu_geom::ortho::Rect;
use sikkatu_geom::{Location, Poly, Pt};

use crate::catalog::{flights, STAIR_BEARING_MM, STAIR_WAIST_MM, STAIR_WALL_LEAST_MM};
use crate::facade::type_of;
use crate::{
    Footing, FootingKind, FtgId, GrdId, Material, MaterialKind, Node, Project, SecId, Slab, Stair,
    StairKind, StairStart, StrId, Wall, Xy,
};

/// The side of a post under a landing: the least there is for one that is poured on the site.
pub const POST_MM: i64 = 200;
/// How much farther than a post the ledge under it goes on its free sides: the bars of the post
/// have there as much concrete over them as the ground asks for.
pub const LEDGE_MM: i64 = 50;
/// The middle of a post is no farther beside a grade beam than this, so that a ledge holds it.
const BESIDE_MM: i64 = 150;
/// A post moves no farther along the edge to make way for a column than this part of its length.
const ASIDE_PART: i64 = 4;
/// There is no post lower than this.
const LEAST_MM: f64 = 400.0;

/// What is at the far edge of a landing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    /// Walls that bear it: it goes so far into them, mm.
    In(i64),
    /// A panel that does not, so thick.
    Panel(i64),
    /// A wall that is too thin for it, so thick.
    Thin(i64),
    /// No wall, or none along all of it.
    Open,
}

impl Edge {
    /// How far the landing goes on past the rectangle of its stair, mm.
    pub fn bearing_mm(self) -> i64 {
        match self {
            Edge::In(mm) => mm,
            _ => 0,
        }
    }
}

/// The concrete of a stair with its landings and posts: it is poured with the floor it leads to
/// and is of the same.
pub fn concrete<'a>(p: &'a Project, s: &Stair) -> Option<&'a Material> {
    let slabs = &p.structure.slabs;
    let of = |at: &dyn Fn(&Slab) -> bool| slabs.iter().find(|q| at(q));
    let floor = of(&|q| q.level == s.to && q.holes.contains(&s.id));
    let floor = floor.or_else(|| of(&|q| q.level == s.to));
    let id = &floor.or(slabs.first())?.material;
    p.lib.materials.iter().find(|m| &m.id == id)
}

/// The far edge of a landing.
struct Far {
    /// Whether it runs along X, where it is, whether the stair ends there with the larger
    /// coordinate, and from where to where it goes.
    along_x: bool,
    at: i64,
    up: bool,
    ends: [i64; 2],
}

fn far(s: &Stair) -> Option<Far> {
    if s.kind != StairKind::UShape {
        return None;
    }
    let ([x0, y0], [x1, y1]) = (
        [s.rect.min.0 .0, s.rect.min.1 .0],
        [s.rect.max.0 .0, s.rect.max.1 .0],
    );
    let (along_x, at, up, ends) = match s.start_or_default() {
        StairStart::XMin => (false, x1, true, [y0, y1]),
        StairStart::XMax => (false, x0, false, [y0, y1]),
        StairStart::YMin => (true, y1, true, [x0, x1]),
        StairStart::YMax => (true, y0, false, [x0, x1]),
    };
    Some(Far {
        along_x,
        at,
        up,
        ends,
    })
}

/// What the landing of `s` has at its far edge; none of a stair without such a landing.
pub fn edge(p: &Project, s: &Stair) -> Option<Edge> {
    let Far {
        along_x,
        at,
        up,
        ends,
    } = far(s)?;
    let zone = match up {
        true => [at, at + STAIR_BEARING_MM],
        false => [at - STAIR_BEARING_MM, at],
    };
    let mut held: Vec<[i64; 2]> = Vec::new();
    let mut other: Option<Edge> = None;
    for w in p.arch.walls.iter().filter(|w| w.level == s.from) {
        let Some((core, along)) = core(p, w, along_x) else {
            continue;
        };
        if core[1] <= zone[0] || zone[1] <= core[0] || along[1] <= ends[0] || ends[1] <= along[0] {
            continue;
        }
        let Some(ty) = type_of(p, w) else { continue };
        let of = p.lib.materials.iter().find(|m| m.id == ty.material);
        let thick = ty.thickness_mm.0;
        if of.is_some_and(|m| m.kind == MaterialKind::Panel) {
            other = Some(Edge::Panel(thick));
        } else if thick < STAIR_WALL_LEAST_MM {
            other = other.or(Some(Edge::Thin(thick)));
        } else {
            held.push(along);
        }
    }
    held.sort_unstable();
    let to = held
        .iter()
        .fold(ends[0], |to, h| if h[0] <= to { to.max(h[1]) } else { to });
    Some(match other {
        Some(o) => o,
        None if to >= ends[1] => Edge::In(STAIR_BEARING_MM),
        None => Edge::Open,
    })
}

/// The two faces of the core of a wall that goes along X, or along Y, across it, and its ends
/// along it; none of one that goes another way.
fn core(p: &Project, w: &Wall, along_x: bool) -> Option<([i64; 2], [i64; 2])> {
    let ([ax, ay], [bx, by]) = ([w.a.0 .0, w.a.1 .0], [w.b.0 .0, w.b.1 .0]);
    let (at, a, b) = match along_x {
        true if ay == by && ax != bx => (ay, ax, bx),
        false if ax == bx && ay != by => (ax, ay, by),
        _ => return None,
    };
    let [inside, outside] = type_of(p, w)?.faces().map(|v| v as i64);
    // The rooms are on the left of the way from `a` to `b`.
    let (low, high) = match (a < b) == along_x {
        true => (outside, inside),
        false => (inside, outside),
    };
    Some(([at - low, at + high], [a.min(b), a.max(b)]))
}

/// What a post under a landing stands on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Foot {
    /// A slab, a raft or a cap under all of it.
    Plate(String),
    /// A grade beam, and the ledge of it under what of the post is beside it.
    Grade(FtgId, Option<Rect>),
    /// The landing of the stair under this one, over what holds that.
    Landing(StrId),
}

/// A post under an end of the far edge of a landing.
#[derive(Clone, Debug, PartialEq)]
pub struct Post {
    /// Where it is on the plan.
    pub rect: Rect,
    /// From the top of what it stands on up to the underside of the landing.
    pub z: [f64; 2],
    pub on: Foot,
}

impl Post {
    pub fn high(&self) -> f64 {
        self.z[1] - self.z[0]
    }

    /// The middle of it on the plan.
    pub fn middle(&self) -> [i64; 2] {
        let r = &self.rect;
        [(r.x0 + r.x1) / 2, (r.y0 + r.y1) / 2]
    }
}

/// The posts that hold the landing of `s` where no wall does: at the lower and at the higher end
/// of its edge. None of a landing on a wall, and none where they have nothing to stand on.
pub fn posts(p: &Project, s: &Stair) -> Option<[Post; 2]> {
    match edge(p, s)? {
        Edge::In(_) => None,
        _ => Reader { p, s, far: far(s)? }.posts(),
    }
}

/// The grade beams with ledges under the posts of landings, and where these are.
pub fn ledges(p: &Project) -> Vec<(FtgId, Rect)> {
    let all = p.arch.stairs.iter().filter_map(|s| posts(p, s)).flatten();
    all.filter_map(|q| match q.on {
        Foot::Grade(id, Some(r)) => Some((id, r)),
        _ => None,
    })
    .collect()
}

/// The height of the top of the landing of `s`.
pub fn top(p: &Project, s: &Stair) -> Option<f64> {
    let level = |id| {
        let l = p.levels.iter().find(|l| &l.id == id);
        l.map(|l| l.elevation_mm.0)
    };
    let (low, high) = (level(&s.from)?, level(&s.to)?);
    let first = *flights(s.kind, s.risers, high - low).first()?;
    let rise = (high - low) as f64 / f64::from(s.risers.max(1));
    Some(low as f64 + rise * f64::from(first))
}

struct Reader<'p> {
    p: &'p Project,
    s: &'p Stair,
    far: Far,
}

/// Whether a rectangle is within a contour, its edges on those of that or inside.
fn covers(contour: &[Xy], r: &Rect) -> bool {
    let ring = Poly::new(contour.iter().map(|q| Pt::new(q.0 .0, q.1 .0)).collect());
    let corners = [(r.x0, r.y0), (r.x1, r.y0), (r.x1, r.y1), (r.x0, r.y1)];
    let mut all = corners.iter();
    // A corner of the contour within it would leave a part of it out.
    let bare = ring
        .points()
        .iter()
        .any(|q| r.x0 < q.x && q.x < r.x1 && r.y0 < q.y && q.y < r.y1);
    !bare && all.all(|(x, y)| ring.locate(Pt::new(*x, *y)) != Location::Outside)
}

impl Reader<'_> {
    fn axis(&self, id: &GrdId) -> Option<i64> {
        let g = self.p.grid.iter().find(|g| &g.id == id)?;
        Some(g.pos_mm.0)
    }

    fn node(&self, n: &Node) -> Option<[i64; 2]> {
        Some([self.axis(&n.x)?, self.axis(&n.y)?])
    }

    fn size(&self, id: &SecId) -> Option<[i64; 2]> {
        let s = self.p.lib.sections.iter().find(|s| &s.id == id)?;
        Some([s.b_mm.0, s.h_mm.0])
    }

    /// A rectangle between two places along the edge and two across it.
    fn rect(&self, [a, b]: [i64; 2], [c, d]: [i64; 2]) -> Rect {
        match self.far.along_x {
            true => Rect::new(a, c, b, d),
            false => Rect::new(c, a, d, b),
        }
    }

    /// From where to where a rectangle is along the edge, and across it.
    fn sides(&self, r: &Rect) -> [[i64; 2]; 2] {
        let (x, y) = ([r.x0, r.x1], [r.y0, r.y1]);
        if self.far.along_x {
            [x, y]
        } else {
            [y, x]
        }
    }

    /// The columns of the house that stand between two heights.
    fn columns(&self, z: [f64; 2]) -> Vec<Rect> {
        let columns = self.p.structure.columns.iter();
        let there =
            columns.filter(|c| (c.bottom_z_mm.0 as f64) < z[1] && z[0] < c.top_z_mm.0 as f64);
        let of = there.filter_map(|c| {
            let ([x, y], [b, h]) = (self.node(&c.node)?, self.size(&c.section)?);
            let [w, d] = if c.rotation_deg == 90 { [h, b] } else { [b, h] };
            Some(Rect::new(x - w / 2, y - d / 2, x + w / 2, y + d / 2))
        });
        of.collect()
    }

    fn posts(&self) -> Option<[Post; 2]> {
        let under = top(self.p, self.s)? - STAIR_WAIST_MM as f64;
        let level = self.p.levels.iter().find(|l| l.id == self.s.from)?;
        let floor = level.elevation_mm.0 as f64;
        let columns = self.columns([floor, under]);
        let Far { at, up, ends, .. } = self.far;
        let across = if up {
            [at - POST_MM, at]
        } else {
            [at, at + POST_MM]
        };
        let most = (ends[1] - ends[0]) / ASIDE_PART;
        // From the lower end up, or from the higher one down, past the columns there.
        let one = |high: bool| -> Option<Post> {
            let mut by = 0;
            let rect = loop {
                let low = if high {
                    ends[1] - POST_MM - by
                } else {
                    ends[0] + by
                };
                let r = self.rect([low, low + POST_MM], across);
                let mut met = columns.iter().filter(|c| c.overlap(&r) > 0);
                let Some(c) = met.next() else { break r };
                let [along, _] = self.sides(c);
                by = if high {
                    ends[1] - along[0]
                } else {
                    along[1] - ends[0]
                };
                if by > most {
                    return None;
                }
            };
            let (from, on) = self.foot(&rect)?;
            let z = [from, under];
            (under - from >= LEAST_MM).then_some(Post { rect, z, on })
        };
        Some([one(false)?, one(true)?])
    }

    /// What is under a post, and how high its top is.
    fn foot(&self, r: &Rect) -> Option<(f64, Foot)> {
        let p = self.p;
        let level = p.levels.iter().find(|l| l.id == self.s.from)?;
        let well = |id: &StrId| {
            let t = p.arch.stairs.iter().find(|t| &t.id == id)?;
            let (a, b) = (&t.rect.min, &t.rect.max);
            Some(Rect::new(a.0 .0, a.1 .0, b.0 .0, b.1 .0))
        };
        let slabs = p.structure.slabs.iter().filter(|q| q.level == level.id);
        for q in slabs {
            let open = q.holes.iter().filter_map(well);
            if covers(&q.contour, r) && !open.into_iter().any(|h| h.overlap(r) > 0) {
                return Some((q.top(level).0 as f64, Foot::Plate(q.id.to_string())));
            }
        }
        if let Some(t) = p
            .arch
            .stairs
            .iter()
            .find(|t| t.to == self.s.from && self.over(t, r))
        {
            return Some((top(p, t)?, Foot::Landing(t.id.clone())));
        }
        let lowest = p.levels.iter().map(|l| l.elevation_mm.0).min();
        if lowest != Some(level.elevation_mm.0) {
            return None;
        }
        let of = |kind: FootingKind| p.structure.footings.iter().filter(move |f| f.kind == kind);
        let under = |f: &&Footing| f.contour.as_ref().is_some_and(|c| covers(c, r));
        if let Some(f) = of(FootingKind::Raft).find(under) {
            return Some((f.top_z_mm.0 as f64, Foot::Plate(f.id.to_string())));
        }
        // The grade beam the least beside it.
        let beams = of(FootingKind::GradeBeam).filter_map(|f| Some((self.beside(f, r)?, f)));
        if let Some((_, f)) = beams.min_by_key(|(by, _)| *by) {
            let ledge = self.ledge(f, r);
            return Some((f.top_z_mm.0 as f64, Foot::Grade(f.id.clone(), ledge)));
        }
        let f = of(FootingKind::PileCap).find(under)?;
        Some((f.top_z_mm.0 as f64, Foot::Plate(f.id.to_string())))
    }

    /// Whether the landing of a stair is under a post right where it is held itself.
    fn over(&self, t: &Stair, r: &Rect) -> bool {
        let Some(own) = far(t) else { return false };
        let edge_of = |f: &Far| (f.along_x, f.at, f.up);
        let same = edge_of(&own) == edge_of(&self.far);
        let [along, _] = self.sides(r);
        let within = own.ends[0] <= along[0] && along[1] <= own.ends[1];
        same && within
            && match posts(self.p, t) {
                Some(two) => two.iter().any(|q| &q.rect == r),
                None => matches!(edge(self.p, t), Some(Edge::In(_))),
            }
    }

    /// The axis of a grade beam and its half: whether it goes along X, where it is, from where to
    /// where it goes, and half of its width.
    fn beam(&self, f: &Footing) -> Option<(bool, i64, [i64; 2], i64)> {
        let (a, b) = (self.node(f.a.as_ref()?)?, self.node(f.b.as_ref()?)?);
        let [wide, _] = self.size(f.section.as_ref()?)?;
        let along_x = a[1] == b[1];
        let k = usize::from(!along_x);
        let ends = [a[k].min(b[k]), a[k].max(b[k])];
        Some((along_x, a[1 - k], ends, wide / 2))
    }

    /// How far beside a grade beam the middle of a post is; none where it does not reach it.
    fn beside(&self, f: &Footing, r: &Rect) -> Option<i64> {
        let (along_x, at, ends, half) = self.beam(f)?;
        let middle = [(r.x0 + r.x1) / 2, (r.y0 + r.y1) / 2];
        let (u, v) = match along_x {
            true => (middle[0], middle[1]),
            false => (middle[1], middle[0]),
        };
        let by = ((v - at).abs() - half).max(0);
        (by <= BESIDE_MM && ends[0] < u && u < ends[1]).then_some(by)
    }

    /// The ledge of a grade beam under what of a post is beside it.
    fn ledge(&self, f: &Footing, r: &Rect) -> Option<Rect> {
        let (along_x, at, _, half) = self.beam(f)?;
        let (along, across) = match along_x {
            true => ([r.x0, r.x1], [r.y0, r.y1]),
            false => ([r.y0, r.y1], [r.x0, r.x1]),
        };
        // On which side of the beam, and how far beyond it.
        let up = across[0] + across[1] > 2 * at;
        let side = if up { at + half } else { at - half };
        let out = if up {
            across[1] - side
        } else {
            side - across[0]
        };
        if out <= 0 {
            return None;
        }
        let v = match up {
            true => [side, across[1] + LEDGE_MM],
            false => [across[0] - LEDGE_MM, side],
        };
        let u = [along[0] - LEDGE_MM, along[1] + LEDGE_MM];
        Some(match along_x {
            true => Rect::new(u[0], v[0], u[1], v[1]),
            false => Rect::new(v[0], u[0], v[1], u[1]),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{from_json_str, Mm};

    fn house() -> Project {
        let text = include_str!("../../tests/fixtures/house-a/project.json");
        from_json_str(text).unwrap()
    }

    /// The stair of the house has its landing at an outside wall of blocks of 200 mm, its edge at
    /// the face of the wall.
    fn far(p: &mut Project) -> &mut crate::WallType {
        let wall = p.arch.walls.iter().find(|w| w.id.as_str() == "wal-7");
        let ty = wall.unwrap().wall_type.clone();
        p.lib.wall_types.iter_mut().find(|t| t.id == ty).unwrap()
    }

    #[test]
    fn a_landing_lies_on_a_wall_of_blocks() {
        let mut p = house();
        let of = |p: &Project| edge(p, &p.arch.stairs[0]);
        assert_eq!(of(&p), Some(Edge::In(100)));
        assert_eq!(of(&p).unwrap().bearing_mm(), 100);
        // 50 mm of the wall are left behind it, and that is the least.
        far(&mut p).thickness_mm = Mm(150);
        assert_eq!(of(&p), Some(Edge::In(100)));
        far(&mut p).thickness_mm = Mm(140);
        assert_eq!(of(&p), Some(Edge::Thin(140)));
        assert_eq!(of(&p).unwrap().bearing_mm(), 0);
        // A straight stair has no landing at a wall.
        p.arch.stairs[0].kind = StairKind::Straight;
        assert_eq!(of(&p), None);
    }

    #[test]
    fn a_panel_bears_no_landing() {
        let mut p = house();
        let material = far(&mut p).material.clone();
        let of = |p: &Project| edge(p, &p.arch.stairs[0]);
        let m = p.lib.materials.iter_mut().find(|m| m.id == material);
        m.unwrap().kind = MaterialKind::Panel;
        assert_eq!(of(&p), Some(Edge::Panel(200)));
    }

    #[test]
    fn a_landing_beside_no_wall_is_open() {
        let mut p = house();
        p.arch.walls.retain(|w| w.id.as_str() != "wal-7");
        assert_eq!(edge(&p, &p.arch.stairs[0]), Some(Edge::Open));
    }

    /// The house with walls of panels that are made in a factory.
    fn of_panels() -> Project {
        let mut p = house();
        let material = far(&mut p).material.clone();
        let m = p.lib.materials.iter_mut().find(|m| m.id == material);
        m.unwrap().kind = MaterialKind::Panel;
        p
    }

    /// The posts of the stair with this number in the list.
    fn of(p: &Project, i: usize) -> Option<[Post; 2]> {
        posts(p, &p.arch.stairs[i])
    }

    /// A post at `x` under the edge of the landing, that ends at y = 11100.
    fn at(x: i64) -> Rect {
        Rect::new(x, 10_900, x + 200, 11_100)
    }

    /// The axis of the wall and of the grade beam under it, 250 mm wide, is 100 mm behind the edge
    /// of the landing: the posts are 25 mm over the beam and as far as 175 mm beside it.
    #[test]
    fn a_landing_at_a_panel_stands_on_posts() {
        assert_eq!(of(&house(), 0), None);
        let p = of_panels();
        let [a, b] = of(&p, 0).unwrap();
        assert_eq!([a.rect, b.rect], [at(6850), at(8550)]);
        let beam = FtgId::new(28);
        let ledge = |x: i64| Rect::new(x - 50, 10_850, x + 250, 11_075);
        assert_eq!(a.on, Foot::Grade(beam.clone(), Some(ledge(6850))));
        assert_eq!(b.on, Foot::Grade(beam.clone(), Some(ledge(8550))));
        let all = [(beam.clone(), ledge(6850)), (beam, ledge(8550))];
        assert_eq!(ledges(&p), all);
        // From the top of the beam to the underside of the landing, nine risers of 17 up.
        let under = 3100.0 / 17.0 * 9.0 - STAIR_WAIST_MM as f64;
        for q in [&a, &b] {
            assert_eq!(q.z[0], -100.0);
            assert!((q.z[1] - under).abs() < 1e-6, "{:?}, {under}", q.z);
        }
        // No wall there: the same posts. No foundation: none at all.
        let mut bare = p.clone();
        bare.arch.walls.retain(|w| w.id.as_str() != "wal-7");
        assert_eq!(of(&bare, 0), Some([a, b]));
        bare.structure.footings.clear();
        assert_eq!(of(&bare, 0), None);
    }

    /// A post beside a column stands next to it, and no farther along the edge than a quarter of
    /// its length: 475 mm.
    #[test]
    fn a_post_makes_way_for_a_column() {
        let with = |x: i64| {
            let mut p = of_panels();
            let axis = p.grid.iter_mut().find(|g| g.id.as_str() == "grd-2");
            axis.unwrap().pos_mm = Mm(x);
            of(&p, 0).map(|two| two.map(|q| q.rect))
        };
        // The column of 300 mm ends at the end of the edge, beyond it, too far beyond it, and
        // begins past the post.
        assert_eq!(with(6700), Some([at(6850), at(8550)]));
        assert_eq!(with(7000), Some([at(7150), at(8550)]));
        assert_eq!(with(7180), None);
        assert_eq!(with(7200), Some([at(6850), at(8550)]));
    }

    /// On a raft, on a slab over the ground, and on what is left of it beside an opening.
    #[test]
    fn posts_stand_on_what_is_under_the_stair() {
        let ring = |x0, y0, x1, y1| {
            let q = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)];
            q.map(|(x, y)| Xy(Mm(x), Mm(y))).to_vec()
        };
        let on = |p: &Project| {
            let two = of(p, 0)?;
            let same = two[0].on == two[1].on && two[0].z == two[1].z;
            same.then(|| (two[0].on.clone(), two[0].z[0]))
        };
        let plate = |id: &str| Foot::Plate(id.to_string());
        let mut p = of_panels();
        let raft = &mut p.structure.footings[0];
        raft.kind = FootingKind::Raft;
        raft.contour = Some(ring(2700, 3700, 12_900, 11_500));
        raft.top_z_mm = Mm(-60);
        assert_eq!(on(&p), Some((plate("ftg-1"), -60.0)));
        // Its edge is short of the posts: they stand on the grade beam.
        p.structure.footings[0].contour = Some(ring(2700, 3700, 12_900, 11_099));
        assert!(matches!(of(&p, 0).unwrap()[0].on, Foot::Grade(..)));
        // A slab of the ground floor over it, and one with the way down through it.
        let floor = p.levels[0].id.clone();
        let slab = p
            .structure
            .slabs
            .iter_mut()
            .find(|q| q.id.as_str() == "slb-5");
        let slab = slab.unwrap();
        slab.level = floor;
        slab.holes.clear();
        let top = slab.top(&p.levels[0]).0 as f64;
        assert_eq!(on(&p), Some((plate("slb-5"), top)));
        let slab = p
            .structure
            .slabs
            .iter_mut()
            .find(|q| q.id.as_str() == "slb-5");
        slab.unwrap().holes.push(p.arch.stairs[0].id.clone());
        assert!(matches!(of(&p, 0).unwrap()[0].on, Foot::Grade(..)));
    }

    /// A stair over the stair, up to a third storey: its posts stand on the landing of the lower
    /// one, right over what holds that.
    #[test]
    fn posts_stand_over_each_other() {
        let mut p = of_panels();
        let mut third = p.levels[1].clone();
        third.id = crate::LvlId::new(3);
        third.elevation_mm = Mm(6200);
        let mut upper = p.arch.stairs[0].clone();
        upper.id = StrId::new(2);
        upper.from = p.levels[1].id.clone();
        upper.to = third.id.clone();
        p.levels.push(third);
        p.arch.stairs.push(upper);
        let (low, high) = (of(&p, 0).unwrap(), of(&p, 1).unwrap());
        let landing = 3100.0 / 17.0 * 9.0;
        for (a, b) in low.iter().zip(&high) {
            assert_eq!(a.rect, b.rect);
            assert_eq!(b.on, Foot::Landing(StrId::new(1)));
            assert!((b.z[0] - landing).abs() < 1e-6 && (b.z[1] - a.z[1] - 3100.0).abs() < 1e-6);
        }
        // Over a landing that lies on a wall as well, for these are the walls of blocks.
        let blocks = p.lib.wall_types[0].clone();
        let mut own = p.lib.materials[2].clone();
        own.id = crate::MatId::new(9);
        own.kind = MaterialKind::Masonry;
        let mut ty = blocks;
        ty.id = crate::WtpId::new(9);
        ty.material = own.id.clone();
        let wall = p.arch.walls.iter_mut().find(|w| w.id.as_str() == "wal-7");
        wall.unwrap().wall_type = ty.id.clone();
        p.lib.materials.push(own);
        p.lib.wall_types.push(ty);
        assert_eq!(of(&p, 0), None);
        assert_eq!(of(&p, 1), Some(high));
        // The upper one goes farther to one side: a post of it has the floor there under it. It
        // is shorter: there is nothing under its posts.
        p.arch.stairs[1].rect.min.0 = Mm(6550);
        let on = of(&p, 1).unwrap().map(|q| q.on);
        assert_eq!(on[0], Foot::Plate("slb-5".to_string()));
        assert_eq!(on[1], Foot::Landing(StrId::new(1)));
        p.arch.stairs[1].rect.max.1 = Mm(10_800);
        assert_eq!(of(&p, 1), None);
    }
}
