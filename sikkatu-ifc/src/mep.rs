// SPDX-License-Identifier: AGPL-3.0-or-later
//! The building services as products (PR 8.2): what each device, run, fitting and appliance
//! of the block `mep` becomes in the file, where it stands, its body and its ports, and which
//! ports are joined. [`parts`] says it once; the writer writes it and the census counts it.
//!
//! A run that turns without a fitting is written as straight pipes with a bend of the same
//! pipe at every turn: programs measure straight pipes by their ends, so a pipe of several legs
//! in one product comes out shorter than it is, and goes through walls where it does not. The
//! first straight pipe has the `GlobalId` of the run, the others keys of their own; all of them
//! carry its id.
//!
//! A pipe stops where its fitting begins, so the ports of two joined products lie at one point
//! and look one way. How long the arms of a fitting and how round its bends are is not in the
//! model until the maker's sizes are: the proportions here are those of a drawing.

use std::collections::BTreeMap;

use sikkatu_model::joints::{meetings, End};
use sikkatu_model::mep::{
    Equipment, EquipmentKind, Fitting, FittingKind, Fixture, FixtureKind, Line, NetKind, PortKind,
    PortName, Segment, Size, ValveKind,
};
use sikkatu_model::{Project, Xyz};

use crate::ifc_map::by_number;

/// The middle line of a bend is this many sizes of its pipe round, unless the pipes beside it
/// are too short.
pub const BEND_RADII: f64 = 1.5;
/// How far a fitting reaches from its middle along a pipe, in sizes of the largest pipe.
const ARM_SIZES: f64 = 1.2;
/// How far the socket of a coupling reaches over a pipe.
const SOCKET_SIZES: f64 = 0.6;
/// A fitting is this much wider than the pipe it takes.
const SOCKET_WIDER: f64 = 1.15;
/// The most of a leg that a fitting or a bend at one end may take.
const MOST_OF_LEG: f64 = 0.4;
/// A line that says no size is drawn this thick, mm.
const THIN_MM: f64 = 8.0;

pub type V3 = [f64; 3];

pub fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn along(a: V3, u: V3, d: f64) -> V3 {
    [a[0] + u[0] * d, a[1] + u[1] * d, a[2] + u[2] * d]
}
pub fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn length(a: V3) -> f64 {
    dot(a, a).sqrt()
}
/// The direction of `a`; no zero has a sign in it.
fn unit(a: V3) -> V3 {
    let l = length(a);
    [a[0] / l + 0.0, a[1] / l + 0.0, a[2] / l + 0.0]
}
fn back(a: V3) -> V3 {
    [0.0 - a[0], 0.0 - a[1], 0.0 - a[2]]
}
fn point(p: Xyz) -> V3 {
    [p.0 .0 as f64, p.1 .0 as f64, p.2 .0 as f64]
}

/// A direction across `u`: level where `u` is not upright, along X where it is.
fn across(u: V3) -> V3 {
    if u[0] == 0.0 && u[1] == 0.0 {
        [1.0, 0.0, 0.0]
    } else {
        unit([0.0 - u[1], u[0], 0.0])
    }
}

/// The outline that is swept.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Outline {
    /// A disc, or a ring where the wall of the pipe is known.
    Round { d: f64, wall: Option<f64> },
    /// A rectangle `w` along `x` of the solid.
    Rect { w: f64, h: f64 },
}

/// A body in the axes of its product: the outline lies at `at` across `z`, with its own X
/// along `x`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Solid {
    /// Swept `depth` along `z`.
    Straight {
        outline: Outline,
        at: V3,
        z: V3,
        x: V3,
        depth: f64,
    },
    /// Turned by `angle` radians round a line at `radius` from `at` towards `to`, a direction
    /// across `z`; the outline sets out along `z`.
    Turned {
        outline: Outline,
        at: V3,
        z: V3,
        x: V3,
        to: V3,
        radius: f64,
        angle: f64,
    },
}

/// Which way the medium goes through a port.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flow {
    Source,
    Sink,
    Both,
    Unknown,
}

impl Flow {
    pub fn as_str(self) -> &'static str {
        match self {
            Flow::Source => "SOURCE",
            Flow::Sink => "SINK",
            Flow::Both => "SOURCEANDSINK",
            Flow::Unknown => "NOTDEFINED",
        }
    }

    fn opposite(self) -> Flow {
        match self {
            Flow::Source => Flow::Sink,
            Flow::Sink => Flow::Source,
            other => other,
        }
    }
}

/// A port of a product, in the project.
#[derive(Clone, Debug, PartialEq)]
pub struct Port {
    pub name: String,
    pub at: V3,
    /// The way the medium flows through it; out of the product where it flows both ways.
    pub way: V3,
    pub flow: Flow,
    pub net: NetKind,
    /// Of refrigerant: the line.
    pub line: Option<Line>,
    pub size: Option<Size>,
}

