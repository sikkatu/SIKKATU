// SPDX-License-Identifier: AGPL-3.0-or-later
//! Step 8 of the candidates: the roof over the outline (`data/roof.json`), flat or shed, and
//! over a rectangle a gable or a hip (PR 5.7); over any other outline it is flat until the
//! next part of PR 5.7, and the answer says so.
//!
//! The plane of a roof is its underside. A flat roof lies on the top of the walls of the
//! highest storey. A shed roof rises across the short side of the outline from the top of
//! the low wall, the high edge on the side nearest north. The slopes of a gable and of a hip
//! roof start at the tops of their walls and rise to the middle: a gable has two, along the
//! long sides, a hip four, a pyramid over a square. The slope is the one the brief names,
//! else that of the kind.
//!
//! * The ridge runs along the longer side: the rafters are short and the house is low.
//!   Where the sides are nearly equal it runs the way that leaves the eaves the longer, then
//!   the way nearest to east and west, so that one slope looks at the sun.
//! * The eaves go out by the overhang of the kind, but not so near the boundary of the plot
//!   that the rain falls on the neighbour, not so far that the setback would have to be
//!   measured from them, and not over the windows of the highest storey ([`Short`]). Those of
//!   a hip are the same all round, or its edge would not be level; the rakes of a gable may
//!   be shorter than its eaves.
//! * Under the slopes the outside walls of the highest storey rise to the underside: the
//!   high wall of a shed level with it, one along a slope with a slanted top, a gable to the
//!   ridge, where its top bends (`Wall::bends`). No gap is left under the roof.
//!
//! Heights are whole millimetres; the tangent of the slope comes from `libm`, so every
//! machine gives the same ones. The corners of a plane are rounded each on its own and it
//! stays flat all the same: two of its sides are level.

use sikkatu_geom::ortho::Rect;
use sikkatu_geom::Region;
use sikkatu_model::catalog::{roof_rules, RoofData};
use sikkatu_model::input::num;
use sikkatu_model::program::plan_rules;
use sikkatu_model::roof::{measure, slopes_of, Slope};
use sikkatu_model::units::poly;
use sikkatu_model::{
    Bend, Deg, Mm, Project, RofId, Roof, RoofKind, RoofPlane, RoofWishKind, WalId, Wall, Xyz,
};
use sikkatu_verify::layout::wall_line;
use sikkatu_verify::plan::{fill, levels_in_order, plan_texts};

use crate::footprint::{buildable, east_west, inside};

/// The roof of a variant and the walls it raises.
#[derive(Clone, Debug)]
pub struct Built {
    pub roof: Roof,
    pub raised: Vec<Raised>,
    /// A pitched roof was wanted where the generator does not make one yet.
    pub pitched_later: bool,
    /// What the user is told of a gable or hip roof, a sentence or two; empty for another.
    pub said: String,
}

/// The top of a wall under the roof.
#[derive(Clone, Debug, PartialEq)]
pub struct Raised {
    pub id: WalId,
    pub height: Mm,
    pub height_b: Option<Mm>,
    pub bends: Vec<Bend>,
}

impl Built {
    /// Gives the walls it raises their tops.
    pub fn raise(&self, walls: &mut [Wall]) {
        for r in &self.raised {
            if let Some(w) = walls.iter_mut().find(|w| w.id == r.id) {
                w.height_mm = r.height;
                w.height_b_mm = r.height_b;
                w.bends.clone_from(&r.bends);
            }
        }
    }
}

/// The kind of roof for the brief of `p`.
pub fn kind_for(p: &Project) -> RoofKind {
    match p.brief.roof.as_ref().map(|w| w.value.kind) {
        Some(RoofWishKind::Flat) => RoofKind::Flat,
        Some(RoofWishKind::Shed) => RoofKind::Shed,
        Some(RoofWishKind::Gable) => RoofKind::Gable,
        Some(RoofWishKind::Hip) => RoofKind::Hip,
        Some(RoofWishKind::Any) | None => roof_rules().default_kind,
    }
}

// ---------------------------------------------------------------- the shape

