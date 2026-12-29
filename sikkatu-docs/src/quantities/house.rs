// SPDX-License-Identifier: AGPL-3.0-or-later
//! What of a house is no concrete of its frame: its floor areas and rooms, its walls with their
//! layers, its doors and windows, its piles and its roof.

use std::collections::BTreeMap;

use sikkatu_geom::ortho::{Raster, Rect};
use sikkatu_model::design::Design;
use sikkatu_model::extent::{wall_left, Piece};
use sikkatu_model::facade::{skins, type_of};
use sikkatu_model::program::{kind_data, UseClass};
use sikkatu_model::roof::{edges, slopes_of, EdgeKind};
use sikkatu_model::terrace::parapet_of;
use sikkatu_model::units::poly;
use sikkatu_model::walls::LayerOf;
use sikkatu_model::{
    cmp_ids, Level, MatId, Opening, OpeningKind, OpeningMaterial, Operation, Project, RoofKind,
    Space, Wall, WallType,
};

use super::cast::{parts, Sort};
use super::frame::{section_of, M2, M3};
use super::table::{Cell, Table, Unit};
use super::words::mark;

/// The storeys from the lowest.
pub fn levels(p: &Project) -> Vec<&Level> {
    let mut all: Vec<&Level> = p.levels.iter().collect();
    all.sort_by_key(|l| l.elevation_mm.0);
    all
}

/// The area rectangles cover together, mm2.
fn covered(of: &[Rect], but: &[Rect]) -> f64 {
    let polys: Vec<_> = of.iter().chain(but).map(Rect::poly).collect();
    let raster = Raster::new(&polys.iter().collect::<Vec<_>>(), &[]);
    let (yes, no) = polys.split_at(of.len());
    let masks = |all: &[sikkatu_geom::Poly]| {
        let mut out = raster.empty();
        for p in all {
            let here = raster.mask(p);
            out.iter_mut().zip(here).for_each(|(o, h)| *o |= h);
        }
        out
    };
    let (yes, no) = (masks(yes), masks(no));
    let left = yes.iter().zip(no).map(|(y, n)| *y && !n).collect();
    raster.area(&left) as f64
}

/// The floor of a storey.
#[derive(Clone, Debug)]
pub struct Storey<'p> {
    pub level: &'p Level,
    /// Within the outer faces of its walls with all that covers them, and within the inner ones,
    /// m2.
    pub outside_m2: f64,
    pub inside_m2: f64,
    /// Its rooms by what they are for, between the faces of the walls.
    pub rooms: BTreeMap<UseClass, f64>,
}

impl Storey<'_> {
    /// All of its rooms that have walls.
    pub fn rooms_m2(&self) -> f64 {
        let closed = self.rooms.iter().filter(|(k, _)| **k != UseClass::Open);
        closed.map(|(_, v)| v).sum()
    }
}

fn use_of(s: &Space) -> UseClass {
    kind_data(s.kind).use_class
}

/// The floors of a house from the lowest.
pub fn storeys(p: &Project) -> Vec<Storey<'_>> {
    let one = |level| {
        let l: &Level = level;
        let spaces: Vec<&Space> = p.arch.spaces.iter().filter(|s| s.level == l.id).collect();
        let mut rooms: BTreeMap<UseClass, f64> = BTreeMap::new();
        for s in &spaces {
            *rooms.entry(use_of(s)).or_default() += s.net_area_m2.0;
        }
        let closed = spaces.iter().filter(|s| use_of(s) != UseClass::Open);
        // The contours of rooms go along the axes of their walls.
        let axes: Vec<Rect> = closed.flat_map(|s| parts(&poly(&s.contour), &[])).collect();
        let outer: Vec<(&Wall, &WallType)> = p
            .arch
            .walls
            .iter()
            .filter(|w| w.level == l.id && w.external && parapet_of(p, w).is_none())
            .filter_map(|w| Some((w, type_of(p, w)?)))
            .collect();
        let out = outer.iter().map(|(_, t)| t.out_mm()).max().unwrap_or(0);
        let grown: Vec<Rect> = axes.iter().map(|r| r.grow(out)).collect();
        // A strip as wide as the inner part of the wall, on into the corners.
        let strips: Vec<Rect> = outer
            .iter()
            .map(|(w, t)| {
                let half = t.faces()[0].round() as i64;
                let (a, b) = ((w.a.0 .0, w.a.1 .0), (w.b.0 .0, w.b.1 .0));
                Rect::new(a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1)).grow(half)
            })
            .collect();
        Storey {
            level: l,
            outside_m2: covered(&grown, &[]) / M2,
            inside_m2: covered(&axes, &strips) / M2,
            rooms,
        }
    };
    levels(p).into_iter().map(one).collect()
}