/// The element of the model a product is, or is a part of.
#[derive(Clone, Copy, Debug)]
pub enum Of<'a> {
    Device(&'a Equipment),
    Run(&'a Segment),
    Fitting(&'a Fitting),
    Appliance(&'a Fixture),
}

impl<'a> Of<'a> {
    pub fn id(&self) -> &'a str {
        match self {
            Of::Device(e) => e.id.as_str(),
            Of::Run(s) => s.id.as_str(),
            Of::Fitting(x) => x.id.as_str(),
            Of::Appliance(x) => x.id.as_str(),
        }
    }
}

/// A turn of a pipe: its angle in radians and how round it is, mm.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Turn {
    pub angle: f64,
    pub radius: f64,
}

/// One product of the services.
#[derive(Clone, Debug)]
pub struct Part<'a> {
    pub class: &'static str,
    pub predefined: &'static str,
    /// The word of a type the standard has no name for.
    pub word: Option<&'static str>,
    /// The key of its `GlobalId`: the id of its element, and a part of it.
    pub key: Vec<String>,
    pub of: Of<'a>,
    /// Its placement in the project: where, its Z and its X.
    pub at: V3,
    pub z: V3,
    pub x: V3,
    pub solids: Vec<Solid>,
    pub ports: Vec<Port>,
    /// Of a pipe or a duct, straight or turned: its length along the middle and the turn.
    pub length: Option<f64>,
    pub turn: Option<Turn>,
    /// The lowest and the highest point of its middle, for its storey.
    pub low: f64,
}

impl Part<'_> {
    /// The text its `GlobalId` is made of.
    pub fn key(&self) -> Vec<&str> {
        self.key.iter().map(String::as_str).collect()
    }

    /// A point of the project in the axes of the product.
    pub fn local(&self, p: V3) -> V3 {
        self.turned(sub(p, self.at))
    }

    /// A direction of the project in the axes of the product.
    pub fn turned(&self, v: V3) -> V3 {
        let y = cross(self.z, self.x);
        let clean = |v: f64| if v.abs() < 1e-9 { 0.0 } else { v };
        [
            clean(dot(v, self.x)),
            clean(dot(v, y)),
            clean(dot(v, self.z)),
        ]
    }
}

/// The products and the joined ports, each a product and a port of it: what comes out of the
/// first goes into the second.
pub struct Parts<'a> {
    pub parts: Vec<Part<'a>>,
    pub joints: Vec<[(usize, usize); 2]>,
}

/// The size of a run as it is drawn.
fn drawn(s: &Segment) -> Size {
    s.size().unwrap_or(Size::Round(THIN_MM))
}

fn outline(size: Size, wall: Option<f64>) -> Outline {
    match size {
        Size::Round(d) => Outline::Round { d, wall },
        Size::Rect(w, h) => Outline::Rect { w, h },
    }
}

/// The outside of the fitting over a pipe.
fn socket(size: Size) -> Outline {
    match size {
        Size::Round(d) => Outline::Round {
            d: d * SOCKET_WIDER,
            wall: None,
        },
        Size::Rect(w, h) => Outline::Rect {
            w: w * SOCKET_WIDER,
            h: h * SOCKET_WIDER,
        },
    }
}

/// A run as it is drawn: its legs with no two in one line.
struct Run<'a> {
    of: &'a Segment,
    net: NetKind,
    points: Vec<V3>,
    /// The direction of every leg.
    ways: Vec<V3>,
    /// The way across every leg that the width of a duct lies: level where the duct lies, and
    /// kept through every turn, so that a flat duct is not twisted.
    flats: Vec<V3>,
    /// What the fittings at its two ends take of the first and of the last leg.
    cut: [f64; 2],
}

impl Run<'_> {
    fn legs(&self) -> usize {
        self.ways.len()
    }

    fn leg(&self, i: usize) -> f64 {
        length(sub(self.points[i + 1], self.points[i]))
    }
}

/// Between two directions: the cosine and the sine of the turn from one to the other.
fn turn(a: V3, b: V3) -> (f64, f64) {
    (dot(a, b), length(cross(a, b)))
}

/// It goes on straight.
const STRAIGHT_SIN: f64 = 1e-6;

/// `v` turned as `a` is turned to become `b`.
fn turned_along(v: V3, a: V3, b: V3) -> V3 {
    let (cos, sin) = turn(a, b);
    if sin < STRAIGHT_SIN {
        return v;
    }
    let k = unit(cross(a, b));
    let (side, on) = (cross(k, v), dot(k, v) * (1.0 - cos));
    let part = |i: usize| v[i] * cos + side[i] * sin + k[i] * on;
    unit([part(0), part(1), part(2)])
}