/// A line a slope starts from: the axis of a wall of the outline, along x or not, and the
/// way inwards, 1 or -1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Foot {
    along_x: bool,
    pos: i64,
    inwards: i64,
}

impl Foot {
    /// How far inside the line a point lies.
    fn depth(&self, (x, y): (i64, i64)) -> i64 {
        (if self.along_x { y } else { x } - self.pos) * self.inwards
    }
}

/// A pitched roof over a rectangle: its slopes, each with the line it starts from and its
/// outline from above, the edge at the eaves first. Its underside lies `depth * tan` above
/// the tops of the walls, by the line that is nearest.
#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    slopes: Vec<(Foot, Vec<(i64, i64)>)>,
    tan: f64,
}

/// How far a roof goes beyond the axes of the outside walls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Overhang {
    pub eaves: i64,
    /// Beyond a gable.
    pub rake: i64,
}

impl Overhang {
    /// The outline of the roof over `fp`: the eaves run along x or along y, and at a hip
    /// along both.
    fn around(&self, fp: &Rect, kind: RoofKind, along_x: bool) -> Rect {
        let (x, y) = match (kind, along_x) {
            (RoofKind::Gable, true) => (self.rake, self.eaves),
            (RoofKind::Gable, false) => (self.eaves, self.rake),
            _ => (self.eaves, self.eaves),
        };
        Rect::new(fp.x0 - x, fp.y0 - y, fp.x1 + x, fp.y1 + y)
    }
}

/// The tangent of a slope.
fn tangent(slope_deg: f64) -> f64 {
    libm::tan(slope_deg / 180.0 * core::f64::consts::PI)
}

impl Shape {
    /// A shed over `fp`: `along_y` when it rises along y, `up` when toward the larger
    /// coordinate.
    pub fn shed(fp: &Rect, o: i64, slope_deg: f64, along_y: bool, up: bool) -> Shape {
        let foot = Foot {
            along_x: along_y,
            pos: match (along_y, up) {
                (true, true) => fp.y0,
                (true, false) => fp.y1,
                (false, true) => fp.x0,
                (false, false) => fp.x1,
            },
            inwards: if up { 1 } else { -1 },
        };
        let r = fp.grow(o);
        let ring = vec![(r.x0, r.y0), (r.x1, r.y0), (r.x1, r.y1), (r.x0, r.y1)];
        Shape {
            slopes: vec![(foot, ring)],
            tan: tangent(slope_deg),
        }
    }

    /// A gable over `fp` with its ridge along x or along y.
    pub fn gable(fp: &Rect, o: Overhang, slope_deg: f64, along_x: bool) -> Shape {
        let r = o.around(fp, RoofKind::Gable, along_x);
        let foot = |pos, inwards| Foot {
            along_x,
            pos,
            inwards,
        };
        let slopes = if along_x {
            let mid = (fp.y0 + fp.y1).div_euclid(2);
            vec![
                (
                    foot(fp.y0, 1),
                    vec![(r.x0, r.y0), (r.x1, r.y0), (r.x1, mid), (r.x0, mid)],
                ),
                (
                    foot(fp.y1, -1),
                    vec![(r.x1, r.y1), (r.x0, r.y1), (r.x0, mid), (r.x1, mid)],
                ),
            ]
        } else {
            let mid = (fp.x0 + fp.x1).div_euclid(2);
            vec![
                (
                    foot(fp.x0, 1),
                    vec![(r.x0, r.y1), (r.x0, r.y0), (mid, r.y0), (mid, r.y1)],
                ),
                (
                    foot(fp.x1, -1),
                    vec![(r.x1, r.y0), (r.x1, r.y1), (mid, r.y1), (mid, r.y0)],
                ),
            ]
        };
        Shape {
            slopes,
            tan: tangent(slope_deg),
        }
    }