/// `areas`: the floor of every storey.
pub fn areas(p: &Project) -> Table {
    let mut t = Table::new(
        "areas",
        &["level", "gfa_m2", "inside_m2", "nufa_m2", "efficiency"],
    );
    let uses = UseClass::ALL.map(|u| format!("{}_m2", u.as_str()));
    t.columns
        .extend(uses.iter().map(|k| super::table::Column::from(k.as_str())));
    let row = |of: Cell, all: &[&Storey]| {
        let sum = |f: &dyn Fn(&Storey) -> f64| all.iter().map(|s| f(s)).sum::<f64>();
        let (gfa, nufa) = (sum(&|s| s.outside_m2), sum(&|s| s.rooms_m2()));
        let mut row = vec![
            of,
            Cell::Real(gfa, Unit::M2),
            Cell::Real(sum(&|s| s.inside_m2), Unit::M2),
            Cell::Real(nufa, Unit::M2),
            Cell::Real(if gfa > 0.0 { nufa / gfa } else { 0.0 }, Unit::Share),
        ];
        row.extend(UseClass::ALL.map(|u| {
            let m2 = sum(&|s| s.rooms.get(&u).copied().unwrap_or(0.0));
            Cell::Real(m2, Unit::M2)
        }));
        row
    };
    let all = storeys(p);
    for s in &all {
        t.put(row(Cell::text(&s.level.name), &[s]));
    }
    t.sums.push(row(
        Cell::word("sums", "all"),
        &all.iter().collect::<Vec<_>>(),
    ));
    t
}

/// `rooms`: every room.
pub fn rooms(p: &Project) -> Table {
    let mut t = Table::new(
        "rooms",
        &["room", "name", "use", "level", "area_m2", "floor_z_mm"],
    );
    for l in levels(p) {
        let mut own: Vec<&Space> = p.arch.spaces.iter().filter(|s| s.level == l.id).collect();
        own.sort_by(|a, b| cmp_ids(a.id.as_str(), b.id.as_str()));
        for s in own {
            t.put(vec![
                Cell::text(s.id.as_str()),
                Cell::text(&s.name),
                Cell::word("uses", use_of(s).as_str()),
                Cell::text(&l.name),
                Cell::Real(s.net_area_m2.0, Unit::M2),
                Cell::Whole(l.elevation_mm.0),
            ]);
        }
    }
    let all = Cell::Real(t.total("area_m2"), Unit::M2);
    t.sum(Cell::word("sums", "all"), &[("area_m2", all)]);
    t
}

/// How much of a piece of a wall lies in a rectangle of its side, mm2: along from and to, and from
/// what height to what.
fn within(q: &Piece, [from, to, low, high]: [f64; 4]) -> f64 {
    let (a, b) = (from.max(q.from_mm), to.min(q.to_mm));
    let low = low.max(q.base_mm as f64);
    if b <= a || high <= low {
        return 0.0;
    }
    let long = q.to_mm - q.from_mm;
    let turn = (q.height_to_mm - q.height_mm) as f64 / long;
    let top = |u: f64| q.height_mm as f64 + turn * (u - q.from_mm);
    // Where its top passes the two heights.
    let mut at = vec![a, b];
    if turn != 0.0 {
        let cross = [low, high].map(|z| q.from_mm + (z - q.height_mm as f64) / turn);
        at.extend(cross.into_iter().filter(|u| a < *u && *u < b));
    }
    at.sort_by(f64::total_cmp);
    let one = |w: &[f64]| (w[1] - w[0]) * (top((w[0] + w[1]) / 2.0).min(high) - low).max(0.0);
    at.windows(2).map(one).sum()
}

/// The side of a wall between the columns and under the beams, mm2: all of it, and what of that
/// its doors and windows take.
pub fn side(p: &Project, w: &Wall) -> [f64; 2] {
    let left = wall_left(p, w);
    let whole = [f64::MIN, f64::MAX, f64::MIN, f64::MAX];
    let all = left.iter().map(|q| within(q, whole)).sum();
    let open = p.arch.openings.iter().filter(|o| o.host == w.id);
    let open = open.map(|o| {
        let from = o.offset_mm.0;
        let hole = [from, from + o.width_mm.0, o.sill_mm.0, o.head_mm.0].map(|v| v as f64);
        left.iter().map(|q| within(q, hole)).sum::<f64>()
    });
    [all, open.sum()]
}