fn flats(ways: &[V3]) -> Vec<V3> {
    let upright = |u: &&V3| u[0] == 0.0 && u[1] == 0.0;
    // An upright duct is turned to suit the first leg that lies.
    let first = ways.iter().find(|u| !upright(u)).unwrap_or(&ways[0]);
    let mut out = vec![across(*first)];
    for w in ways.windows(2) {
        let last = out[out.len() - 1];
        out.push(match (upright(&&w[0]), upright(&&w[1])) {
            (_, false) => across(w[1]),
            (false, true) => turned_along(last, w[0], w[1]),
            (true, true) => last,
        });
    }
    out
}

fn runs(p: &Project) -> BTreeMap<&str, Run<'_>> {
    let mut out = BTreeMap::new();
    for s in &p.mep.segments {
        let Some(net) = p.mep.net(&s.net) else {
            continue;
        };
        let mut points: Vec<V3> = Vec::new();
        for q in s.path.iter().map(|q| point(*q)) {
            if points.last() == Some(&q) {
                continue;
            }
            if let [.., a, b] = points[..] {
                let (cos, sin) = turn(unit(sub(b, a)), unit(sub(q, b)));
                if cos > 0.0 && sin < STRAIGHT_SIN {
                    points.pop();
                }
            }
            points.push(q);
        }
        if points.len() < 2 {
            continue;
        }
        let ways: Vec<V3> = points.windows(2).map(|w| unit(sub(w[1], w[0]))).collect();
        let run = Run {
            of: s,
            net: net.kind,
            points,
            flats: flats(&ways),
            ways,
            cut: [0.0; 2],
        };
        out.insert(s.id.as_str(), run);
    }
    out
}

/// A pipe that comes to a fitting: which end of which run, the way it goes from the middle of
/// the fitting, the way its width lies, and the most the fitting may take of it.
struct Arm<'a> {
    end: End<'a>,
    way: V3,
    flat: V3,
    most: f64,
    size: Size,
}

/// A round turn from `from` to `to`: how far it reaches along both, and how round it is; none
/// where the pipes are too short for one.
fn rounded(from: V3, to: V3, size: Size, most: f64) -> Option<(f64, Turn)> {
    let (cos, sin) = turn(from, to);
    // The tangent of half the angle.
    let half = sin / (1.0 + cos);
    let reach = (BEND_RADII * size.most() * half).min(most);
    let radius = reach / half;
    let fits = cos > -0.999 && radius > size.most() * 0.51;
    let angle = libm::atan2(sin, cos);
    fits.then_some((reach, Turn { angle, radius }))
}

/// The body of a turn from `from` to `to`, in its own axes: Z along `from`, X towards the
/// middle of the turn; and that X. The width of a duct lies along `flat`, as in the straight
/// one before it.
fn elbow(from: V3, to: V3, flat: V3, size: Size, wall: Option<f64>, t: Turn) -> (V3, Solid) {
    let inwards = unit(along(to, from, 0.0 - dot(from, to)));
    // A round pipe has no width to keep.
    let x = match size {
        Size::Round(_) => [1.0, 0.0, 0.0],
        Size::Rect(..) => [dot(flat, inwards), dot(flat, cross(from, inwards)), 0.0],
    };
    let solid = Solid::Turned {
        outline: outline(size, wall),
        at: [0.0; 3],
        z: [0.0, 0.0, 1.0],
        x,
        to: [1.0, 0.0, 0.0],
        radius: t.radius,
        angle: t.angle,
    };
    (inwards, solid)
}

/// A straight piece from `at` along `z` in a product that is not turned.
fn rod(outline: Outline, at: V3, z: V3, x: V3, depth: f64) -> Solid {
    Solid::Straight {
        outline,
        at,
        z,
        x,
        depth,
    }
}

/// The classes of the pieces of a net: straight, a fitting.
fn classes(net: NetKind) -> (&'static str, &'static str) {
    match net {
        NetKind::ExhaustDuct => (IFCDUCTSEGMENT, IFCDUCTFITTING),
        NetKind::Control => (IFCCABLESEGMENT, IFCCABLEFITTING),
        _ => (IFCPIPESEGMENT, IFCPIPEFITTING),
    }
}