    /// A hip over `fp`: two slopes along its longer sides that meet in the ridge and two
    /// against its shorter ones; over a square four that meet in a point.
    pub fn hip(fp: &Rect, o: i64, slope_deg: f64) -> Shape {
        let r = fp.grow(o);
        let along_x = fp.width() >= fp.height();
        // The ends of the ridge, where the slopes of the short sides reach it: one point over
        // a square, whose odd millimetre is no ridge.
        let ends = |(s0, s1): (i64, i64), half: i64| {
            let (a, b) = (s0 + half, s1 - half);
            (a, if b - a > 1 { b } else { a })
        };
        let (a, b) = if along_x {
            let mid = (fp.y0 + fp.y1).div_euclid(2);
            let (a, b) = ends((fp.x0, fp.x1), mid - fp.y0);
            ((a, mid), (b, mid))
        } else {
            let mid = (fp.x0 + fp.x1).div_euclid(2);
            let (a, b) = ends((fp.y0, fp.y1), mid - fp.x0);
            ((mid, a), (mid, b))
        };
        let (sw, se, ne, nw) = ((r.x0, r.y0), (r.x1, r.y0), (r.x1, r.y1), (r.x0, r.y1));
        let rings = if along_x {
            [
                vec![sw, se, b, a],
                vec![se, ne, b],
                vec![ne, nw, a, b],
                vec![nw, sw, a],
            ]
        } else {
            [
                vec![sw, se, a],
                vec![se, ne, b, a],
                vec![ne, nw, b],
                vec![nw, sw, a, b],
            ]
        };
        let feet = [
            (true, fp.y0, 1),
            (false, fp.x1, -1),
            (true, fp.y1, -1),
            (false, fp.x0, 1),
        ];
        let slopes = feet.into_iter().zip(rings).map(|(f, mut ring)| {
            ring.dedup();
            let foot = Foot {
                along_x: f.0,
                pos: f.1,
                inwards: f.2,
            };
            (foot, ring)
        });
        Shape {
            slopes: slopes.collect(),
            tan: tangent(slope_deg),
        }
    }

    /// How far inside the nearest of its lines a point lies.
    fn depth(&self, q: (i64, i64)) -> i64 {
        let of = |s: &(Foot, Vec<(i64, i64)>)| s.0.depth(q);
        self.slopes.iter().map(of).min().unwrap_or(0)
    }

    /// The underside over a point against the tops of the walls, whole mm.
    fn rise(&self, q: (i64, i64)) -> i64 {
        (self.depth(q) as f64 * self.tan).round() as i64
    }

    /// Its planes over walls that end at `z_top`.
    fn planes(&self, z_top: i64) -> Vec<RoofPlane> {
        let corner = |&(x, y): &(i64, i64)| Xyz::new(x, y, z_top + self.rise((x, y)));
        let plane = |(_, ring): &(Foot, Vec<(i64, i64)>)| RoofPlane {
            points: ring.iter().map(corner).collect(),
        };
        self.slopes.iter().map(plane).collect()
    }

    /// Its slopes before their corners are rounded.
    pub fn exact(&self) -> Vec<Slope> {
        let corner =
            |&(x, y): &(i64, i64)| [x as f64, y as f64, self.depth((x, y)) as f64 * self.tan];
        let ring = |s: &(Foot, Vec<(i64, i64)>)| s.1.iter().map(corner).collect();
        let slopes = self.slopes.iter().map(ring);
        slopes.filter_map(Slope::new).collect()
    }

    /// Where the underside bends over the line from `a` to `b` along an axis, and how far
    /// from `a`: where the nearest of its lines changes.
    fn bends(&self, a: (i64, i64), b: (i64, i64)) -> Vec<(i64, (i64, i64))> {
        let len = (b.0 - a.0).abs().max((b.1 - a.1).abs());
        let dir = ((b.0 - a.0).signum(), (b.1 - a.1).signum());
        let at = |t: i64| (a.0 + dir.0 * t, a.1 + dir.1 * t);
        // The depth inside each line as it changes along the way: so much at `a`, and one
        // millimetre more, less or the same with each.
        let lines: Vec<(i64, i64)> = self
            .slopes
            .iter()
            .map(|(f, _)| (f.depth(a), f.depth(at(1)) - f.depth(a)))
            .collect();
        let mut out: Vec<i64> = Vec::new();
        for (i, p) in lines.iter().enumerate() {
            for q in &lines[i + 1..] {
                if p.1 == q.1 {
                    continue;
                }
                let t = (q.0 - p.0).div_euclid(p.1 - q.1);
                let lowest = self.depth(at(t));
                if 0 < t && t < len && p.0 + p.1 * t - lowest <= 1 && q.0 + q.1 * t - lowest <= 1 {
                    out.push(t);
                }
            }
        }
        out.sort_unstable();
        out.dedup();
        // Three lines may meet in one point, and only a change of the slope is a bend.
        out.retain(|&t| 2 * self.depth(at(t)) > self.depth(at(t - 1)) + self.depth(at(t + 1)));
        out.into_iter().map(|t| (t, at(t))).collect()
    }
}