/// What a layer of a wall is.
fn layer_key(of: Option<LayerOf>) -> &'static str {
    match of {
        None => "core",
        Some(LayerOf::Insulation) => "insulation",
        Some(LayerOf::Air) => "air",
        Some(LayerOf::Facing) => "facing",
    }
}

/// So much of a layer of one type of walls.
#[derive(Clone, Debug)]
pub struct Covered<'p> {
    pub ty: &'p WallType,
    /// None of the wall itself.
    pub of: Option<LayerOf>,
    pub material: Option<&'p MatId>,
    pub mm: i64,
    pub gross_m2: f64,
    pub open_m2: f64,
    pub m3: f64,
}

/// The walls of a house by their types, each with its layers from the inside out. A parapet of a
/// terrace is concrete of the frame: only what covers it is here.
pub fn covered_walls(p: &Project) -> Vec<Covered<'_>> {
    let mut out = Vec::new();
    let skins = skins(p);
    for ty in &p.lib.wall_types {
        let own: Vec<&Wall> = p
            .arch
            .walls
            .iter()
            .filter(|w| w.wall_type == ty.id)
            .collect();
        if own.is_empty() {
            continue;
        }
        let built = own.iter().filter(|w| parapet_of(p, w).is_none());
        let sides: Vec<[f64; 2]> = built.map(|w| side(p, w)).collect();
        let sum = |k: usize| sides.iter().map(|s| s[k]).sum::<f64>();
        let (gross, open) = (sum(0), sum(1));
        if !sides.is_empty() {
            out.push(Covered {
                ty,
                of: None,
                material: Some(&ty.material),
                mm: ty.thickness_mm.0,
                gross_m2: gross / M2,
                open_m2: open / M2,
                m3: (gross - open) * ty.thickness_mm.0 as f64 / M3,
            });
        }
        for (at, l) in ty
            .outside
            .iter()
            .enumerate()
            .filter(|(_, l)| l.of != LayerOf::Air)
        {
            let here = skins
                .iter()
                .filter(|s| s.wall.wall_type == ty.id && s.at == at);
            let (mut net, mut open, mut mm3) = (0.0, 0.0, 0.0);
            for s in here {
                let holes = s.holes.iter().map(|h| (h[1] - h[0]) * (h[3] - h[2]));
                net += s.area();
                open += holes.sum::<f64>();
                // Insulation goes round the columns and fills what is before a narrow beam.
                mm3 += match l.of {
                    LayerOf::Insulation => s.slabs(p).iter().map(slab_mm3).sum::<f64>(),
                    _ => s.area() * l.thickness_mm.0 as f64,
                };
            }
            out.push(Covered {
                ty,
                of: Some(l.of),
                material: l.material.as_ref(),
                mm: l.thickness_mm.0,
                gross_m2: (net + open) / M2,
                open_m2: open / M2,
                m3: mm3 / M3,
            });
        }
    }
    out
}

fn slab_mm3(s: &sikkatu_model::facade::Slab) -> f64 {
    let ring = |r: &[(i64, i64)]| {
        let points = r.iter().map(|(x, y)| sikkatu_geom::Pt::new(*x, *y));
        sikkatu_geom::Poly::new(points.collect()).area() as f64
    };
    let one = |(outer, holes): &(
        sikkatu_model::extent::Ring,
        Vec<sikkatu_model::extent::Ring>,
    )| { ring(outer) - holes.iter().map(|h| ring(h)).sum::<f64>() };
    s.parts.iter().map(one).sum::<f64>() * (s.out[1] - s.out[0])
}

/// `walls`: what every type of walls takes, layer by layer.
pub fn walls(p: &Project) -> Table {
    let mut t = Table::new(
        "walls",
        &[
            "type",
            "name",
            "layer",
            "material",
            "thickness_mm",
            "gross_m2",
            "openings_m2",
            "net_m2",
            "volume_m3",
        ],
    );
    for c in covered_walls(p) {
        let of = c
            .material
            .and_then(|id| p.lib.materials.iter().find(|m| &m.id == id));
        t.put(vec![
            Cell::text(c.ty.id.as_str()),
            Cell::text(&c.ty.name),
            Cell::word("layers", layer_key(c.of)),
            of.map_or(Cell::None, |m| Cell::text(&m.grade)),
            Cell::Whole(c.mm),
            Cell::Real(c.gross_m2, Unit::M2),
            Cell::Real(c.open_m2, Unit::M2),
            Cell::Real(c.gross_m2 - c.open_m2, Unit::M2),
            Cell::Real(c.m3, Unit::M3),
        ]);
    }
    t
}