pub const IFCPIPESEGMENT: &str = "IFCPIPESEGMENT";
pub const IFCPIPEFITTING: &str = "IFCPIPEFITTING";
pub const IFCDUCTSEGMENT: &str = "IFCDUCTSEGMENT";
pub const IFCDUCTFITTING: &str = "IFCDUCTFITTING";
pub const IFCCABLESEGMENT: &str = "IFCCABLESEGMENT";
pub const IFCCABLEFITTING: &str = "IFCCABLEFITTING";
pub const IFCUNITARYEQUIPMENT: &str = "IFCUNITARYEQUIPMENT";
pub const IFCPUMP: &str = "IFCPUMP";
pub const IFCVALVE: &str = "IFCVALVE";
pub const IFCAIRTERMINAL: &str = "IFCAIRTERMINAL";
pub const IFCFAN: &str = "IFCFAN";
pub const IFCELECTRICAPPLIANCE: &str = "IFCELECTRICAPPLIANCE";
pub const IFCWASTETERMINAL: &str = "IFCWASTETERMINAL";
pub const IFCDISTRIBUTIONPORT: &str = "IFCDISTRIBUTIONPORT";

type Class = (&'static str, &'static str, Option<&'static str>);

/// The class of a device, its predefined type and, where IFC has no word for it, ours.
pub fn device_class(e: &Equipment) -> Class {
    let own = |class, word| (class, "USERDEFINED", Some(word));
    match e.kind {
        EquipmentKind::Odu => (IFCUNITARYEQUIPMENT, "AIRCONDITIONINGUNIT", None),
        EquipmentKind::Idu => (IFCUNITARYEQUIPMENT, "SPLITSYSTEM", None),
        EquipmentKind::Ms => own(IFCUNITARYEQUIPMENT, "MS_BOX"),
        EquipmentKind::Hydro => own(IFCUNITARYEQUIPMENT, "HYDRO_MODULE"),
        EquipmentKind::Tank => (crate::ifc_map::IFCTANK, "STORAGE", None),
        EquipmentKind::Expansion => (crate::ifc_map::IFCTANK, "EXPANSION", None),
        EquipmentKind::Pump => (IFCPUMP, "CIRCULATOR", None),
        EquipmentKind::Valve => (IFCVALVE, valve_type(e.valve), None),
        EquipmentKind::Manifold => (IFCPIPEFITTING, "JUNCTION", None),
        EquipmentKind::AirInlet => (IFCAIRTERMINAL, "LOUVRE", None),
        EquipmentKind::ExhaustFan => (IFCFAN, "PROPELLORAXIAL", None),
        EquipmentKind::Hood => own(IFCFAN, "KITCHEN_HOOD"),
    }
}

/// `IfcValveTypeEnum` of a valve.
pub fn valve_type(kind: Option<ValveKind>) -> &'static str {
    match kind {
        Some(ValveKind::Isolating) => "ISOLATING",
        Some(ValveKind::Check) => "CHECK",
        Some(ValveKind::PressureRelief) => "PRESSURERELIEF",
        Some(ValveKind::PressureReducing) => "PRESSUREREDUCING",
        Some(ValveKind::Mixing) => "MIXING",
        Some(ValveKind::AirRelease) => "AIRRELEASE",
        Some(ValveKind::Drain) => "DRAWOFFCOCK",
        None => "NOTDEFINED",
    }
}

/// The class of an appliance and its predefined type.
pub fn fixture_class(kind: FixtureKind) -> Class {
    let sanitary = |ty| (crate::ifc_map::IFCSANITARYTERMINAL, ty, None);
    match kind {
        FixtureKind::Wc => sanitary("TOILETPAN"),
        FixtureKind::Washbasin => sanitary("WASHHANDBASIN"),
        FixtureKind::Bath => sanitary("BATH"),
        FixtureKind::Shower => sanitary("SHOWER"),
        FixtureKind::KitchenSink => sanitary("SINK"),
        FixtureKind::Dishwasher => (IFCELECTRICAPPLIANCE, "DISHWASHER", None),
        FixtureKind::WashingMachine => (IFCELECTRICAPPLIANCE, "WASHINGMACHINE", None),
        FixtureKind::Hob => (IFCELECTRICAPPLIANCE, "ELECTRICCOOKER", None),
        FixtureKind::FloorDrain => (IFCWASTETERMINAL, "FLOORTRAP", None),
        FixtureKind::HoseTap => (IFCVALVE, "FAUCET", None),
    }
}

/// The class of a fitting and its predefined type.
pub fn fitting_class(kind: FittingKind, net: NetKind) -> Class {
    let class = classes(net).1;
    match kind {
        // A cable has no bend of its own.
        FittingKind::Bend if class == IFCCABLEFITTING => (class, "CONNECTOR", None),
        FittingKind::Bend => (class, "BEND", None),
        FittingKind::Tee | FittingKind::BranchJoint => (class, "JUNCTION", None),
        FittingKind::Reducer => (class, "TRANSITION", None),
        FittingKind::Adapter | FittingKind::Coupling => (class, "CONNECTOR", None),
        FittingKind::Cleanout => (class, "USERDEFINED", Some("CLEANOUT")),
        FittingKind::Cap => (class, "USERDEFINED", Some("CAP")),
    }
}