// ---------------------------------------------------------------- the eaves

/// Why the eaves are shorter than the usual ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Short {
    /// The boundary of the plot is near.
    Boundary,
    /// Farther out the setback would be measured from them, and it is not there.
    Setback,
    /// The windows of the highest storey are under them.
    Openings,
}

/// What the eaves keep to: the plot, the land inside its setbacks.
struct Land {
    /// Inside the boundary, by as much as the edge of a roof keeps from it.
    kept: Option<Region>,
    /// How far the eaves may go from the axis of a wall into the setback, and the land
    /// inside the setbacks.
    free: Option<(i64, Region)>,
}

impl Land {
    /// The land of `p` for a roof that keeps `clear` from the boundary.
    fn of(p: &Project, clear: i64) -> Land {
        let plot = p.site.boundary.as_ref().map(|b| poly(&b.value));
        let kept = plot.and_then(|q| q.buildable(&vec![clear; q.len()]).ok());
        let into = &roof_rules().eaves.into_setback_mm;
        let country = sikkatu_struct::place_of(p).code;
        let free = country.and_then(|c| into.get(&c)).and_then(|mm| {
            let half = plan_rules().wall_external_mm / 2;
            Some((mm + half, buildable(p)?))
        });
        Land { kept, free }
    }

    /// Why a roof of the outline `r` over `fp` may not be there.
    fn against(&self, fp: &Rect, r: &Rect) -> Option<Short> {
        if self.kept.as_ref().is_some_and(|k| !inside(k, r)) {
            return Some(Short::Boundary);
        }
        let (into, free) = self.free.as_ref()?;
        // A side that goes no farther than it may does not count.
        let side = |wall: i64, edge: i64| match (edge - wall).abs() <= *into {
            true => wall,
            false => edge,
        };
        let counted = Rect::new(
            side(fp.x0, r.x0),
            side(fp.y0, r.y0),
            side(fp.x1, r.x1),
            side(fp.y1, r.y1),
        );
        (counted != *fp && !inside(free, &counted)).then_some(Short::Setback)
    }
}

/// The longest overhang from `usual` down, a step at a time, that nothing speaks against, and
/// what spoke against the first of the longer ones; at the least the roof ends with the face
/// of the wall.
fn longest(usual: i64, against: impl Fn(i64) -> Option<Short>) -> (i64, Option<Short>) {
    let step = roof_rules().eaves.step_mm;
    let least = plan_rules().wall_external_mm / 2;
    let (mut o, mut why) = (usual, None);
    while o > least {
        let Some(short) = against(o) else {
            return (o, why);
        };
        why.get_or_insert(short);
        o -= step;
    }
    (o.max(least), why)
}

/// The overhang of a gable or hip roof over `fp` and why it is shorter than `usual`.
fn overhang(
    p: &Project,
    land: &Land,
    fp: &Rect,
    (kind, along_x): (RoofKind, bool),
    (usual, tan): (i64, f64),
) -> (Overhang, Option<Short>) {
    let against = |o: Overhang| land.against(fp, &o.around(fp, kind, along_x));
    let gable = kind == RoofKind::Gable;
    // The eaves come down over the windows of the walls they run along.
    let free = over_openings(p, tan, gable.then_some(along_x)).min(usual);
    let least = plan_rules().wall_external_mm / 2;
    let (eaves, why) = longest(free, |o| {
        against(Overhang {
            eaves: o,
            rake: if gable { least } else { o },
        })
    });
    let why = why.or((free < usual).then_some(Short::Openings));
    if !gable {
        return (Overhang { eaves, rake: eaves }, why);
    }
    let (rake, short) = longest(usual, |o| against(Overhang { eaves, rake: o }));
    (Overhang { eaves, rake }, why.or(short))
}