/// Doors and windows that are alike, in one storey.
pub struct Openings<'p> {
    pub ty: Option<&'p sikkatu_model::OpeningType>,
    pub kind: OpeningKind,
    /// The width, the height, the sill.
    pub mm: [i64; 3],
    pub level: &'p Level,
    pub n: usize,
}

/// The doors and windows of a house by their types and storeys.
pub fn openings_of(p: &Project) -> Vec<Openings<'_>> {
    let mut out: Vec<Openings> = Vec::new();
    for level in levels(p) {
        let of = |o: &&Opening| {
            let host = p.arch.walls.iter().find(|w| w.id == o.host);
            host.is_some_and(|w| w.level == level.id)
        };
        let mut own: Vec<Openings> = Vec::new();
        for o in p.arch.openings.iter().filter(of) {
            let ty = p.lib.opening_types.iter().find(|t| t.id == o.opening_type);
            let mm = [o.width_mm.0, o.head_mm.0 - o.sill_mm.0, o.sill_mm.0];
            let same = |q: &&mut Openings| {
                q.ty.map(|t| &t.id) == ty.map(|t| &t.id) && q.mm == mm && q.kind == o.kind
            };
            match own.iter_mut().find(same) {
                Some(q) => q.n += 1,
                None => own.push(Openings {
                    ty,
                    kind: o.kind,
                    mm,
                    level,
                    n: 1,
                }),
            }
        }
        own.sort_by_key(|q| {
            (
                q.kind == OpeningKind::Window,
                q.ty.map(|t| t.id.number()),
                q.mm,
            )
        });
        out.extend(own);
    }
    out
}

pub fn opening_key(k: OpeningKind) -> &'static str {
    match k {
        OpeningKind::Door => "door",
        OpeningKind::Window => "window",
    }
}

/// `openings`: what to order of doors and windows.
pub fn openings(p: &Project) -> Table {
    let mut t = Table::new(
        "openings",
        &[
            "type",
            "name",
            "kind",
            "opens",
            "material",
            "width_mm",
            "height_mm",
            "sill_mm",
            "level",
            "count",
            "area_m2",
        ],
    );
    for q in openings_of(p) {
        let opens = q.ty.map(|t| match t.operation_or_default() {
            Operation::Hinged => "hinged",
            Operation::Sliding => "sliding",
            Operation::LiftSlide => "lift_slide",
            Operation::Fixed => "fixed",
        });
        let of = q.ty.and_then(|t| t.material).map(|m| match m {
            OpeningMaterial::Aluminium => "aluminium",
            OpeningMaterial::Pvc => "pvc",
            OpeningMaterial::Wood => "wood",
        });
        let word =
            |kind, key: Option<&'static str>| key.map_or(Cell::None, |k| Cell::word(kind, k));
        let [w, h, sill] = q.mm;
        t.put(vec![
            q.ty.map_or(Cell::None, |t| Cell::text(t.id.as_str())),
            q.ty.map_or(Cell::None, |t| Cell::text(&t.name)),
            Cell::word("openings", opening_key(q.kind)),
            word("opens", opens),
            word("frames", of),
            Cell::Whole(w),
            Cell::Whole(h),
            Cell::Whole(sill),
            Cell::text(&q.level.name),
            Cell::whole(q.n),
            Cell::Real((w * h) as f64 * q.n as f64 / M2, Unit::M2),
        ]);
    }
    let cells = [
        ("count", Cell::whole(t.total("count") as i64)),
        ("area_m2", Cell::Real(t.total("area_m2"), Unit::M2)),
    ];
    t.sum(Cell::word("sums", "all"), &cells);
    t
}