/// The box a device is drawn as while its maker's size is not known: width, depth, height.
fn device_box(e: &Equipment) -> [f64; 3] {
    if let Some([w, d, h]) = e.size_mm {
        return [w.0 as f64, d.0 as f64, h.0 as f64];
    }
    match e.kind {
        EquipmentKind::Valve => [60.0, 60.0, 80.0],
        EquipmentKind::Pump => [150.0, 150.0, 150.0],
        EquipmentKind::AirInlet | EquipmentKind::ExhaustFan => [200.0, 100.0, 200.0],
        EquipmentKind::Manifold => [400.0, 60.0, 60.0],
        _ => [500.0; 3],
    }
}

fn fixture_box(x: &Fixture) -> [f64; 3] {
    if let Some([w, d, h]) = x.size_mm {
        return [w.0 as f64, d.0 as f64, h.0 as f64];
    }
    match x.kind {
        FixtureKind::FloorDrain => [100.0, 100.0, 60.0],
        FixtureKind::HoseTap => [60.0, 100.0, 80.0],
        _ => [500.0; 3],
    }
}

/// Which way the medium goes through a port nobody has joined; `Unknown` where the port alone
/// does not say it.
fn meant(appliance: bool, name: PortName) -> Flow {
    match name.kind {
        k if k.line().is_some() => Flow::Both,
        PortKind::Control => Flow::Both,
        PortKind::Waste | PortKind::Condensate | PortKind::LoopOut => Flow::Source,
        PortKind::LoopIn => Flow::Sink,
        PortKind::Cold | PortKind::Hot if appliance => Flow::Sink,
        _ => Flow::Unknown,
    }
}

/// A device or an appliance as a box or, where it is a tank as wide as it is deep, a cylinder.
fn standing<'a>(
    of: Of<'a>,
    class: Class,
    pos: Xyz,
    deg: f64,
    size: [f64; 3],
    round: bool,
    ports: impl Iterator<Item = (PortName, Xyz)>,
) -> Part<'a> {
    let (minus_sin, cos) = sikkatu_geom::from_north(deg);
    let [w, d, h] = size;
    let z = [0.0, 0.0, 1.0];
    let outline = match round && w == d {
        true => Outline::Round { d: w, wall: None },
        false => Outline::Rect { w, h: d },
    };
    let appliance = matches!(of, Of::Appliance(_));
    let mut part = Part {
        class: class.0,
        predefined: class.1,
        word: class.2,
        key: vec![of.id().to_string()],
        of,
        at: point(pos),
        z,
        x: [cos + 0.0, 0.0 - minus_sin, 0.0],
        solids: vec![Solid::Straight {
            outline,
            at: [0.0; 3],
            z,
            x: [1.0, 0.0, 0.0],
            depth: h,
        }],
        ports: Vec::new(),
        length: None,
        turn: None,
        low: pos.2 .0 as f64,
    };
    for (name, q) in ports {
        let at = point(q);
        // Out of the face the port is nearest to.
        let [x, y, up] = part.local(at);
        let [x, y, up] = [x / w, y / d, up / h - 0.5];
        let y_axis = cross(z, part.x);
        let out = if up.abs() >= x.abs().max(y.abs()) {
            if up < 0.0 {
                back(z)
            } else {
                z
            }
        } else if x.abs() >= y.abs() {
            if x < 0.0 {
                back(part.x)
            } else {
                part.x
            }
        } else if y < 0.0 {
            back(y_axis)
        } else {
            y_axis
        };
        let flow = meant(appliance, name);
        part.ports.push(Port {
            name: name.to_string(),
            at,
            way: if flow == Flow::Sink { back(out) } else { out },
            flow,
            net: name.kind.net(),
            line: name.kind.line(),
            size: None,
        });
    }
    part
}

/// A fitting and what it takes of the pipes that come to it.
struct Joined<'a> {
    part: Part<'a>,
    /// Of every pipe: the port that meets it and how much of it is taken.
    cuts: Vec<(End<'a>, usize, f64)>,
}

