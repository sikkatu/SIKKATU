// SPDX-License-Identifier: AGPL-3.0-or-later
//! A house as its heat goes: the rooms with their faces, what lies behind each of them, the
//! windows, and the air that comes in and goes from room to room.
//!
//! All of it comes from the model. A wall is cut where the rooms on its two sides change; what
//! has a room on one side alone goes out. A floor lies over the rooms of the storey below, over
//! the air or on the ground; over a room is another one, a terrace or a slope of the roof. The
//! columns and beams in an outside wall are a wall of concrete beside that of blocks. What the
//! house itself keeps the sun from is found from the same walls, slopes and floors.
//!
//! What nobody has said is taken as it usually is ([`super::data`]), and told ([`Taken`]).

use std::collections::BTreeSet;

use serde::Serialize;
use sikkatu_geom::{intersection, without, Poly, Pt};
use sikkatu_model::roof::{slopes_of, Slope};
use sikkatu_model::walls::{made, LayerOf, Made};
use sikkatu_model::{
    facade, Level, Opening, OpeningKind, OpeningType, OpnId, Project, RoofKind, RoomKind, SlabKind,
    Source, Space, SpcId, Wall, Xy,
};

use super::balance::{Body, Draught, Net, Room, Side};
use super::data::{data, Data};
use super::glass::{Glass, Told};
use super::layers::Layer;
use super::shade::{Face, Piece, Seen};
use super::sky::{Facing, KELVIN, SIGMA};
use crate::vent::{coming_in, indoors, people, places, required_flows, Flow};
use sikkatu_model::mep::Tone;

/// What a part of the heat comes by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum By {
    /// The sun in the windows.
    Sun,
    /// The warm air behind the windows.
    Glass,
    Walls,
    Roof,
    Floor,
    People,
    Lamps,
    Things,
    /// The air that comes in from outside.
    Air,
    /// Rooms that are kept warmer than this one.
    Rooms,
}

impl By {
    pub const ALL: [By; 10] = [
        By::Sun,
        By::Glass,
        By::Walls,
        By::Roof,
        By::Floor,
        By::People,
        By::Lamps,
        By::Things,
        By::Air,
        By::Rooms,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            By::Sun => "sun",
            By::Glass => "glass",
            By::Walls => "walls",
            By::Roof => "roof",
            By::Floor => "floor",
            By::People => "people",
            By::Lamps => "lamps",
            By::Things => "things",
            By::Air => "air",
            By::Rooms => "rooms",
        }
    }
}

/// What nobody has said and the reckoning has taken as it usually is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Taken {
    /// How cool and how dry the rooms are.
    Indoor,
    /// How many people live there.
    People,
    /// What the walls are built of.
    Walls,
    /// The glass of the windows.
    Glass,
    /// How thick the insulation of the roof is.
    RoofInsulation,
    /// How dark the roof is.
    RoofTone,
    WallsTone,
}

/// A room with walls round it.
#[derive(Clone, Debug, PartialEq)]
pub struct RoomIn {
    pub id: SpcId,
    pub name: String,
    pub kind: RoomKind,
    /// The storey, from below.
    pub storey: usize,
    pub m2: f64,
    pub cooled: bool,
    pub t_c: f64,
    /// How many people it is for.
    pub places: u32,
    /// The air that comes into it from outside, m³/h.
    pub fresh_m3_h: f64,
}

/// How the weather meets a part of the house.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    /// None of what never sees the sun.
    pub face: Option<Face>,
    pub ways: Vec<Seen>,
    pub facing: Facing,
    /// The share of the sun it takes in.
    pub takes: f64,
    /// Whether it is as smooth as glass.
    pub smooth: bool,
    /// How much warmer than the air outside that behind a facing is, on the way to the facing.
    pub behind: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Out {
    Weather(Box<Shown>),
    Ground,
}

/// A body of the net that goes out and is no window.
#[derive(Clone, Debug, PartialEq)]
pub struct Skin {
    pub body: usize,
    pub by: By,
    pub out: Out,
}

/// A window, or a door of glass.
#[derive(Clone, Debug, PartialEq)]
pub struct Pane {
    pub body: usize,
    pub id: OpnId,
    pub room: usize,
    pub m2: f64,
    pub told: Told,
    pub glass: Glass,
    pub shown: Shown,
}

/// A face in a room, by the body it is of and which side of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Inner {
    pub body: usize,
    pub far: bool,
    pub m2: f64,
    /// The share of the light it takes in.
    pub takes: f64,
    pub floor: bool,
}

/// The house as the balance sees it. The air outside is the last layer of every body that goes
/// out; how it holds the heat up is set for each day.
#[derive(Clone, Debug, PartialEq)]
pub struct House {
    pub rooms: Vec<RoomIn>,
    pub net: Net,
    pub skins: Vec<Skin>,
    pub panes: Vec<Pane>,
    pub inner: Vec<Vec<Inner>>,
    /// How cool the house is kept, °C, and how damp its air may be, per cent.
    pub t_c: f64,
    pub rh_pct: f64,
    /// How many people live there.
    pub people: u32,
    pub taken: BTreeSet<Taken>,
    /// How much of the shell there is, m²: outside walls, windows, roof.
    pub m2: [f64; 3],
    /// What of the house can stand before the sun.
    pub pieces: Vec<Piece>,
}

/// Why a house has no balance.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NoHouse {
    /// There are no rooms.
    NoRooms,
    /// Nobody has said where the north is.
    NoNorth,
    /// None of its rooms is cooled.
    NoneCooled,
    /// The numbers of a window are of no window: its type.
    BadWindow(String),
}

/// What is known of the place, and parts to be put in place of those of the house: how much would
/// they save?
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Given {
    /// Whether it snows there: what nobody has said is taken as it usually is in such places.
    pub snow: bool,
    pub glass: Option<Told>,
    pub roof_mm: Option<f64>,
    pub light_roof: bool,
    pub light_walls: bool,
    /// So much insulation over the outside walls, mm.
    pub walls_mm: Option<f64>,
}

const MM: f64 = 1000.0;

fn poly(c: &[Xy]) -> Poly {
    Poly::new(c.iter().map(|p| Pt::new(p.0 .0, p.1 .0)).collect()).to_ccw()
}

/// The middle of a shape by its corners.
fn middle(p: &Poly) -> [f64; 2] {
    let n = p.len().max(1) as f64;
    let sum = p
        .points()
        .iter()
        .fold([0.0; 2], |s, q| [s[0] + q.x as f64, s[1] + q.y as f64]);
    [sum[0] / n, sum[1] / n]
}

fn m2(mm2: i128) -> f64 {
    mm2 as f64 / 1e6
}

/// A stretch of a wall between two places where the rooms beside it change, mm from its end `a`;
/// the rooms on its left and on its right as one goes to its end `b`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Stretch {
    from: f64,
    to: f64,
    left: Option<usize>,
    right: Option<usize>,
}

/// Where the sides of the rooms lie along the line of `a`-`b`: from and to, mm from `a`, the room
/// and whether it is on the left.
fn beside(a: Xy, b: Xy, rooms: &[(usize, Poly)]) -> Vec<(f64, f64, usize, bool)> {
    let (dx, dy) = ((b.0 .0 - a.0 .0) as f64, (b.1 .0 - a.1 .0) as f64);
    let len = (dx * dx + dy * dy).sqrt();
    let mut out = Vec::new();
    if len == 0.0 {
        return out;
    }
    let of = |p: Pt| {
        let (x, y) = ((p.x - a.0 .0) as f64, (p.y - a.1 .0) as f64);
        ((x * dx + y * dy) / len, (x * dy - y * dx) / len)
    };
    for (i, r) in rooms {
        for (p, q) in r.sides() {
            let ((tp, op), (tq, oq)) = (of(p), of(q));
            if op.abs() > 1.0 || oq.abs() > 1.0 || (tp - tq).abs() < 1.0 {
                continue;
            }
            // A contour goes round with its inside on the left.
            out.push((tp.min(tq), tp.max(tq), *i, tq > tp));
        }
    }
    out
}