/// The longest eaves whose underside stays over the openings of the outside walls of the
/// highest storey, of those along x or along y alone when `along_x` says so.
fn over_openings(p: &Project, tan: f64, along_x: Option<bool>) -> i64 {
    let order = levels_in_order(p);
    let Some(top) = order.last() else {
        return i64::MAX;
    };
    let under = |id: &WalId| {
        let w = p.arch.walls.iter().find(|w| &w.id == id);
        w.filter(|w| w.external && w.level == top.id)
            .and_then(wall_line)
            .is_some_and(|l| along_x.is_none_or(|x| l.along_x == x))
    };
    let openings = p.arch.openings.iter().filter(|o| under(&o.host));
    let Some(head) = openings.map(|o| o.head_mm.0).max() else {
        return i64::MAX;
    };
    let rules = &roof_rules().eaves;
    let room = top.height_mm.0 - head - rules.over_openings_mm;
    ((room as f64 / tan) as i64).div_euclid(rules.step_mm) * rules.step_mm
}

// ---------------------------------------------------------------- the roof

/// The roof over the outline `fp` of the plan of `p`.
pub fn place(p: &Project, fp: &Rect) -> Option<Built> {
    let kind = kind_for(p);
    let data = roof_rules().of(kind);
    let wished = p.brief.roof.as_ref();
    let slope = match kind {
        RoofKind::Flat => 0.0,
        _ => wished
            .and_then(|w| w.value.slope_deg)
            .map_or(data.slope_deg, |d| d.0),
    };
    let id = RofId::new(p.meta.next_id.get("rof").copied().unwrap_or(1).max(1));
    if kind == RoofKind::Flat || slope == 0.0 {
        let of = |o: i64| Some(crate::build::rect_contour(&fp.grow(o)));
        let o = within_plot(p, data.overhang_mm, of);
        return flat(p, of(o)?, o, data, id);
    }
    match kind {
        RoofKind::Gable | RoofKind::Hip => pitched(p, fp, kind, slope, data, id),
        _ => shed(p, fp, slope, data, id),
    }
}

/// The overhang of a flat or shed roof: `usual`, shorter only where the roof of that
/// overhang, `outline`, would go over the boundary of the plot.
fn within_plot(
    p: &Project,
    usual: i64,
    outline: impl Fn(i64) -> Option<Vec<sikkatu_model::Xy>>,
) -> i64 {
    let Some(plot) = p.site.boundary.as_ref().map(|b| poly(&b.value)) else {
        return usual;
    };
    let over = |o: i64| {
        let beyond = sikkatu_geom::difference(&poly(&outline(o)?), &plot).ok()?;
        (beyond.area() > 0).then_some(Short::Boundary)
    };
    longest(usual, over).0
}

/// The roof again over the plan of `p` as an edit left it (PR 3.14), the way the
/// generator roofs a plan: over the outline of the highest storey, the roof the brief
/// asks for when that outline is a rectangle ([`place`]), a flat one otherwise
/// ([`place_outline`]). It keeps the id and the origin of `old`.
pub fn refit(p: &Project, old: &Roof) -> Option<Built> {
    let order = levels_in_order(p);
    let top = order.last()?;
    // With the opening over a room two storeys high below it (PR 3.15).
    let voids: Vec<Vec<sikkatu_model::Xy>> = crate::build::void_contours(p, &top.id);
    let rooms: Vec<&[sikkatu_model::Xy]> = p
        .arch
        .spaces
        .iter()
        .filter(|s| s.level == top.id)
        .map(|s| s.contour.as_slice())
        .chain(voids.iter().map(Vec::as_slice))
        .collect();
    let xs = rooms.iter().flat_map(|c| c.iter().map(|v| v.0 .0));
    let ys = rooms.iter().flat_map(|c| c.iter().map(|v| v.1 .0));
    let fp = Rect::new(xs.clone().min()?, ys.clone().min()?, xs.max()?, ys.max()?);
    let area: i128 = rooms.iter().map(|c| poly(c).area()).sum();
    let mut built = if area == fp.area() {
        place(p, &fp)?
    } else {
        place_outline(p, &crate::sketch::outline_of(&rooms)?)?
    };
    built.roof.id = old.id.clone();
    built.roof.origin = old.origin.clone();
    Some(built)
}