fn fitting<'a>(f: &'a Fitting, net: NetKind, line: Option<Line>, arms: Vec<Arm<'a>>) -> Joined<'a> {
    let (class, predefined, word) = fitting_class(f.kind, net);
    let middle = point(f.pos_mm);
    let mut part = Part {
        class,
        predefined,
        word,
        key: vec![f.id.to_string()],
        of: Of::Fitting(f),
        at: middle,
        z: [0.0, 0.0, 1.0],
        x: [1.0, 0.0, 0.0],
        solids: Vec::new(),
        ports: Vec::new(),
        length: None,
        turn: None,
        low: middle[2],
    };
    let largest = arms.iter().map(|a| a.size.most()).fold(0.0, f64::max);
    let sizes = match f.kind {
        FittingKind::Bend | FittingKind::Tee | FittingKind::BranchJoint => ARM_SIZES,
        FittingKind::Cap => SOCKET_SIZES / 2.0,
        _ => SOCKET_SIZES,
    };
    let mut reach: Vec<f64> = arms.iter().map(|a| (sizes * largest).min(a.most)).collect();
    if let (FittingKind::Bend, [a, b]) = (f.kind, &arms[..]) {
        // What comes along `a` goes on along `b`.
        let size = if a.size.most() >= b.size.most() {
            a.size
        } else {
            b.size
        };
        let round = rounded(back(a.way), b.way, size, a.most.min(b.most));
        if let Some((r, t)) = round.filter(|_| turn(back(a.way), b.way).1 > STRAIGHT_SIN) {
            let from = back(a.way);
            let (x, solid) = elbow(from, b.way, a.flat, size, None, t);
            reach = vec![r, r];
            part.at = along(middle, a.way, r);
            part.z = from;
            part.x = x;
            part.solids.push(solid);
            part.turn = Some(t);
        }
    }
    if part.solids.is_empty() {
        for (a, r) in arms.iter().zip(&reach) {
            let body = rod(socket(a.size), [0.0; 3], a.way, a.flat, *r);
            part.solids.push(body);
        }
    }
    if part.solids.is_empty() {
        // Nothing comes to it yet.
        let bare = socket(Size::Round(25.0));
        let body = rod(bare, [0.0; 3], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0], 25.0);
        part.solids.push(body);
    }
    let mut cuts = Vec::new();
    for (n, (a, r)) in arms.iter().zip(&reach).enumerate() {
        let out = matches!(a.end, End::Start(_));
        let flow = match (net.one_way(), out) {
            (false, _) => Flow::Both,
            (true, true) => Flow::Source,
            (true, false) => Flow::Sink,
        };
        part.ports.push(Port {
            name: (n + 1).to_string(),
            at: along(middle, a.way, *r),
            way: if flow == Flow::Sink {
                back(a.way)
            } else {
                a.way
            },
            flow,
            net,
            line,
            size: Some(a.size),
        });
        part.low = part.low.min(middle[2] + a.way[2] * r);
        cuts.push((a.end, n, *r));
    }
    Joined { part, cuts }
}

/// The pieces of a run: straight pipes and the bends between them, one after another.
fn pieces<'a>(run: &Run<'a>) -> Vec<Part<'a>> {
    let s = run.of;
    let (straight, bend) = classes(run.net);
    let size = drawn(s);
    let wall = s.wall_mm.map(|w| w.0);
    let (come, go) = match run.net.one_way() {
        true => (Flow::Sink, Flow::Source),
        false => (Flow::Both, Flow::Both),
    };
    let port = |name: &str, at: V3, way: V3, flow: Flow| Port {
        name: name.to_string(),
        at,
        // Out of the product where the medium goes both ways.
        way: if flow == Flow::Both && name == START {
            back(way)
        } else {
            way
        },
        flow,
        net: run.net,
        line: s.pipe,
        size: s.size(),
    };
    let legs = run.legs();
    // How much of the legs before and after every inner point its bend takes. A cable is laid
    // round the corner, with no piece made for it.
    let laid = run.net == NetKind::Control;
    let bends: Vec<(f64, Option<Turn>)> = (1..legs)
        .map(|i| {
            if laid {
                return (0.0, None);
            }
            let most = MOST_OF_LEG * run.leg(i - 1).min(run.leg(i));
            let (from, to) = (run.ways[i - 1], run.ways[i]);
            match rounded(from, to, size, most) {
                Some((reach, t)) => (reach, Some(t)),
                // It turns back on itself, or the legs are too short for a round bend.
                None if turn(from, to).0 < -0.999 => (0.0, None),
                None => (most.min(size.most()), None),
            }
        })
        .collect();
    let mut out: Vec<Part> = Vec::new();
    for i in 0..legs {
        let way = run.ways[i];
        let before = if i == 0 { run.cut[0] } else { bends[i - 1].0 };
        let after = if i + 1 == legs {
            run.cut[1]
        } else {
            bends[i].0
        };
        let from = along(run.points[i], way, before);
        let to = along(run.points[i + 1], way, 0.0 - after);
        let long = length(sub(to, from));
        let n = (i + 1).to_string();
        let key = match i {
            0 => vec![s.id.to_string()],
            _ => vec![s.id.to_string(), "leg".into(), n.clone()],
        };
        out.push(Part {
            class: straight,
            predefined: if laid { "CABLESEGMENT" } else { "RIGIDSEGMENT" },
            word: None,
            key,
            of: Of::Run(s),
            at: from,
            z: way,
            x: run.flats[i],
            solids: vec![Solid::Straight {
                outline: outline(size, wall),
                at: [0.0; 3],
                z: [0.0, 0.0, 1.0],
                x: [1.0, 0.0, 0.0],
                depth: long,
            }],
            ports: vec![port(START, from, way, come), port(FINISH, to, way, go)],
            length: Some(long),
            turn: None,
            low: from[2].min(to[2]),
        });
        if i + 1 == legs || (bends[i].0 == 0.0 && bends[i].1.is_none()) {
            continue;
        }
        let next = run.ways[i + 1];
        let corner = run.points[i + 1];
        let (reach, t) = bends[i];
        let end = along(corner, next, reach);
        let (at, z, x, solids, long) = match t {
            Some(t) => {
                let (x, solid) = elbow(way, next, run.flats[i], size, wall, t);
                (to, way, x, vec![solid], t.angle * t.radius)
            }
            None => {
                let o = outline(size, wall);
                let one = rod(o, [0.0; 3], way, run.flats[i], reach);
                let other = rod(o, sub(corner, to), next, run.flats[i + 1], reach);
                let solids = vec![one, other];
                (to, [0.0, 0.0, 1.0], [1.0, 0.0, 0.0], solids, 2.0 * reach)
            }
        };
        out.push(Part {
            class: bend,
            predefined: "BEND",
            word: None,
            key: vec![s.id.to_string(), "bend".into(), n],
            of: Of::Run(s),
            at,
            z,
            x,
            solids,
            ports: vec![port(START, to, way, come), port(FINISH, end, next, go)],
            length: Some(long),
            turn: t,
            low: to[2].min(end[2]),
        });
    }
    out
}