fn stretches(w: &Wall, rooms: &[(usize, Poly)]) -> Vec<Stretch> {
    let len = w.length();
    let sides = beside(w.a, w.b, rooms);
    let mut at: Vec<f64> = sides.iter().flat_map(|s| [s.0, s.1]).collect();
    at.retain(|t| *t > 1.0 && *t < len - 1.0);
    at.extend([0.0, len]);
    at.sort_by(f64::total_cmp);
    at.dedup_by(|b, a| *b - *a < 1.0);
    at.windows(2)
        .map(|w| {
            let mid = (w[0] + w[1]) / 2.0;
            let on = |left: bool| {
                let here = sides.iter().find(|s| s.3 == left && s.0 < mid && mid < s.1);
                here.map(|s| s.2)
            };
            Stretch {
                from: w[0],
                to: w[1],
                left: on(true),
                right: on(false),
            }
        })
        .collect()
}

/// The area under the top of a wall between two places, mm².
fn under_top(w: &Wall, from: f64, to: f64) -> f64 {
    let mut at: Vec<f64> = w.top().iter().map(|q| q.0).collect();
    at.retain(|t| *t > from && *t < to);
    at.extend([from, to]);
    at.sort_by(f64::total_cmp);
    let piece = |p: &[f64]| (p[1] - p[0]) * (w.top_at(p[0]) + w.top_at(p[1])) / 2.0;
    at.windows(2).map(piece).sum()
}

/// The layers of a wall from the core outwards, the sun on it and what holds its facing.
struct Shell<'a> {
    d: &'a Data,
    made: Made,
    snow: bool,
    roof_mm: f64,
    roof: Option<f64>,
    walls: Option<f64>,
    more_mm: f64,
}

impl Shell<'_> {
    /// The coverings of an outside wall, and the air behind a facing on a frame if there is one.
    fn covers(&self, insulation_mm: Option<f64>) -> Vec<Layer> {
        let mut out = Vec::new();
        for l in self.made.outer.iter().skip(1) {
            match l.of {
                Some(LayerOf::Air) if self.made.held.is_some() => break,
                Some(LayerOf::Air) => out.push(Layer::bare(self.d.gap_m2k_w.v)),
                Some(LayerOf::Insulation) => {
                    let mm = insulation_mm.unwrap_or(l.mm as f64).max(0.0);
                    let part = Layer::of(mm, l.lambda_w_mk, l.density_kg_m3, self.d.heat_of(l.key));
                    out.push(part);
                }
                _ => out.push(Layer::of(
                    l.mm as f64,
                    l.lambda_w_mk.max(0.01),
                    l.density_kg_m3,
                    self.d.heat_of(l.key),
                )),
            }
        }
        out
    }

    /// The insulation that is tried on a wall, over its core.
    fn more(&self, layers: &mut Vec<Layer>) {
        if self.more_mm > 0.0 {
            layers.insert(1, self.stuff("insulation", self.more_mm));
        }
    }

    fn core(&self) -> Layer {
        let c = &self.made.outer[0];
        Layer::of(
            c.mm as f64,
            c.lambda_w_mk,
            c.density_kg_m3,
            self.d.heat_of(c.key),
        )
    }

    fn stuff(&self, key: &str, mm: f64) -> Layer {
        let s = self.d.stuff(key).expect("a layer of data/mep/loads.json");
        Layer::of(mm, s.lambda, s.density, s.heat)
    }

    fn wall_takes(&self) -> f64 {
        let facing = self
            .made
            .outer
            .iter()
            .find(|l| l.of == Some(LayerOf::Facing));
        self.walls
            .unwrap_or_else(|| self.d.wall_takes(facing.map(|l| l.key)))
    }

    /// The floor of a room from its face down to the concrete.
    fn floor(&self, kind: RoomKind) -> Vec<Layer> {
        let laid = sikkatu_norms::weights::weights().floor(kind);
        let of = |l: &sikkatu_norms::weights::Layer| {
            l.t_mm
                .filter(|_| self.d.stuff(&l.key).is_some())
                .map(|t| self.stuff(&l.key, t))
        };
        laid.layers.iter().filter_map(of).collect()
    }

    /// The boards under the concrete with the air over them, from the face up.
    fn ceiling(&self) -> Vec<Layer> {
        vec![self.stuff("gypsum", 12.5), Layer::bare(self.d.gap_m2k_w.v)]
    }

    /// The insulation of the roof; between rafters a part of it is timber.
    fn wool(&self, mm: f64, rafters: bool) -> Option<Layer> {
        let s = self
            .d
            .stuff("insulation")
            .expect("a layer of data/mep/loads.json");
        let t = self
            .d
            .stuff("timber")
            .expect("a layer of data/mep/loads.json");
        let part = if rafters { self.d.rafters.v } else { 0.0 };
        let of = |a: f64, b: f64| a * (1.0 - part) + b * part;
        (mm > 0.0).then(|| {
            Layer::of(
                mm,
                of(s.lambda, t.lambda),
                of(s.density, t.density),
                of(s.heat * s.density, t.heat * t.density) / of(s.density, t.density),
            )
        })
    }
}

/// Everything while it is put together.
struct Build<'a> {
    p: &'a Project,
    d: &'a Data,
    shell: Shell<'a>,
    levels: Vec<&'a Level>,
    rooms: Vec<RoomIn>,
    /// The rooms of each storey with their contours.
    storeys: Vec<Vec<(usize, Poly)>>,
    open: Vec<Vec<(RoomKind, Poly)>>,
    net: Net,
    skins: Vec<Skin>,
    panes: Vec<Pane>,
    inner: Vec<Vec<Inner>>,
    pieces: Vec<Piece>,
    /// The doors, the openings without a door and the stairs between rooms, with how easily air
    /// goes through each.
    ways: Vec<(usize, usize, f64)>,
    taken: BTreeSet<Taken>,
    m2: [f64; 3],
}

/// What a face in a room is.
#[derive(Clone, Copy, PartialEq)]
enum On {
    Wall,
    Floor,
    Ceiling,
}