/// The top of the walls of the highest storey.
fn top_of(p: &Project) -> Option<i64> {
    let order = levels_in_order(p);
    let top = order.last()?;
    Some(top.elevation_mm.0 + top.height_mm.0)
}

/// A roof of `shape` on the walls of the highest storey, the outside ones raised to its
/// underside.
fn over_walls(
    p: &Project,
    shape: &Shape,
    kind: RoofKind,
    slope: f64,
    overhang: i64,
    data: RoofData,
    id: RofId,
) -> Option<Built> {
    let order = levels_in_order(p);
    let top = order.last()?;
    let height = top.height_mm.0;
    let outside = p.arch.walls.iter();
    let outside = outside.filter(|w| w.level == top.id && w.external && wall_line(w).is_some());
    let raised = outside.filter_map(|w| {
        let (a, b) = ((w.a.0 .0, w.a.1 .0), (w.b.0 .0, w.b.1 .0));
        let (ha, hb) = (height + shape.rise(a), height + shape.rise(b));
        let bend = |(t, q)| Bend {
            at_mm: Mm(t),
            height_mm: Mm(height + shape.rise(q)),
        };
        let bends: Vec<Bend> = shape.bends(a, b).into_iter().map(bend).collect();
        let level = ha == w.height_mm.0 && hb == ha && bends.is_empty();
        (!level).then(|| Raised {
            id: w.id.clone(),
            height: Mm(ha),
            height_b: (hb != ha).then_some(Mm(hb)),
            bends,
        })
    });
    Some(Built {
        roof: Roof {
            id,
            kind,
            slope_deg: Deg(slope),
            overhang_mm: Mm(overhang),
            thickness_mm: Some(Mm(data.thickness_mm)),
            planes: shape.planes(top_of(p)?),
            origin: None,
        },
        raised: raised.collect(),
        pitched_later: false,
        said: String::new(),
    })
}

/// A shed roof: across the short side; the high edge on the side whose outward normal
/// points the most to the north (north is +y turned by the angle of the site).
fn shed(p: &Project, fp: &Rect, slope: f64, data: RoofData, id: RofId) -> Option<Built> {
    let t =
        p.site.north_angle_deg.as_ref().map_or(0.0, |a| a.value.0) / 180.0 * core::f64::consts::PI;
    let (nx, ny) = (-libm::sin(t), libm::cos(t));
    let along_y = fp.height() <= fp.width();
    let up = if along_y { ny >= 0.0 } else { nx >= 0.0 };
    let of = |o: i64| Some(crate::build::rect_contour(&fp.grow(o)));
    let o = within_plot(p, data.overhang_mm, of);
    let shape = Shape::shed(fp, o, slope, along_y, up);
    over_walls(p, &shape, RoofKind::Shed, slope, o, data, id)
}