/// `piles`: every pile, what it bears by the design and what the ground lets it bear.
pub fn piles(p: &Project, design: Option<&Design>) -> Table {
    let mut t = Table::new(
        "piles",
        &[
            "mark",
            "id",
            "x_mm",
            "y_mm",
            "head_z_mm",
            "length_mm",
            "section",
            "load_kn",
            "capacity_kn",
            "used",
            "volume_m3",
        ],
    );
    let mut all: Vec<_> = p.structure.piles.iter().collect();
    all.sort_by(|a, b| cmp_ids(a.id.as_str(), b.id.as_str()));
    for q in all {
        let stands = design.and_then(|d| d.piles.iter().find(|s| s.id == q.id));
        let real = |v: Option<f64>, u| v.map_or(Cell::None, |v| Cell::Real(v, u));
        let (kn, most) = (stands.map(|s| s.kn.0), q.allow_kn.map(|v| v.0));
        let used = kn.zip(most).filter(|(_, m)| *m > 0.0).map(|(k, m)| k / m);
        let section = section_of(p, Sort::Pile, q.id.as_str());
        let sides: Vec<f64> = section
            .split('\u{d7}')
            .filter_map(|v| v.parse().ok())
            .collect();
        let area: f64 = sides.iter().product();
        t.put(vec![
            stands.map_or(Cell::None, |s| Cell::text(mark("pile", s.mark))),
            Cell::text(q.id.as_str()),
            Cell::Whole(q.x_mm.0),
            Cell::Whole(q.y_mm.0),
            Cell::Whole(q.head_z_mm.0),
            Cell::Whole(q.length_mm.0),
            Cell::text(section),
            real(kn, Unit::Kn),
            real(most, Unit::Kn),
            real(used, Unit::Share),
            Cell::Real(area * q.length_mm.0 as f64 / M3, Unit::M3),
        ]);
    }
    let all = Cell::Real(t.total("volume_m3"), Unit::M3);
    if !t.rows.is_empty() {
        t.sum(Cell::word("sums", "all"), &[("volume_m3", all)]);
    }
    t
}

/// `roof`: every plane of the roofs along its slope, with the edges it alone has; under them those
/// two planes share, once.
pub fn roof(p: &Project) -> Table {
    let mut t = Table::new(
        "roof",
        &[
            "roof",
            "kind",
            "plane",
            "area_m2",
            "slope_deg",
            "eave_m",
            "rake_m",
            "top_m",
            "ridge_m",
            "hip_m",
            "valley_m",
            "break_m",
        ],
    );
    let keys = [
        (EdgeKind::Eaves, "eave_m"),
        (EdgeKind::Rake, "rake_m"),
        (EdgeKind::Top, "top_m"),
        (EdgeKind::Ridge, "ridge_m"),
        (EdgeKind::Hip, "hip_m"),
        (EdgeKind::Valley, "valley_m"),
        (EdgeKind::Break, "break_m"),
    ];
    for r in &p.arch.roofs {
        let slopes = slopes_of(r);
        let edges = edges(&slopes);
        let long = |kind: EdgeKind, plane: Option<usize>| -> f64 {
            let of = edges.iter().filter(|e| e.kind == kind);
            let of = of.filter(|e| plane.is_none_or(|p| e.plane == p));
            of.map(|e| e.length_mm()).sum::<f64>() / 1000.0
        };
        let kind = match r.kind {
            RoofKind::Flat => "flat",
            RoofKind::Shed => "shed",
            RoofKind::Gable => "gable",
            RoofKind::Hip => "hip",
        };
        for (i, s) in slopes.iter().enumerate() {
            let own = |kind| match long(kind, Some(i)) {
                v if v > 0.0 => Cell::Real(v, Unit::M),
                _ => Cell::None,
            };
            t.put(vec![
                Cell::text(r.id.as_str()),
                Cell::word("roofs", kind),
                Cell::whole(i + 1),
                Cell::Real(s.area_mm2() / M2, Unit::M2),
                Cell::Real(s.degrees(), Unit::Deg),
                own(EdgeKind::Eaves),
                own(EdgeKind::Rake),
                own(EdgeKind::Top),
                Cell::None,
                Cell::None,
                Cell::None,
                Cell::None,
            ]);
        }
        let area: f64 = slopes.iter().map(|s| s.area_mm2()).sum();
        let mut cells = vec![
            ("kind", Cell::text(r.id.as_str())),
            ("area_m2", Cell::Real(area / M2, Unit::M2)),
        ];
        for (kind, key) in keys {
            let v = long(kind, None);
            if v > 0.0 {
                cells.push((key, Cell::Real(v, Unit::M)));
            }
        }
        t.sum(Cell::word("sums", "all"), &cells);
    }
    t
}