impl Build<'_> {
    fn side(
        &mut self,
        body: usize,
        far: bool,
        room: usize,
        on: On,
        m2: f64,
        takes: Option<f64>,
    ) -> Side {
        let (air, own) = match on {
            On::Wall => (self.d.inside.air.wall, self.d.inside.absorbs.wall),
            On::Floor => (self.d.inside.air.floor, self.d.inside.absorbs.floor),
            On::Ceiling => (self.d.inside.air.ceiling, self.d.inside.absorbs.ceiling),
        };
        self.inner[room].push(Inner {
            body,
            far,
            m2,
            takes: takes.unwrap_or(own),
            floor: on == On::Floor,
        });
        Side {
            room,
            air,
            // Found when all the faces of the room are there.
            others: 0.0,
        }
    }

    /// Between two rooms, or within one.
    fn between(&mut self, near: (usize, On), far: (usize, On), m2: f64, layers: Vec<Layer>) {
        if m2 < 0.01 {
            return;
        }
        let body = self.net.bodies.len();
        let near = self.side(body, false, near.0, near.1, m2, None);
        let far = Some(self.side(body, true, far.0, far.1, m2, None));
        self.net.bodies.push(Body {
            m2,
            layers,
            near,
            far,
        });
    }

    /// Out of a room into the weather or the ground. The last layer is the air there.
    fn outward(&mut self, room: usize, on: On, m2: f64, mut layers: Vec<Layer>, by: By, out: Out) {
        if m2 < 0.01 {
            return;
        }
        let body = self.net.bodies.len();
        let near = self.side(body, false, room, on, m2, None);
        layers.push(Layer::bare(0.04));
        self.net.bodies.push(Body {
            m2,
            layers,
            near,
            far: None,
        });
        self.skins.push(Skin { body, by, out });
    }

    /// How a face meets the weather, with what of the house stands before it.
    fn shown(&self, face: Option<Face>, takes: f64, smooth: bool, behind: Option<f64>) -> Shown {
        let Some(face) = face else {
            // The underside of a floor: it sees the ground.
            return Shown {
                face: None,
                ways: Vec::new(),
                facing: Facing {
                    out: [0.0, 0.0, -1.0],
                    dome: 0.0,
                    horizon: 0.0,
                },
                takes: 0.0,
                smooth,
                behind: None,
            };
        };
        let ways = face.ways(&self.pieces);
        let [dome, horizon] = face.sees(&ways);
        Shown {
            facing: Facing {
                out: face.out,
                dome,
                horizon,
            },
            face: Some(face),
            ways,
            takes,
            smooth,
            behind,
        }
    }

    /// The walls, slopes and floors that can stand before a face, in metres.
    fn in_the_way(&mut self) {
        let p = self.p;
        for w in p.arch.walls.iter().filter(|w| w.external) {
            let Some(z) = self.levels.iter().find(|l| l.id == w.level) else {
                continue;
            };
            let z = z.elevation_mm.0 as f64;
            let len = w.length();
            let at = |t: f64| {
                let part = if len > 0.0 { t / len } else { 0.0 };
                let on = |a: i64, b: i64| (a as f64 + (b - a) as f64 * part) / MM;
                [on(w.a.0 .0, w.b.0 .0), on(w.a.1 .0, w.b.1 .0)]
            };
            for q in w.top().windows(2) {
                let (a, b) = (at(q[0].0), at(q[1].0));
                let up = |h: f64| (z + h) / MM;
                self.pieces.push(vec![
                    [a[0], a[1], up(0.0)],
                    [b[0], b[1], up(0.0)],
                    [b[0], b[1], up(q[1].1)],
                    [a[0], a[1], up(q[0].1)],
                ]);
            }
        }
        for s in p.arch.roofs.iter().flat_map(slopes_of) {
            let ring = s.ring().iter().map(|q| q.map(|v| v / MM));
            self.pieces.push(ring.collect());
        }
        for s in &p.arch.spaces {
            let level = self.levels.iter().position(|l| l.id == s.level);
            if let Some(i) = level.filter(|i| *i > 0) {
                let z = self.levels[i].elevation_mm.0 as f64 / MM;
                let ring = s.contour.iter();
                let ring = ring.map(|q| [q.0 .0 as f64 / MM, q.1 .0 as f64 / MM, z]);
                self.pieces.push(ring.collect());
            }
        }
    }

    // ------------------------------------------------------------ the walls

    fn walls(&mut self) -> Result<(), NoHouse> {
        let p = self.p;
        for w in &p.arch.walls {
            let Some(storey) = self.levels.iter().position(|l| l.id == w.level) else {
                continue;
            };
            let holes: Vec<&Opening> = p.arch.openings.iter().filter(|o| o.host == w.id).collect();
            for s in stretches(w, &self.storeys[storey]) {
                let within = |o: &&&Opening| {
                    let mid = o.offset_mm.0 as f64 + o.width_mm.0 as f64 / 2.0;
                    s.from <= mid && mid < s.to
                };
                let holes: Vec<&Opening> = holes.iter().filter(within).copied().collect();
                match (s.left, s.right) {
                    (Some(a), Some(b)) => self.partition(w, &s, a, b, &holes),
                    (Some(room), None) => self.outside_wall(w, storey, &s, room, true, &holes)?,
                    (None, Some(room)) => self.outside_wall(w, storey, &s, room, false, &holes)?,
                    (None, None) => {}
                }
            }
        }
        Ok(())
    }

    fn partition(&mut self, w: &Wall, s: &Stretch, a: usize, b: usize, holes: &[&Opening]) {
        let layer = match w.external {
            true => self.shell.core(),
            false => {
                let c = &self.shell.made.inner;
                Layer::of(
                    c.mm as f64,
                    c.lambda_w_mk,
                    c.density_kg_m3,
                    self.d.heat_of(c.key),
                )
            }
        };
        let m2 = under_top(w, s.from, s.to) / 1e6;
        self.between((a, On::Wall), (b, On::Wall), m2, vec![layer]);
        if a != b {
            for o in holes.iter().filter(|o| o.kind == OpeningKind::Door) {
                let easy = o.width_mm.0 as f64 / 900.0;
                self.ways.push((a, b, easy));
            }
        }
    }

    fn outside_wall(
        &mut self,
        w: &Wall,
        storey: usize,
        s: &Stretch,
        room: usize,
        room_left: bool,
        holes: &[&Opening],
    ) -> Result<(), NoHouse> {
        let len = w.length();
        let along = [
            (w.b.0 .0 - w.a.0 .0) as f64 / len,
            (w.b.1 .0 - w.a.1 .0) as f64 / len,
        ];
        // Out of the house: to the right of the wall when the room is on its left.
        let sign = if room_left { 1.0 } else { -1.0 };
        let out = [sign * along[1], -sign * along[0]];
        let ty = facade::type_of(self.p, w);
        let (inside, core_out, skin) = ty.map_or((100.0, 100.0, 0.0), |t| {
            let [a, b] = t.faces();
            (a, b, t.outside_mm() as f64)
        });
        let face_mm = core_out + skin;
        let z0 = self.levels[storey].elevation_mm.0 as f64;
        let on = |t: f64, off: f64| {
            [
                (w.a.0 .0 as f64 + along[0] * t + out[0] * off) / MM,
                (w.a.1 .0 as f64 + along[1] * t + out[1] * off) / MM,
            ]
        };
        let whole = under_top(w, s.from, s.to);
        let mean = whole / (s.to - s.from);
        let face = Face::upright(
            on(s.from, face_mm),
            on(s.to, face_mm),
            [z0 / MM, (z0 + mean) / MM],
            out,
            0.0,
        );
        let held = self.shell.made.held.map(|_| self.d.behind.facade);
        let shown = self.shown(face, self.shell.wall_takes(), false, held);

        let mut cut = 0.0;
        for o in holes {
            let kind = self
                .p
                .lib
                .opening_types
                .iter()
                .find(|t| t.id == o.opening_type);
            let (wide, high) = (o.width_mm.0 as f64, (o.head_mm.0 - o.sill_mm.0) as f64);
            let area = wide * high;
            if area <= 0.0 {
                continue;
            }
            cut += area;
            if !of_glass(o, kind) {
                let of = kind.map_or(sikkatu_model::OpeningMaterial::Wood, |t| {
                    t.material_or_default()
                });
                let said = kind.and_then(|t| t.u_w_m2k.as_ref()).map(|u| u.value.0);
                let u = said
                    .filter(|u| *u > 0.1)
                    .unwrap_or_else(|| self.d.door_u(of));
                let layers = vec![Layer::bare((1.0 / u - 0.17).max(0.01))];
                let out = Out::Weather(Box::new(shown.clone()));
                self.outward(room, On::Wall, area / 1e6, layers, By::Walls, out);
                continue;
            }
            // The glass stands in the frame, the frame in the middle of the core.
            let frame = kind.map_or(75.0, |t| t.depth_or_default().0 as f64);
            let centre = (core_out - inside) / 2.0;
            let depth = (face_mm - centre - frame / 2.0).max(0.0);
            let t0 = o.offset_mm.0 as f64;
            let at = face_mm - depth;
            let z = [
                (z0 + o.sill_mm.0 as f64) / MM,
                (z0 + o.head_mm.0 as f64) / MM,
            ];
            let face = Face::upright(on(t0, at), on(t0 + wide, at), z, out, depth / MM);
            let told = self.window(kind, [wide, high]);
            let glass =
                Glass::of(told).ok_or_else(|| NoHouse::BadWindow(o.opening_type.to_string()))?;
            let shown = self.shown(face, 0.0, true, None);
            let body = self.net.bodies.len();
            let [through, taken] = glass.lost();
            let near = self.side(
                body,
                false,
                room,
                On::Wall,
                area / 1e6,
                Some(through + taken),
            );
            self.net.bodies.push(Body {
                m2: area / 1e6,
                layers: vec![Layer::bare(glass.r), Layer::bare(0.04)],
                near,
                far: None,
            });
            self.m2[1] += area / 1e6;
            self.panes.push(Pane {
                body,
                id: o.id.clone(),
                room,
                m2: area / 1e6,
                told,
                glass,
                shown,
            });
        }
        // The frame of concrete is a part of the wall by itself.
        let solid = (whole - cut).max(0.0);
        let bones = self.bones(w, s, holes).min(solid);
        self.m2[0] += solid / 1e6;
        let mut layers = vec![self.shell.core()];
        layers.extend(self.shell.covers(None));
        // What the program itself has worked out of these layers says nothing new.
        let said = ty.and_then(|t| t.u_w_m2k.as_ref());
        let said = said.filter(|u| !matches!(u.source, Source::Derived { .. }) && u.value.0 > 0.05);
        layers = match said {
            Some(u) => as_told(layers, u.value.0, self.shell.made.held.is_some()),
            None => {
                let held = self.shell.made.held.map_or(0.0, |h| h.heat_w_m2k);
                with_brackets(layers, held)
            }
        };
        self.shell.more(&mut layers);
        let out = Out::Weather(Box::new(shown));
        let area = (solid - bones) / 1e6;
        self.outward(room, On::Wall, area, layers, By::Walls, out.clone());
        let thick = (self.shell.made.outer[0].mm as f64).max(200.0);
        let mut layers = vec![self.shell.stuff("concrete", thick)];
        let over = self.shell.made.over_columns.map(|v| v as f64);
        layers.extend(self.shell.covers(over));
        self.shell.more(&mut layers);
        self.outward(room, On::Wall, bones / 1e6, layers, By::Walls, out);
        Ok(())
    }

    /// What a window lets through by its own numbers, by its glass, or by what is usual there.
    fn window(&self, kind: Option<&OpeningType>, size: [f64; 2]) -> Told {
        let said = |f: fn(&OpeningType) -> Option<f64>| kind.and_then(f);
        let own = (
            said(|t| t.u_w_m2k.as_ref().map(|u| u.value.0)),
            said(|t| t.shgc.as_ref().map(|u| u.value.0)),
        );
        let of = kind.map_or(sikkatu_model::OpeningMaterial::Aluminium, |t| {
            t.material_or_default()
        });
        let shell = self.p.mep.inputs.shell.as_ref();
        let named = shell.and_then(|s| s.glass.as_ref()).map(|g| g.value);
        let glass = named.unwrap_or_else(|| self.d.usual_glass(self.shell.snow));
        let by_glass = self
            .d
            .window(self.d.glass_of(glass), of, self.shell.snow, size);
        Told {
            u: own.0.unwrap_or(by_glass.u),
            shgc: own.1.unwrap_or(by_glass.shgc),
        }
    }

    /// How much of a stretch of an outside wall is columns and beams, mm².
    fn bones(&self, w: &Wall, s: &Stretch, holes: &[&Opening]) -> f64 {
        let of = facade::frame_in(self.p, w);
        if of.is_empty() {
            return under_top(w, s.from, s.to) * self.d.frame_part.v;
        }
        // The parts lie over each other: a column goes on past the beam. They are cut into
        // cells by all their edges.
        let top = w.most_height().0 as f64;
        let cut: Vec<[f64; 4]> = of
            .iter()
            .map(|r| {
                [
                    r[0].max(s.from),
                    r[1].min(s.to),
                    r[2].max(0.0),
                    r[3].min(top),
                ]
            })
            .filter(|r| r[0] < r[1] && r[2] < r[3])
            .collect();
        let edges = |a: usize, b: usize| {
            let mut at: Vec<f64> = cut.iter().flat_map(|r| [r[a], r[b]]).collect();
            at.sort_by(f64::total_cmp);
            at.dedup();
            at
        };
        let hole = |x: f64, z: f64| {
            holes.iter().any(|o| {
                let from = o.offset_mm.0 as f64;
                (from..from + o.width_mm.0 as f64).contains(&x)
                    && (o.sill_mm.0 as f64..o.head_mm.0 as f64).contains(&z)
            })
        };
        let (xs, zs) = (edges(0, 1), edges(2, 3));
        let mut sum = 0.0;
        for x in xs.windows(2) {
            for z in zs.windows(2) {
                let (cx, cz) = ((x[0] + x[1]) / 2.0, (z[0] + z[1]) / 2.0);
                let inside = |r: &[f64; 4]| r[0] < cx && cx < r[1] && r[2] < cz && cz < r[3];
                if cut.iter().any(inside) && cz < w.top_at(cx) && !hole(cx, cz) {
                    sum += (x[1] - x[0]) * (z[1] - z[0]);
                }
            }
        }
        sum
    }

    // ------------------------------------------------------------ floors and roofs

    fn slab(&self, storey: usize) -> f64 {
        let id = &self.levels[storey].id;
        let of = self.p.structure.slabs.iter();
        let of: Vec<f64> = of
            .filter(|s| &s.level == id && s.kind == SlabKind::Floor)
            .map(|s| s.thickness_mm.0 as f64)
            .collect();
        match of.is_empty() {
            true => self.d.slab_mm.floor,
            false => of.iter().sum::<f64>() / of.len() as f64,
        }
    }

    /// What lies under the rooms of a storey.
    fn floors(&mut self, storey: usize) {
        let rooms = self.storeys[storey].clone();
        if storey == 0 {
            return self.on_ground(&rooms);
        }
        let below = self.storeys[storey - 1].clone();
        let slab = self.slab(storey);
        for (r, ring) in &rooms {
            let mut free = m2(ring.area());
            let kind = self.rooms[*r].kind;
            let mut layers = self.shell.floor(kind);
            layers.push(self.shell.stuff("concrete", slab));
            for (b, other) in &below {
                let area = intersection(ring, other).map_or(0.0, |s| m2(s.area()));
                free -= area;
                let mut layers = layers.clone();
                layers.extend(self.shell.ceiling().into_iter().rev());
                self.between((*r, On::Floor), (*b, On::Ceiling), area, layers);
            }
            if free > 0.05 {
                let out = Out::Weather(Box::new(self.shown(None, 0.0, false, None)));
                self.outward(*r, On::Floor, free, layers, By::Floor, out);
            }
        }
    }

    /// The floor on the ground (ISO 13370): half a metre of soil that warms and cools with the
    /// days, and under it as much more of it as the shape of the house asks for.
    fn on_ground(&mut self, rooms: &[(usize, Poly)]) {
        let area: f64 = rooms.iter().map(|(_, r)| m2(r.area())).sum();
        let edge: f64 = self
            .p
            .arch
            .walls
            .iter()
            .filter(|w| w.level == self.levels[0].id)
            .flat_map(|w| stretches(w, rooms))
            .filter(|s| s.left.is_some() != s.right.is_some())
            .map(|s| (s.to - s.from) / MM)
            .sum();
        let soil = self.d.soil;
        for (r, ring) in rooms {
            let mut layers = self.shell.floor(self.rooms[*r].kind);
            layers.push(self.shell.stuff("concrete", self.d.slab_mm.ground));
            let own: f64 = layers.iter().map(|l| l.r).sum();
            let wide = area / (0.5 * edge.max(1.0));
            let deep = 0.3 + soil.lambda * (0.17 + own + 0.04);
            let pi = core::f64::consts::PI;
            let u = match deep < wide {
                true => {
                    let at = pi * wide;
                    2.0 * soil.lambda / (at + deep) * libm::log(at / deep + 1.0)
                }
                false => soil.lambda / (0.457 * wide + deep),
            };
            let near = 0.5 / soil.lambda;
            layers.push(Layer {
                r: near,
                c: soil.heat_j_m3k * 0.5,
            });
            layers.push(Layer::bare((1.0 / u - 0.17 - own - near).max(0.05)));
            self.outward(
                *r,
                On::Floor,
                m2(ring.area()),
                layers,
                By::Floor,
                Out::Ground,
            );
        }
    }

    /// What lies over the rooms of a storey beside the rooms of the next one.
    fn roofs(&mut self, storey: usize) {
        let rooms = self.storeys[storey].clone();
        let (over, terraces): (Vec<Poly>, Vec<Poly>) = match self.storeys.get(storey + 1) {
            Some(up) => (
                up.iter().map(|(_, r)| r.clone()).collect(),
                self.open[storey + 1]
                    .iter()
                    .map(|(_, r)| r.clone())
                    .collect(),
            ),
            None => (Vec::new(), Vec::new()),
        };
        let z0 = self.levels[storey].elevation_mm.0 as f64;
        let top = z0 + self.levels[storey].height_mm.0 as f64;
        let mut planes: Vec<(RoofKind, Slope, Poly)> = Vec::new();
        for r in &self.p.arch.roofs {
            for s in slopes_of(r) {
                let ring = s.ring().iter().map(|q| Pt::new(q[0] as i64, q[1] as i64));
                let ring = Poly::new(ring.collect()).to_ccw();
                planes.push((r.kind, s, ring));
            }
        }
        // The lowest over a room is its own.
        let high = |s: &Slope| {
            let ring = s.ring();
            ring.iter().map(|q| q[2]).sum::<f64>() / ring.len().max(1) as f64
        };
        planes.retain(|(_, s, _)| high(s) > z0 + 1500.0);
        planes.sort_by(|a, b| high(&a.1).total_cmp(&high(&b.1)));
        for (r, ring) in &rooms {
            let mut left: Vec<Poly> = match without(ring, &over) {
                Ok(s) => s.shapes.into_iter().map(|s| s.outer).collect(),
                Err(_) => Vec::new(),
            };
            for t in &terraces {
                left = self.cover(left, t, |b, piece, area| b.terrace(*r, piece, area, top));
            }
            for (kind, slope, plan) in &planes {
                left = self.cover(left, plan, |b, piece, area| {
                    b.slope(*r, piece, area, *kind, slope);
                });
            }
            for piece in left {
                let area = m2(piece.area());
                if area > 0.05 {
                    self.flat(*r, &piece, area, top);
                }
            }
        }
    }

    /// Takes away of `left` what lies under `lid`, and tells of each piece of it.
    fn cover(
        &mut self,
        left: Vec<Poly>,
        lid: &Poly,
        mut tell: impl FnMut(&mut Self, &Poly, f64),
    ) -> Vec<Poly> {
        let mut rest = Vec::new();
        for piece in left {
            if let Ok(s) = intersection(&piece, lid) {
                for one in &s.shapes {
                    let area = m2(one.area());
                    if area > 0.01 {
                        tell(self, &one.outer, area);
                    }
                }
            }
            if let Ok(s) = without(&piece, std::slice::from_ref(lid)) {
                rest.extend(s.shapes.into_iter().map(|s| s.outer));
            }
        }
        rest
    }

    fn slope(&mut self, r: usize, piece: &Poly, plan_m2: f64, kind: RoofKind, s: &Slope) {
        if kind == RoofKind::Flat {
            return self.flat(r, piece, plan_m2, s.z(middle(piece)[0], middle(piece)[1]));
        }
        let corners = piece.points().iter();
        let ring: Vec<[f64; 3]> = corners
            .map(|q| {
                let (x, y) = (q.x as f64, q.y as f64);
                [x / MM, y / MM, s.z(x, y) / MM]
            })
            .collect();
        let area = plan_m2 * s.long();
        self.m2[2] += area;
        let mut layers = vec![self.shell.stuff("gypsum", 12.5)];
        layers.extend(self.shell.wool(self.shell.roof_mm, true));
        let takes = self.shell.roof.unwrap_or_else(|| self.d.roof_takes(kind));
        // Tiles and sheets lie on battens, with air under them.
        let shown = self.shown(Face::sky(&ring), takes, false, Some(self.d.behind.roof));
        self.outward(
            r,
            On::Ceiling,
            area,
            layers,
            By::Roof,
            Out::Weather(Box::new(shown)),
        );
    }

    /// A slab with its falls, its insulation and a membrane on top.
    fn flat(&mut self, r: usize, piece: &Poly, area: f64, z: f64) {
        let mut layers = self.shell.ceiling();
        layers.push(self.shell.stuff("concrete", self.d.slab_mm.floor));
        layers.push(self.shell.stuff("falls", 80.0));
        layers.extend(self.shell.wool(self.shell.roof_mm, false));
        let takes = self
            .shell
            .roof
            .unwrap_or_else(|| self.d.roof_takes(RoofKind::Flat));
        let shown = self.shown(level_face(piece, z), takes, false, None);
        self.m2[2] += area;
        self.outward(
            r,
            On::Ceiling,
            area,
            layers,
            By::Roof,
            Out::Weather(Box::new(shown)),
        );
    }

    /// A terrace over a room.
    fn terrace(&mut self, r: usize, piece: &Poly, area: f64, z: f64) {
        let mut layers = self.shell.ceiling();
        layers.push(self.shell.stuff("concrete", self.d.slab_mm.floor));
        layers.extend(
            self.shell
                .wool(*self.d.terrace_mm.at(self.shell.snow), false),
        );
        layers.extend(self.shell.floor(RoomKind::Terrace).into_iter().rev());
        let shown = self.shown(level_face(piece, z), self.d.sun.terrace, false, None);
        self.m2[2] += area;
        self.outward(
            r,
            On::Ceiling,
            area,
            layers,
            By::Roof,
            Out::Weather(Box::new(shown)),
        );
    }

    // ------------------------------------------------------------ the air

    /// The openings between rooms without a wall, and the stairs.
    fn open_ways(&mut self) -> Vec<(usize, usize, f64)> {
        let mut out = Vec::new();
        for (storey, rooms) in self.storeys.iter().enumerate() {
            let id = &self.levels[storey].id;
            let high = self.levels[storey].height_mm.0 as f64 / MM;
            let walls: Vec<&Wall> = self
                .p
                .arch
                .walls
                .iter()
                .filter(|w| &w.level == id)
                .collect();
            for (i, a) in rooms {
                for (p, q) in a.sides() {
                    let (p, q) = (Xy::new(p.x, p.y), Xy::new(q.x, q.y));
                    let len = (((q.0 .0 - p.0 .0).pow(2) + (q.1 .0 - p.1 .0).pow(2)) as f64).sqrt();
                    // The walls on this side, as stretches of it.
                    let shut: Vec<(f64, f64)> =
                        walls.iter().filter_map(|w| on_line(p, q, w)).collect();
                    for (lo, hi, j, left) in beside(p, q, rooms) {
                        // The other room is on the right of this side; each pair once.
                        if left || j <= *i {
                            continue;
                        }
                        let (lo, hi) = (lo.max(0.0), hi.min(len));
                        let free = open_part(lo, hi, &shut) / MM;
                        if free > 0.3 {
                            // Air changes places in an opening by itself, a degree apart.
                            let h = (high - 0.3).max(2.0);
                            let m3_s = 0.65 * free * h * (9.81 * h / 300.0).sqrt() / 3.0;
                            out.push((*i, j, m3_s * 3600.0));
                        }
                    }
                }
            }
        }
        for s in &self.p.arch.stairs {
            let at = |id: &sikkatu_model::LvlId| {
                let storey = self.levels.iter().position(|l| &l.id == id)?;
                let x = (s.rect.min.0 .0 + s.rect.max.0 .0) / 2;
                let y = (s.rect.min.1 .0 + s.rect.max.1 .0) / 2;
                let here = self.storeys[storey]
                    .iter()
                    .find(|(_, r)| r.contains(Pt::new(x, y)));
                here.map(|(i, _)| *i)
            };
            if let (Some(a), Some(b)) = (at(&s.from), at(&s.to)) {
                if a != b {
                    out.push((a, b, self.d.stairwell_m3_h.v));
                }
            }
        }
        out
    }

    /// What the air carries: from outside into the rooms, on through the doors to where it is
    /// drawn out, and to and fro where rooms are open to each other.
    fn air(&mut self, flows: &[Flow]) {
        let fresh = coming_in(self.p, flows);
        for (r, v) in self.rooms.iter_mut().zip(&fresh) {
            r.fresh_m3_h = *v;
        }
        let open = self.open_ways();
        let mut ways = self.ways.clone();
        ways.extend(open.iter().map(|(a, b, _)| (*a, *b, 20.0)));
        let out: Vec<f64> = flows.iter().map(|f| f.extract).collect();
        for (from, into, m3_h) in super::house::through(&fresh, &out, &ways) {
            self.net.draughts.push(Draught {
                from,
                into,
                w_k: m3_h * CARRIES,
            });
        }
        for (a, b, m3_h) in open {
            for (from, into) in [(a, b), (b, a)] {
                self.net.draughts.push(Draught {
                    from,
                    into,
                    w_k: m3_h * CARRIES,
                });
            }
        }
        for (room, r) in self.net.rooms.iter_mut().zip(&self.rooms) {
            room.fresh_w_k = r.fresh_m3_h * CARRIES;
        }
    }

    /// What the faces of a room shine to each other (Carroll's star, as EnergyPlus has it).
    fn shine(&mut self) {
        let grey = |emits: f64| (1.0 - emits) / emits;
        let t = data().indoor.t_c + KELVIN + 2.0;
        let whole = 4.0 * SIGMA * t * t * t;
        for faces in &self.inner {
            let mut f = vec![1.0f64; faces.len()];
            for _ in 0..200 {
                let sum: f64 = faces.iter().zip(&f).map(|(x, f)| x.m2 * f).sum();
                let next: Vec<f64> = faces
                    .iter()
                    .zip(&f)
                    // A face larger than all the others together has no star of its own.
                    .map(|(x, f)| 1.0 / (1.0 - x.m2 * f / sum).max(0.2))
                    .collect();
                let moved = next
                    .iter()
                    .zip(&f)
                    .map(|(a, b)| (a - b).abs())
                    .fold(0.0, f64::max);
                f = next;
                if moved < 1e-9 {
                    break;
                }
            }
            for (x, f) in faces.iter().zip(&f) {
                let others = whole / (grey(self.d.inside.emits) + 1.0 / f);
                let b = &mut self.net.bodies[x.body];
                match (x.far, &mut b.far) {
                    (true, Some(s)) => s.others = others,
                    _ => b.near.others = others,
                }
            }
        }
    }
}