/// A gable or a hip roof.
fn pitched(
    p: &Project,
    fp: &Rect,
    kind: RoofKind,
    slope: f64,
    data: RoofData,
    id: RofId,
) -> Option<Built> {
    let rules = roof_rules();
    let land = Land::of(p, rules.eaves.to_boundary_mm);
    let usual = data.overhang_mm;
    let of = |along_x| overhang(p, &land, fp, (kind, along_x), (usual, tangent(slope)));
    let (long, short) = (fp.width().max(fp.height()), fp.width().min(fp.height()));
    let mut along_x = fp.width() >= fp.height();
    if kind == RoofKind::Gable && (long - short) as f64 <= rules.square_share * long as f64 {
        // Either way will do for the rafters: the longer eaves, the ridge nearer to east
        // and west.
        let north = p.site.north_angle_deg.as_ref().map(|a| a.value.0);
        let sunny = |x: bool| {
            let line = if x {
                Rect::new(0, 0, 2, 1)
            } else {
                Rect::new(0, 0, 1, 2)
            };
            north.map_or(0, |n| (east_west(&line, n) * 1e3).round() as i64)
        };
        let good = |x: bool| (of(x).0.eaves, sunny(x));
        if good(!along_x) > good(along_x) {
            along_x = !along_x;
        }
    }
    let (o, why) = of(along_x);
    let shape = match kind {
        RoofKind::Hip => Shape::hip(fp, o.eaves, slope),
        _ => Shape::gable(fp, o, slope, along_x),
    };
    let mut built = over_walls(p, &shape, kind, slope, o.eaves, data, id)?;
    built.said = say(p, &built.roof, fp, along_x, o, usual, why);
    Some(built)
}

/// What the user is told of the roof: where its ridge runs and how high, how much there is
/// to cover, what may be laid on it, and why its eaves are short.
fn say(
    p: &Project,
    roof: &Roof,
    fp: &Rect,
    along_x: bool,
    o: Overhang,
    usual: i64,
    why: Option<Short>,
) -> String {
    let t = &plan_texts().roof;
    let slopes = slopes_of(roof);
    let m = measure(&slopes);
    let long = slopes.first().map_or(1.0, Slope::long);
    let floor = levels_in_order(p).first().map_or(0, |l| l.elevation_mm.0);
    let top = m.high_mm + roof.thickness_or_default().0 as f64 * long - floor as f64;
    let face = plan_rules().wall_external_mm / 2;
    let metres = |mm: i64| num(mm as f64 / 1000.0);
    let deg = num(roof.slope_deg.0);
    let side = match (roof.kind, along_x) {
        (RoofKind::Hip, _) => fp.width().max(fp.height()),
        (_, true) => fp.width(),
        (_, false) => fp.height(),
    };
    let first = if m.ridge_mm > 0.0 { &t.ridge } else { &t.peak };
    let mut out = fill(
        first,
        &[
            ("side", metres(side)),
            ("top", num((top / 100.0).round() / 10.0)),
            ("area", num((m.area_mm2 / 1e6).round())),
            ("eaves", metres(o.eaves - face)),
        ],
    );
    let mut more = |text: String| {
        out.push(' ');
        out.push_str(&text);
    };
    if o.rake != o.eaves {
        more(fill(&t.rake, &[("rake", metres(o.rake - face))]));
    }
    if let Some(why) = why {
        let key = match why {
            Short::Boundary => "boundary",
            Short::Setback => "setback",
            Short::Openings => "openings",
        };
        let text = t.short.get(key).map_or("", String::as_str);
        more(fill(text, &[("usual", metres(usual - face))]));
    }
    let covers = roof_rules().cover(roof.slope_deg.0);
    let text = t.covers.get(covers).map_or("", String::as_str);
    more(fill(text, &[("deg", deg)]));
    out
}

/// The roof over an outline that is not a rectangle (an L-shaped house drawn by its
/// owner): flat, over the outline set out by the overhang of a flat roof all round; a
/// pitched roof over such an outline comes with the next part of PR 5.7, and the answer
/// says so (`pitched_later` unless the brief asked for a flat roof). `outline` runs around
/// the lowest storey by the axes of its outside walls; every side is along x or y.
pub fn place_outline(p: &Project, outline: &[sikkatu_model::Xy]) -> Option<Built> {
    let data = roof_rules().of(RoofKind::Flat);
    let id = RofId::new(p.meta.next_id.get("rof").copied().unwrap_or(1).max(1));
    let of = |o: i64| over_outline(outline, o);
    let o = within_plot(p, data.overhang_mm, of);
    let mut built = flat(p, of(o)?, o, data, id)?;
    built.pitched_later = kind_for(p) != RoofKind::Flat;
    Some(built)
}