/// The names of the two ports of a pipe.
const START: &str = "start";
const FINISH: &str = "finish";

/// Every product of the services, in the order of the ids: devices, runs, fittings,
/// appliances; and the ports that are joined.
pub fn parts(p: &Project) -> Parts<'_> {
    let mut parts: Vec<Part> = Vec::new();
    let mut joints: Vec<[(usize, usize); 2]> = Vec::new();
    if p.mep.element_count() == 0 {
        return Parts { parts, joints };
    }
    let mut runs = runs(p);
    let all = meetings(p);
    // The fittings first: they say where the pipes stop.
    let mut fittings: BTreeMap<&str, Joined> = BTreeMap::new();
    for m in &all {
        let Some(id) = m.fitting() else { continue };
        let Some(f) = p.mep.fittings.iter().find(|f| &f.id == id) else {
            continue;
        };
        let mut arms = Vec::new();
        for end in &m.ends {
            let Some(run) = runs.get(end.id()) else {
                continue;
            };
            let last = run.legs() - 1;
            let (way, leg) = match end {
                End::Start(_) => (run.ways[0], 0),
                End::Finish(_) => (back(run.ways[last]), last),
                _ => continue,
            };
            arms.push(Arm {
                end: *end,
                way,
                flat: run.flats[leg],
                most: MOST_OF_LEG * run.leg(leg),
                size: drawn(run.of),
            });
        }
        // The pipe the medium comes by first: what comes along it goes on along the others.
        arms.sort_by_key(|a| (matches!(a.end, End::Start(_)), a.end));
        let joined = fitting(f, m.kind, m.line, arms);
        for (end, _, cut) in &joined.cuts {
            if let Some(run) = runs.get_mut(end.id()) {
                run.cut[usize::from(matches!(end, End::Finish(_)))] = *cut;
            }
        }
        fittings.insert(f.id.as_str(), joined);
    }
    // Where every end of the model is in the products.
    let mut ends: BTreeMap<End, (usize, usize)> = BTreeMap::new();
    for e in by_number(&p.mep.equipment, |e| e.id.as_str()) {
        for (n, name) in e.ports.keys().enumerate() {
            ends.insert(End::Device(&e.id, *name), (parts.len(), n));
        }
        let round = matches!(e.kind, EquipmentKind::Tank | EquipmentKind::Expansion);
        let ports = e.ports.iter().map(|(n, q)| (*n, *q));
        let size = device_box(e);
        let of = Of::Device(e);
        parts.push(standing(
            of,
            device_class(e),
            e.pos_mm,
            e.rot_deg.0,
            size,
            round,
            ports,
        ));
    }
    for s in by_number(&p.mep.segments, |s| s.id.as_str()) {
        let Some(run) = runs.get(s.id.as_str()) else {
            continue;
        };
        let first = parts.len();
        parts.extend(pieces(run));
        ends.insert(End::Start(&s.id), (first, 0));
        ends.insert(End::Finish(&s.id), (parts.len() - 1, 1));
        joints.extend((first + 1..parts.len()).map(|n| [(n - 1, 1), (n, 0)]));
    }
    let mut at_fitting: BTreeMap<(&str, End), (usize, usize)> = BTreeMap::new();
    for f in by_number(&p.mep.fittings, |f| f.id.as_str()) {
        let joined = fittings.remove(f.id.as_str()).unwrap_or_else(|| {
            let net = p.mep.net(&f.net).map_or(NetKind::Control, |n| n.kind);
            fitting(f, net, None, Vec::new())
        });
        for (end, port, _) in &joined.cuts {
            at_fitting.insert((f.id.as_str(), *end), (parts.len(), *port));
        }
        ends.insert(End::Fitting(&f.id), (parts.len(), usize::MAX));
        parts.push(joined.part);
    }
    for x in by_number(&p.mep.fixtures, |x| x.id.as_str()) {
        for (n, name) in x.ports.keys().enumerate() {
            ends.insert(End::Appliance(&x.id, *name), (parts.len(), n));
        }
        let ports = x.ports.iter().map(|(n, q)| (*n, *q));
        let size = fixture_box(x);
        let of = Of::Appliance(x);
        parts.push(standing(
            of,
            fixture_class(x.kind),
            x.pos_mm,
            x.rot_deg.0,
            size,
            false,
            ports,
        ));
    }
    for m in &all {
        for (a, b) in m.joints() {
            let (Some(&one), Some(&other)) = (ends.get(&a), ends.get(&b)) else {
                continue;
            };
            let one = match a {
                End::Fitting(id) => match at_fitting.get(&(id.as_str(), b)) {
                    Some(&port) => port,
                    // A device right on the fitting: a port where it touches.
                    None => {
                        let mut port = parts[other.0].ports[other.1].clone();
                        port.flow = port.flow.opposite();
                        port.way = back(port.way);
                        let at = &mut parts[one.0].ports;
                        port.name = (at.len() + 1).to_string();
                        at.push(port);
                        (one.0, at.len() - 1)
                    }
                },
                _ => one,
            };
            joints.push(joined(&mut parts, one, other));
        }
    }
    through(&mut parts, &mut joints);
    joints.sort();
    Parts { parts, joints }
}