/// What a cubic metre of air an hour carries for a degree, W/K, near the ground.
const CARRIES: f64 = 1.16 * 1006.0 / 3600.0;

/// Whether an opening is of glass, by its type or, where it has none, by what it is.
fn of_glass(o: &Opening, kind: Option<&OpeningType>) -> bool {
    kind.map_or(o.kind == OpeningKind::Window, OpeningType::glazed)
}

fn level_face(piece: &Poly, z: f64) -> Option<Face> {
    let corners = piece.points().iter();
    let ring: Vec<[f64; 3]> = corners
        .map(|q| [q.x as f64 / MM, q.y as f64 / MM, z / MM])
        .collect();
    Face::sky(&ring)
}

/// The same layers holding the heat up as much as was told, with the air on both sides as the
/// Russian code has it (SP 50.13330: 8.7 inside, 23 outside, 10.8 behind a facing).
fn as_told(layers: Vec<Layer>, u: f64, held: bool) -> Vec<Layer> {
    let faces = 1.0 / 8.7 + if held { 1.0 / 10.8 } else { 1.0 / 23.0 };
    let own: f64 = layers.iter().map(|l| l.r).sum();
    let want = 1.0 / u - faces;
    if own <= 0.0 || want <= 0.0 {
        return layers;
    }
    let times = want / own;
    layers
        .into_iter()
        .map(|l| Layer {
            r: l.r * times,
            ..l
        })
        .collect()
}