/// A flat roof of the outline `contour` on the walls of the highest storey.
fn flat(
    p: &Project,
    contour: Vec<sikkatu_model::Xy>,
    o: i64,
    data: RoofData,
    id: RofId,
) -> Option<Built> {
    let z_top = top_of(p)?;
    let corner = |c: &sikkatu_model::Xy| Xyz::new(c.0 .0, c.1 .0, z_top);
    let points = contour.iter().map(corner).collect();
    Some(Built {
        roof: Roof {
            id,
            kind: RoofKind::Flat,
            slope_deg: Deg(0.0),
            overhang_mm: Mm(o),
            thickness_mm: Some(Mm(data.thickness_mm)),
            planes: vec![RoofPlane { points }],
            origin: None,
        },
        raised: Vec::new(),
        pitched_later: false,
        said: String::new(),
    })
}

/// The contour of a roof over `outline` set out by the overhang `o` all round.
fn over_outline(outline: &[sikkatu_model::Xy], o: i64) -> Option<Vec<sikkatu_model::Xy>> {
    let pts: Vec<sikkatu_geom::Pt> = outline
        .iter()
        .map(|v| sikkatu_geom::Pt::new(v.0 .0, v.1 .0))
        .collect();
    let ring = sikkatu_geom::Poly::new(pts).to_ccw();
    let ring = ring.points();
    let n = ring.len();
    if n < 4 {
        return None;
    }
    // Each side moves out by the overhang: counterclockwise the outside is on the right.
    let moved: Vec<(bool, i64)> = (0..n)
        .map(|i| {
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            if a.y == b.y {
                (true, if b.x > a.x { a.y - o } else { a.y + o })
            } else {
                (false, if b.y > a.y { a.x + o } else { a.x - o })
            }
        })
        .collect();
    let mut corners = Vec::new();
    for i in 0..n {
        // Corner i lies between side i - 1 and side i.
        let (prev, here) = (moved[(i + n - 1) % n], moved[i]);
        let (x, y) = match (prev.0, here.0) {
            (true, false) => (here.1, prev.1),
            (false, true) => (prev.1, here.1),
            _ => return None,
        };
        corners.push(sikkatu_geom::Pt::new(x, y));
    }
    // A notch narrower than twice the overhang closes up: the sides moved out cross. The
    // outline of the rooms grown by the overhang cell by cell is the roof then (PR 3.14).
    let moved_ring = sikkatu_geom::Poly::new(corners.clone());
    let sound = (0..n).all(|i| corners[i] != corners[(i + 1) % n])
        && moved_ring.is_ccw()
        && !moved_ring.self_intersects();
    if !sound {
        corners = grown(ring, o)?;
    }
    let corners = corners.iter().map(|c| sikkatu_model::Xy::new(c.x, c.y));
    Some(corners.collect())
}

/// The outline `ring` grown by `o` all round: the union of its cells, each grown by `o`.
fn grown(ring: &[sikkatu_geom::Pt], o: i64) -> Option<Vec<sikkatu_geom::Pt>> {
    let poly = sikkatu_geom::Poly::new(ring.to_vec());
    let ras = sikkatu_geom::ortho::Raster::new(&[&poly], &[]);
    let mask = ras.mask(&poly);
    let cells: Vec<Vec<sikkatu_model::Xy>> = mask
        .iter()
        .enumerate()
        .filter(|(_, on)| **on)
        .map(|(k, _)| {
            let c = ras.cell(k);
            let r = Rect::new(c.x0 - o, c.y0 - o, c.x1 + o, c.y1 + o);
            crate::build::rect_contour(&r)
        })
        .collect();
    let refs: Vec<&[sikkatu_model::Xy]> = cells.iter().map(|c| c.as_slice()).collect();
    let out = crate::sketch::outline_of(&refs)?;
    Some(
        out.iter()
            .map(|v| sikkatu_geom::Pt::new(v.0 .0, v.1 .0))
            .collect(),
    )
}