/// What comes into a device in the line goes out of it on the other side: so the way it flows
/// is known between two devices with no pipe between them, a valve on a valve.
fn through(parts: &mut [Part], joints: &mut [[(usize, usize); 2]]) {
    loop {
        let mut more = false;
        for x in parts.iter_mut().filter(|x| matches!(x.of, Of::Device(_))) {
            for n in 0..x.ports.len() {
                let net = x.ports[n].net;
                let mut line = (0..x.ports.len()).filter(|&k| k != n && x.ports[k].net == net);
                let (Some(other), None) = (line.next(), line.next()) else {
                    continue;
                };
                let flow = x.ports[other].flow.opposite();
                let known = matches!(flow, Flow::Source | Flow::Sink);
                if x.ports[n].flow == Flow::Unknown && known {
                    x.ports[n].flow = flow;
                    if flow == Flow::Sink {
                        x.ports[n].way = back(x.ports[n].way);
                    }
                    more = true;
                }
            }
        }
        for pair in joints.iter_mut() {
            let [a, b] = pair.map(|(part, port)| parts[part].ports[port].flow);
            if a != Flow::Unknown && b != Flow::Unknown {
                continue;
            }
            if a != Flow::Unknown || b != Flow::Unknown {
                *pair = joined(parts, pair[0], pair[1]);
                more = true;
            }
        }
        if !more {
            return;
        }
    }
}

/// Makes the two ports of a joint fit each other, and puts first the one the medium comes out
/// of. A run and a fitting know the way it flows; a device learns it from them.
fn joined(parts: &mut [Part], one: (usize, usize), other: (usize, usize)) -> [(usize, usize); 2] {
    let knows = |x: (usize, usize), parts: &[Part]| {
        !matches!(parts[x.0].of, Of::Device(_) | Of::Appliance(_))
    };
    let (teacher, pupil) = match (knows(one, parts), knows(other, parts)) {
        (false, true) => (other, one),
        (true, false) => (one, other),
        // Two devices: the one whose port says something.
        (false, false) if parts[one.0].ports[one.1].flow == Flow::Unknown => (other, one),
        (false, false) => (one, other),
        (true, true) => (one, other),
    };
    if !knows(pupil, parts) {
        let from = parts[teacher.0].ports[teacher.1].clone();
        let to = &mut parts[pupil.0].ports[pupil.1];
        to.flow = from.flow.opposite();
        to.way = match from.flow {
            Flow::Source | Flow::Sink => from.way,
            Flow::Both | Flow::Unknown => back(from.way),
        };
        to.size = to.size.or(from.size);
    }
    match parts[one.0].ports[one.1].flow {
        Flow::Sink => [other, one],
        _ => [one, other],
    }
}