/// The layers with the heat that goes by the brackets of a facing, spread over them.
fn with_brackets(layers: Vec<Layer>, w_m2k: f64) -> Vec<Layer> {
    let own: f64 = layers.iter().map(|l| l.r).sum();
    if w_m2k <= 0.0 || own <= 0.0 {
        return layers;
    }
    let faces = 1.0 / 8.7 + 1.0 / 10.8;
    let u = 1.0 / (own + faces) + w_m2k;
    let times = ((1.0 / u - faces) / own).clamp(0.1, 1.0);
    layers
        .into_iter()
        .map(|l| Layer {
            r: l.r * times,
            ..l
        })
        .collect()
}

/// Where a wall lies on the side `p`-`q` of a room, mm from `p`.
fn on_line(p: Xy, q: Xy, w: &Wall) -> Option<(f64, f64)> {
    let (dx, dy) = ((q.0 .0 - p.0 .0) as f64, (q.1 .0 - p.1 .0) as f64);
    let len = (dx * dx + dy * dy).sqrt();
    let of = |v: Xy| {
        let (x, y) = ((v.0 .0 - p.0 .0) as f64, (v.1 .0 - p.1 .0) as f64);
        ((x * dx + y * dy) / len, (x * dy - y * dx) / len)
    };
    let ((ta, oa), (tb, ob)) = (of(w.a), of(w.b));
    let on = oa.abs() <= 1.0 && ob.abs() <= 1.0;
    on.then(|| (ta.min(tb), ta.max(tb)))
}

/// How much of `lo`-`hi` none of `shut` covers.
fn open_part(lo: f64, hi: f64, shut: &[(f64, f64)]) -> f64 {
    let mut shut: Vec<(f64, f64)> = shut
        .iter()
        .map(|(a, b)| (a.max(lo), b.min(hi)))
        .filter(|(a, b)| a < b)
        .collect();
    shut.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (mut at, mut free) = (lo, 0.0);
    for (a, b) in shut {
        free += (a - at).max(0.0);
        at = at.max(b);
    }
    free + (hi - at).max(0.0)
}

/// How the air goes from the rooms it comes into to those it is drawn out of, m³/h: from, into,
/// how much. `ways` are the doors with how easily it goes through each. Where more comes in than
/// goes out the rest leaves by itself; where less does, the rest comes in where it is drawn out.
pub(crate) fn through(
    come: &[f64],
    drawn: &[f64],
    ways: &[(usize, usize, f64)],
) -> Vec<(usize, usize, f64)> {
    let n = come.len();
    // The rooms that are joined.
    let mut group: Vec<usize> = (0..n).collect();
    loop {
        let mut moved = false;
        for (a, b, _) in ways {
            let least = group[*a].min(group[*b]);
            for r in [*a, *b] {
                if group[r] != least {
                    group[r] = least;
                    moved = true;
                }
            }
        }
        if !moved {
            break;
        }
    }
    let mut out = Vec::new();
    for g in 0..n {
        let rooms: Vec<usize> = (0..n).filter(|r| group[*r] == g).collect();
        let sum = |v: &[f64]| rooms.iter().map(|r| v[*r]).sum::<f64>();
        let (c, d) = (sum(come), sum(drawn));
        if rooms.len() < 2 || c <= 0.0 || d <= 0.0 {
            continue;
        }
        let goes = c.min(d);
        let of = |r: usize| come[r] * goes / c - drawn[r] * goes / d;
        // The push of the air in every room but the first, by what goes through each door.
        let k = rooms.len() - 1;
        let place = |r: usize| rooms.iter().position(|x| *x == r);
        let mut a = vec![vec![super::cx::Cx::ZERO; k]; k];
        let mut b: Vec<Vec<super::cx::Cx>> = rooms[1..]
            .iter()
            .map(|r| vec![super::cx::Cx::real(of(*r))])
            .collect();
        for (x, y, easy) in ways.iter().filter(|w| group[w.0] == g) {
            let (Some(i), Some(j)) = (place(*x), place(*y)) else {
                continue;
            };
            for (i, j) in [(i, j), (j, i)] {
                if i > 0 {
                    a[i - 1][i - 1] += super::cx::Cx::real(*easy);
                    if j > 0 {
                        a[i - 1][j - 1] -= super::cx::Cx::real(*easy);
                    }
                }
            }
        }
        if !super::cx::solve(&mut a, &mut b) {
            continue;
        }
        let push = |i: usize| if i == 0 { 0.0 } else { b[i - 1][0].re };
        for (x, y, easy) in ways.iter().filter(|w| group[w.0] == g) {
            let (Some(i), Some(j)) = (place(*x), place(*y)) else {
                continue;
            };
            let v = easy * (push(i) - push(j));
            if v > 0.01 {
                out.push((*x, *y, v));
            } else if v < -0.01 {
                out.push((*y, *x, -v));
            }
        }
    }
    out
}

/// Whether a room is cooled where nobody has said it.
pub(crate) fn usually_cooled(s: &Space) -> bool {
    #[derive(serde::Deserialize)]
    struct File {
        cooled: Vec<RoomKind>,
        other_from_m2: f64,
    }
    static F: std::sync::OnceLock<File> = std::sync::OnceLock::new();
    let f = F.get_or_init(|| {
        serde_json::from_str(include_str!("../../../data/mep/cooling_rooms.json"))
            .expect("data/mep/cooling_rooms.json")
    });
    f.cooled.contains(&s.kind) || (s.kind == RoomKind::Other && s.net_area_m2.0 >= f.other_from_m2)
}

impl House {
    /// The house of a model.
    pub fn of(p: &Project, given: &Given) -> Result<House, NoHouse> {
        let d = data();
        let inputs = &p.mep.inputs;
        let mut taken = BTreeSet::new();
        let indoor = inputs.indoor.as_ref();
        let t_said = indoor.and_then(|i| i.t_c.as_ref()).map(|t| t.value.0);
        let rh_said = indoor.and_then(|i| i.rh_pct.as_ref()).map(|t| t.value.0);
        if t_said.is_none() || rh_said.is_none() {
            taken.insert(Taken::Indoor);
        }
        let t_c = t_said.unwrap_or(d.indoor.t_c);
        let (count, said) = people(p);
        if !said {
            taken.insert(Taken::People);
        }
        let snow = given.snow;
        let shell = inputs.shell.as_ref();
        // One that is neither light nor dark takes in as much as its kind usually does.
        let tone = |f: Option<&sikkatu_model::Fact<Tone>>| match f.map(|t| t.value) {
            Some(Tone::Light) => Some(d.sun.light),
            Some(Tone::Dark) => Some(d.sun.dark),
            Some(Tone::Medium) | None => None,
        };
        let roof_said = shell
            .and_then(|s| s.roof_insulation_mm.as_ref())
            .map(|v| v.value.0 as f64);
        if roof_said.is_none() {
            taken.insert(Taken::RoofInsulation);
        }
        let roof_tone = shell.and_then(|s| s.roof.as_ref());
        if roof_tone.is_none() {
            taken.insert(Taken::RoofTone);
        }
        let walls_tone = shell.and_then(|s| s.walls.as_ref());
        if walls_tone.is_none() {
            taken.insert(Taken::WallsTone);
        }
        let (roof, walls) = (tone(roof_tone), tone(walls_tone));
        let own_glass = |o: &Opening| {
            let t = p.lib.opening_types.iter().find(|t| t.id == o.opening_type);
            !of_glass(o, t) || t.is_some_and(|t| t.shgc.is_some() && t.u_w_m2k.is_some())
        };
        if shell.is_none_or(|s| s.glass.is_none()) && !p.arch.openings.iter().all(own_glass) {
            taken.insert(Taken::Glass);
        }
        let made = made(p);
        if made.taken.contains(&sikkatu_model::walls::Taken::Walls) {
            taken.insert(Taken::Walls);
        }
        let light = |own: Option<f64>, asked: bool| if asked { Some(d.sun.light) } else { own };
        let shell = Shell {
            d,
            made,
            snow,
            roof_mm: given.roof_mm.or(roof_said).unwrap_or(*d.roof_mm.at(snow)),
            roof: light(roof, given.light_roof),
            walls: light(walls, given.light_walls),
            more_mm: given.walls_mm.unwrap_or_default(),
        };

        let mut levels: Vec<&Level> = p.levels.iter().collect();
        levels.sort_by_key(|l| l.elevation_mm);
        let flows = required_flows(p);
        let places = places(p);
        let mut storeys = vec![Vec::new(); levels.len()];
        let mut open = vec![Vec::new(); levels.len()];
        let mut rooms = Vec::new();
        for s in &p.arch.spaces {
            let storey = levels.iter().position(|l| l.id == s.level).unwrap_or(0);
            if !indoors(s.kind) {
                open[storey].push((s.kind, poly(&s.contour)));
                continue;
            }
            storeys[storey].push((rooms.len(), poly(&s.contour)));
            let said = inputs.cool_rooms.iter().find(|c| c.room == s.id);
            let here = places.iter().find(|(id, _)| *id == s.id);
            rooms.push(RoomIn {
                id: s.id.clone(),
                name: s.name.clone(),
                kind: s.kind,
                storey,
                m2: s.net_area_m2.0,
                cooled: said.map_or_else(|| usually_cooled(s), |c| c.cool.value),
                t_c: said.and_then(|c| c.t_c.as_ref()).map_or(t_c, |t| t.value.0),
                places: here.map_or(0, |(_, n)| *n),
                fresh_m3_h: 0.0,
            });
        }
        if rooms.is_empty() || levels.is_empty() {
            return Err(NoHouse::NoRooms);
        }
        if !rooms.iter().any(|r| r.cooled) {
            return Err(NoHouse::NoneCooled);
        }
        let n = rooms.len();
        let net = Net {
            rooms: rooms
                .iter()
                .map(|r| Room {
                    cooled: r.cooled,
                    fresh_w_k: 0.0,
                    holds_j_k: d.inside.holds_j_m2k.v * r.m2,
                })
                .collect(),
            ..Net::default()
        };
        let mut b = Build {
            p,
            d,
            shell,
            levels,
            rooms,
            storeys,
            open,
            net,
            skins: Vec::new(),
            panes: Vec::new(),
            inner: vec![Vec::new(); n],
            pieces: Vec::new(),
            ways: Vec::new(),
            taken,
            m2: [0.0; 3],
        };
        b.in_the_way();
        b.walls()?;
        if let Some(other) = given.glass {
            for w in &mut b.panes {
                let o = p.arch.openings.iter().find(|o| o.id == w.id);
                let t = o.and_then(|o| p.lib.opening_types.iter().find(|t| t.id == o.opening_type));
                let of = t.map_or(sikkatu_model::OpeningMaterial::Aluminium, |t| {
                    t.material_or_default()
                });
                let size = o.map_or([1000.0, 1000.0], |o| {
                    [o.width_mm.0 as f64, (o.head_mm.0 - o.sill_mm.0) as f64]
                });
                let told = d.window(other, of, snow, size);
                if let Some(glass) = Glass::of(told) {
                    (w.told, w.glass) = (told, glass);
                    b.net.bodies[w.body].layers[0] = Layer::bare(glass.r);
                }
            }
        }
        for storey in 0..b.levels.len() {
            b.floors(storey);
            b.roofs(storey);
        }
        b.air(&flows);
        b.shine();
        Ok(House {
            rooms: b.rooms,
            net: b.net,
            skins: b.skins,
            panes: b.panes,
            inner: b.inner,
            t_c,
            rh_pct: rh_said.unwrap_or(d.indoor.rh_pct),
            people: count,
            taken: b.taken,
            m2: b.m2,
            pieces: b.pieces,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sikkatu_model::{from_json_str, Fact, Real, Source};

    fn two_storeys() -> Project {
        from_json_str(include_str!("../../../tests/mep/loads/ld03/project.json")).unwrap()
    }

    const SNOW: Given = Given {
        snow: true,
        glass: None,
        roof_mm: None,
        light_roof: false,
        light_walls: false,
        walls_mm: None,
    };

    /// The heat a skin of the house lets through with the usual air on both sides of it.
    fn u(h: &House, by: By, least_m2: f64) -> f64 {
        let of = |s: &&Skin| s.by == by && h.net.bodies[s.body].m2 > least_m2;
        let b = &h.net.bodies[h.skins.iter().find(of).unwrap().body];
        let own: f64 = b.layers[..b.layers.len() - 1].iter().map(|l| l.r).sum();
        1.0 / (own + 1.0 / 8.7 + 1.0 / 10.8)
    }

    /// The areas of a house of two storeys as they are found by hand.
    #[test]
    fn a_house_has_the_faces_it_has() {
        let p = two_storeys();
        let h = House::of(&p, &SNOW).unwrap();
        let names: Vec<(&str, bool)> = h
            .rooms
            .iter()
            .map(|r| (r.name.as_str(), r.cooled))
            .collect();
        assert_eq!(
            names,
            [("Living room", true), ("Hall", false), ("Bedroom", true)]
        );
        let windows = 2.4 * 1.5 + 1.8 * 2.1 + 1.2 * 1.4;
        let walls = 26.0 * 3.0 + 18.0 * 2.9 - windows - 2.1;
        for (have, want) in h.m2.iter().zip([walls, windows, 40.0]) {
            assert!((have - want).abs() < 1e-6, "{have} {want}");
        }
        // Between the rooms: the wall of the hall and the floor of the bedroom.
        let within = h
            .net
            .bodies
            .iter()
            .filter(|b| b.far.is_some())
            .map(|b| b.m2);
        assert_eq!(within.collect::<Vec<_>>(), [15.0, 20.0]);
        // Every face that looks out has its sky: the terrace less of it, beside the bedroom.
        let sky = |by: By| {
            let of = h.skins.iter().filter(move |s| s.by == by);
            of.filter_map(|s| match &s.out {
                Out::Weather(w) => Some(w.facing.dome),
                Out::Ground => None,
            })
        };
        assert!(sky(By::Walls).all(|d| (0.4..=1.0).contains(&d)));
        let over: Vec<f64> = sky(By::Roof).collect();
        assert!(
            over.contains(&1.0) && over.iter().any(|d| *d < 0.9),
            "{over:?}"
        );
        assert_eq!(h.taken, BTreeSet::new());
    }

    /// The brackets of a facade are counted once, a number of a maker is taken as it is, and what
    /// is tried on a wall makes it warmer whatever is told of it.
    #[test]
    fn a_wall_holds_the_heat_as_it_is_told() {
        let mut p = two_storeys();
        let of = |p: &Project, g: &Given| u(&House::of(p, g).unwrap(), By::Walls, 10.0);
        let own = made(&p).u_w_m2k();
        assert!(
            (of(&p, &SNOW) - own).abs() < 0.001,
            "{} {own}",
            of(&p, &SNOW)
        );
        let source = Source::Assumption {
            reason: "the sheet".into(),
        };
        p.lib.wall_types[0].u_w_m2k = Some(Fact::new(Real(0.2), source));
        assert!((of(&p, &SNOW) - 0.2).abs() < 1e-9);
        let more = Given {
            walls_mm: Some(50.0),
            ..SNOW
        };
        let want = 1.0 / (5.0 + 0.05 / 0.045);
        assert!((of(&p, &more) - want).abs() < 1e-9);
        // The roof with what is said of it, and with more.
        let thick = Given {
            roof_mm: Some(300.0),
            ..SNOW
        };
        let of = |g: &Given| u(&House::of(&p, g).unwrap(), By::Roof, 15.0);
        assert!((1.0 / of(&thick) - 1.0 / of(&SNOW) - 0.1 / 0.045).abs() < 1e-9);
    }

    /// The frame of concrete is a part of the outside walls: of one that is built as it stands, of
    /// one that is not as it usually is.
    #[test]
    fn the_frame_is_in_the_walls() {
        let part = |text: &str| {
            let h = House::of(&from_json_str(text).unwrap(), &SNOW).unwrap();
            let concrete = |s: &&Skin| {
                let first = h.net.bodies[s.body].layers[0];
                // Of doors nothing is held.
                s.by == By::Walls && first.c / first.r > 2500.0 * 840.0 * 2.0
            };
            let of = h
                .skins
                .iter()
                .filter(concrete)
                .map(|s| h.net.bodies[s.body].m2);
            of.sum::<f64>() / h.m2[0]
        };
        let built = part(include_str!("../../../tests/fixtures/house-a/project.json"));
        assert!((0.15..0.45).contains(&built), "{built}");
        let planned = part(include_str!("../../../tests/mep/loads/ld01/project.json"));
        assert!((0.2..0.21).contains(&planned), "{planned}");
    }

    /// Air goes from where it comes in to where it is drawn out by the doors there are.
    #[test]
    fn the_air_goes_through_the_doors() {
        // Two bedrooms, a hall, a bath and a kitchen: every door is on the hall.
        let ways = [(0, 2, 1.0), (1, 2, 1.0), (2, 3, 1.0), (2, 4, 1.0)];
        let all = through(
            &[60.0, 90.0, 0.0, 0.0, 0.0],
            &[0.0, 0.0, 0.0, 50.0, 100.0],
            &ways,
        );
        let by = |a: usize, b: usize| all.iter().find(|w| (w.0, w.1) == (a, b)).map(|w| w.2);
        for (a, b, v) in [(0, 2, 60.0), (1, 2, 90.0), (2, 3, 50.0), (2, 4, 100.0)] {
            assert!((by(a, b).unwrap() - v).abs() < 1e-9, "{a} {b}");
        }
        assert_eq!(all.len(), 4);
        // A bath that no door leads to draws from outside by itself.
        let ways = [(0, 2, 1.0), (1, 2, 1.0), (2, 4, 1.0)];
        let all = through(
            &[60.0, 90.0, 0.0, 0.0, 0.0],
            &[0.0, 0.0, 0.0, 50.0, 100.0],
            &ways,
        );
        let into: f64 = all.iter().filter(|w| w.1 == 4).map(|w| w.2).sum();
        assert!((into - 100.0).abs() < 1e-9, "{all:?}");
        assert!(all.iter().all(|w| w.0 != 3 && w.1 != 3));
    }
}
