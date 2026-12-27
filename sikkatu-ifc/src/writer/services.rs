// SPDX-License-Identifier: AGPL-3.0-or-later
//! The building services in the file (PR 8.2): the products and the ports of [`crate::mep`],
//! what joins them, the systems they are of, and the openings with their sleeves.
//!
//! The class, the predefined type and the property sets are those of the standard, checked by
//! `openbim-ifc`; what the standard has no word for goes into sets of our own, which start with
//! `SKT_`: `Pset_` is kept for its own. Every system has a colour of its own, so a drawing of
//! the pipes reads without a click.

use super::*;
use crate::mep::{self, Of, Outline, Part, Parts, Port, Solid, V3};
use sikkatu_model::mep::{Hole, Line, MepOpening, NetKind, PipeMaterial, Segment, Size, Sleeve};

/// How an opening is cut in a wall, a slab or a footing.
#[derive(Clone, Copy)]
pub(super) enum Cut {
    /// Across the thickness, `from` one side to the other as the axis of the host has them; its
    /// origin is `zero` above what the height of the opening is measured from.
    Side {
        from: f64,
        thickness: f64,
        zero: f64,
    },
    /// From above down; the origin of the host is its underside.
    Down { thickness: f64 },
}

/// A wall, a slab or a footing as an opening sees it.
#[derive(Clone, Copy)]
pub(super) struct Host {
    pub entity: EntityId,
    pub place: EntityId,
    pub cut: Cut,
}

/// The colour of a system: red, green, blue. The water that people use is blue and red, waste
/// is brown, the three lines of refrigerant are three violets.
fn colour(net: NetKind, line: Option<Line>) -> (&'static str, [f64; 3]) {
    match (net, line) {
        (NetKind::Refrigerant, Some(Line::GasLow)) => ("refrigerant gas_low", [0.62, 0.52, 0.86]),
        (NetKind::Refrigerant, Some(Line::GasHigh)) => ("refrigerant gas_high", [0.78, 0.32, 0.78]),
        (NetKind::Refrigerant, Some(Line::Gas)) => ("refrigerant gas", [0.62, 0.52, 0.86]),
        (NetKind::Refrigerant, _) => ("refrigerant liquid", [0.4, 0.24, 0.66]),
        (NetKind::Condensate, _) => ("condensate", [0.36, 0.74, 0.72]),
        (NetKind::ColdWater, _) => ("cold_water", [0.13, 0.45, 0.85]),
        (NetKind::HotWater, _) => ("hot_water", [0.85, 0.18, 0.16]),
        (NetKind::HotRecirc, _) => ("hot_recirc", [0.95, 0.55, 0.6]),
        (NetKind::HydroLoop, _) => ("hydro_loop", [0.95, 0.56, 0.1]),
        (NetKind::Sewer, _) => ("sewer", [0.45, 0.3, 0.18]),
        (NetKind::ExhaustDuct, _) => ("exhaust_duct", [0.6, 0.67, 0.7]),
        (NetKind::Control, _) => ("control", [0.93, 0.82, 0.2]),
    }
}
const DEVICE: (&str, [f64; 3]) = ("device", [0.82, 0.84, 0.87]);
const APPLIANCE: (&str, [f64; 3]) = ("appliance", [0.96, 0.96, 0.98]);
const SLEEVE: (&str, [f64; 3]) = ("sleeve", [0.5, 0.52, 0.55]);

/// `IfcDistributionSystemEnum` of a net.
pub(super) fn system_type(net: NetKind) -> &'static str {
    match net {
        NetKind::Refrigerant => "REFRIGERATION",
        NetKind::Condensate => "DRAINAGE",
        NetKind::ColdWater => "DOMESTICCOLDWATER",
        NetKind::HotWater | NetKind::HotRecirc => "DOMESTICHOTWATER",
        NetKind::HydroLoop => "HEATING",
        NetKind::Sewer => "SEWAGE",
        NetKind::ExhaustDuct => "EXHAUST",
        NetKind::Control => "CONTROL",
    }
}

/// `IfcDistributionPortTypeEnum` of a net.
fn port_type(net: NetKind) -> &'static str {
    match net {
        NetKind::ExhaustDuct => "DUCT",
        NetKind::Control => "CABLE",
        _ => "PIPE",
    }
}

/// The name of a material and its category.
fn material_name(m: PipeMaterial) -> (&'static str, &'static str) {
    match m {
        PipeMaterial::Copper => ("Copper", "copper"),
        PipeMaterial::Polypropylene => ("Polypropylene", "plastic"),
        PipeMaterial::Pvc => ("PVC-U", "plastic"),
        PipeMaterial::Polyethylene => ("Polyethylene", "plastic"),
        PipeMaterial::Steel => ("Steel", "steel"),
        PipeMaterial::GalvanizedSteel => ("Galvanized steel", "steel"),
        PipeMaterial::StainlessSteel => ("Stainless steel", "steel"),
        PipeMaterial::Aluminium => ("Aluminium", "aluminium"),
    }
}

/// Pipes of plastic and of copper are called by their outside, those of steel by a nominal
/// size the outside does not give.
fn called_by_outside(m: Option<PipeMaterial>) -> bool {
    !matches!(
        m,
        Some(PipeMaterial::Steel | PipeMaterial::GalvanizedSteel | PipeMaterial::StainlessSteel)
    )
}

/// The inside of a round pipe.
fn inside(s: &Segment) -> Option<f64> {
    match (s.size(), s.wall_mm) {
        (Some(Size::Round(d)), Some(w)) => Some(d - 2.0 * w.0),
        _ => None,
    }
}

/// A size as a schedule names it: `D110 mm`, `300x100 mm`.
fn size_text(size: Size) -> String {
    let n = sikkatu_model::canonical::canonical_f64;
    match size {
        Size::Round(d) => format!("D{} mm", n(d)),
        Size::Rect(w, h) => format!("{}x{} mm", n(w), n(h)),
    }
}

/// The size in our own set, by the names SikkatuCAD reads.
fn size_props(size: Size) -> Vec<(&'static str, Prop)> {
    match size {
        Size::Round(d) => vec![("NominalDiameter", Prop::Length(d))],
        Size::Rect(w, h) => vec![
            ("NominalWidth", Prop::Length(w)),
            ("NominalHeight", Prop::Length(h)),
        ],
    }
}

/// The area inside an outline and the length of its edge, mm2 and mm.
fn measures(size: Size) -> (f64, f64) {
    let pi = std::f64::consts::PI;
    match size {
        Size::Round(d) => (pi * d * d / 4.0, pi * d),
        Size::Rect(w, h) => (w * h, 2.0 * (w + h)),
    }
}

const MM2_IN_M2: f64 = 1e6;

impl Writer<'_> {
    /// Everything of the block `mep`, after the house it is in.
    pub(super) fn services(&mut self, building: EntityId) {
        let p = self.p;
        if p.mep.element_count() == 0 {
            return;
        }
        let all = mep::parts(p);
        let mut entities = Vec::new();
        let mut ports: Vec<Vec<EntityId>> = Vec::new();
        for part in &all.parts {
            let (e, own) = self.part(part);
            entities.push(e);
            ports.push(own);
        }
        for pair in &all.joints {
            let [one, other] = pair.map(|(part, port)| ports[part][port]);
            let name = |(part, port): (usize, usize)| {
                let x = &all.parts[part];
                format!("{} {}", x.key().join(" "), x.ports[port].name)
            };
            let (a, b) = (name(pair[0]), name(pair[1]));
            self.ent(
                "IfcRelConnectsPorts",
                vec![
                    ("GlobalId", t(&self.gid(&["joins", &a, &b]))),
                    ("RelatingPort", r(one)),
                    ("RelatedPort", r(other)),
                ],
            );
        }
        self.of_elements(&all, &entities);
        self.systems(&all, &entities, building);
        for o in by_number(&p.mep.openings, |o| o.id.as_str()) {
            self.mep_opening(o, &all);
        }
    }

    /// One product with its body and its ports.
    fn part(&mut self, x: &Part) -> (EntityId, Vec<EntityId>) {
        let storey = self.storey_at(x.low.floor() as i64);
        let Some((pl, elevation)) = self.storey(&storey) else {
            return (EntityId(0), vec![EntityId(0); x.ports.len()]);
        };
        let at = [x.at[0], x.at[1], x.at[2] - mm(elevation)];
        let level = x.z == UP && x.x == X;
        let place = match level {
            true => self.place(Some(pl), at, None, None),
            false => self.place(Some(pl), at, Some(x.z), Some(x.x)),
        };
        let paint = match x.of {
            Of::Device(_) => DEVICE,
            Of::Appliance(_) => APPLIANCE,
            Of::Run(s) => colour(self.kind_of(&s.net), s.pipe),
            Of::Fitting(f) => {
                let line = x.ports.first().and_then(|q| q.line);
                colour(self.kind_of(&f.net), line)
            }
        };
        let mut solids = Vec::new();
        for s in &x.solids {
            let solid = self.solid(s);
            self.paint(solid, paint);
            solids.push(solid);
        }
        let body = self.body(&solids);
        let name = x.key.join(" ");
        let mut draft = OccurrenceDraft::new()
            .name(&name)
            .placement(place)
            .representation(body);
        if let Some(w) = x.word {
            draft = draft.object_type(w);
        }
        let gid = self.gid(&x.key());
        let e = self.occurrence(occurrence_of(x.class), &gid, x.predefined, draft);
        self.contain(&storey, e);
        let mut ports = Vec::new();
        for q in &x.ports {
            ports.push(self.port(x, q, place));
        }
        if !ports.is_empty() {
            let mut key = vec!["ports"];
            key.extend(x.key());
            self.ent(
                "IfcRelNests",
                vec![
                    ("GlobalId", t(&self.gid(&key))),
                    ("RelatingObject", r(e)),
                    ("RelatedObjects", refs(&ports)),
                ],
            );
        }
        self.properties(x, e);
        (e, ports)
    }

    fn kind_of(&self, net: &sikkatu_model::NetId) -> NetKind {
        self.p.mep.net(net).map_or(NetKind::Control, |n| n.kind)
    }

    fn port(&mut self, x: &Part, q: &Port, place: EntityId) -> EntityId {
        let (at, way) = (x.local(q.at), x.turned(q.way));
        let pl = self.place(Some(place), at, Some(way), Some(mep_across(way)));
        let mut key = x.key();
        key.extend(["port", q.name.as_str()]);
        let e = self.ent(
            "IfcDistributionPort",
            vec![
                ("GlobalId", t(&self.gid(&key))),
                ("Name", t(&q.name)),
                ("ObjectPlacement", r(pl)),
                ("FlowDirection", en(q.flow.as_str())),
                ("PredefinedType", en(port_type(q.net))),
                ("SystemType", en(system_type(q.net))),
            ],
        );
        if let Some(size) = q.size {
            match (size, port_type(q.net)) {
                (Size::Round(d), "PIPE") => {
                    let props = vec![
                        ("NominalDiameter", Prop::Length(d)),
                        ("OuterDiameter", Prop::Length(d)),
                    ];
                    self.common(CommonSet::new("Pset_DistributionPortTypePipe", props), e);
                }
                (Size::Rect(..), "DUCT") => {
                    let set = "Pset_DistributionPortTypeDuct";
                    self.common(CommonSet::new(set, size_props(size)), e);
                }
                // The standard has no size of a round duct or of a cable for a port.
                _ => self.common(CommonSet::new("SKT_Mep", size_props(size)), e),
            }
        }
        e
    }

    // ------------------------------------------------------------------ geometry

    fn outline_of(&mut self, o: Outline) -> EntityId {
        match o {
            Outline::Round { d, wall } => {
                let radius = d / 2.0;
                let mut attrs = vec![("ProfileType", en("AREA")), ("Radius", f(radius))];
                match wall {
                    Some(w) => {
                        attrs.push(("WallThickness", f(w)));
                        self.ent("IfcCircleHollowProfileDef", attrs)
                    }
                    None => self.ent("IfcCircleProfileDef", attrs),
                }
            }
            Outline::Rect { w, h } => self.rect(0.0, 0.0, w, h, None),
        }
    }

    fn solid(&mut self, s: &Solid) -> EntityId {
        match *s {
            Solid::Straight {
                outline,
                at,
                z,
                x,
                depth,
            } => {
                let profile = self.outline_of(outline);
                let pos = match at == [0.0; 3] && z == UP && x == X {
                    true => None,
                    false => Some(self.axis(at, Some(z), Some(x))),
                };
                self.extrude(profile, depth, pos)
            }
            Solid::Turned {
                outline,
                at,
                z,
                x,
                to,
                radius,
                angle,
            } => {
                let profile = self.outline_of(outline);
                let pos = self.axis(at, Some(z), Some(x));
                // The line it turns round lies in the plane of the outline, in its axes.
                let y = cross3(z, x);
                let (tx, ty) = (dot3(to, x), dot3(to, y));
                let centre = self.point3([tx * radius, ty * radius, 0.0]);
                let line = self.dir([0.0 - ty, tx, 0.0]);
                let axis = self.ent(
                    "IfcAxis1Placement",
                    vec![("Location", r(centre)), ("Axis", r(line))],
                );
                self.ent(
                    "IfcRevolvedAreaSolid",
                    vec![
                        ("SweptArea", r(profile)),
                        ("Position", r(pos)),
                        ("Axis", r(axis)),
                        ("Angle", f(angle)),
                    ],
                )
            }
        }
    }

    /// Gives a body the colour of its system.
    fn paint(&mut self, item: EntityId, (name, rgb): (&'static str, [f64; 3])) {
        let style = match self.styles.get(name) {
            Some(&s) => s,
            None => {
                let [red, green, blue] = rgb;
                let colour = self.ent(
                    "IfcColourRgb",
                    vec![("Red", f(red)), ("Green", f(green)), ("Blue", f(blue))],
                );
                let shading = self.ent(
                    "IfcSurfaceStyleShading",
                    vec![("SurfaceColour", r(colour)), ("Transparency", f(0.0))],
                );
                let style = self.ent(
                    "IfcSurfaceStyle",
                    vec![
                        ("Name", t(name)),
                        ("Side", en("BOTH")),
                        ("Styles", refs(&[shading])),
                    ],
                );
                self.styles.insert(name, style);
                style
            }
        };
        self.ent(
            "IfcStyledItem",
            vec![("Item", r(item)), ("Styles", refs(&[style]))],
        );
    }

    // ------------------------------------------------------------------ properties

    fn properties(&mut self, x: &Part, e: EntityId) {
        match x.of {
            Of::Device(d) => {
                self.of_a_maker(d.pack.as_deref(), d.model.as_deref(), Vec::new(), e);
                self.in_room(d.room.as_ref(), e);
            }
            Of::Appliance(a) => {
                self.of_a_maker(None, a.model.as_deref(), Vec::new(), e);
                self.in_room(a.room.as_ref(), e);
            }
            Of::Fitting(k) => {
                let system = vec![("System", Prop::Label(self.net_name(&k.net)))];
                self.of_a_maker(None, k.model.as_deref(), system, e);
                if let Some(turn) = x.turn {
                    self.bend(turn, e);
                }
            }
            Of::Run(s) => self.run(x, s, e),
        }
    }

    fn net_name(&self, id: &sikkatu_model::NetId) -> String {
        let net = self.p.mep.net(id);
        net.map_or(id.as_str(), |n| n.name()).to_string()
    }

    /// The maker's package and model, with `more` in our set.
    fn of_a_maker(
        &mut self,
        pack: Option<&str>,
        model: Option<&str>,
        more: Vec<(&'static str, Prop)>,
        e: EntityId,
    ) {
        let mut props = Vec::new();
        props.extend(pack.map(|v| ("pack", Prop::Label(v.to_string()))));
        props.extend(model.map(|v| ("model", Prop::Label(v.to_string()))));
        props.extend(more);
        if !props.is_empty() {
            self.common(CommonSet::new("SKT_Mep", props), e);
        }
        if let Some(v) = model {
            let props = vec![("ModelLabel", Prop::Label(v.to_string()))];
            self.common(CommonSet::new("Pset_ManufacturerTypeInformation", props), e);
        }
    }

    /// The room a thing stands in: it is contained in the storey and referenced in the room.
    fn in_room(&mut self, room: Option<&sikkatu_model::SpcId>, e: EntityId) {
        if let Some(id) = room {
            let in_it = self.rooms.entry(id.as_str().to_string()).or_default();
            in_it.push(e);
        }
    }

    fn bend(&mut self, turn: mep::Turn, e: EntityId) {
        let props = vec![
            ("BendAngle", Prop::Angle(turn.angle)),
            ("BendRadius", Prop::Length(turn.radius)),
        ];
        self.common(CommonSet::new("Pset_PipeFittingTypeBend", props), e);
    }

    /// The sizes, the material and the length of a piece of a run.
    fn run(&mut self, x: &Part, s: &Segment, e: EntityId) {
        let net = self.kind_of(&s.net);
        let mut own = vec![
            ("Run", Prop::Label(s.id.as_str().to_string())),
            ("System", Prop::Label(self.net_name(&s.net))),
        ];
        if let Some(size) = s.size() {
            own.push(("Section", Prop::Label(size_text(size))));
            own.extend(size_props(size));
        }
        own.extend(
            s.pipe
                .map(|l| ("Line", Prop::Label(l.as_str().to_string()))),
        );
        own.extend(
            s.level
                .map(|l| ("Level", Prop::Label(l.as_str().to_string()))),
        );
        own.extend(s.insulation_mm.map(|v| ("Insulation", Prop::Length(v.0))));
        self.common(CommonSet::new("SKT_Mep", own), e);
        self.pipe_material(s, e);
        let straight = x.predefined != "BEND";
        if let (Some(turn), mep::IFCPIPEFITTING) = (x.turn, x.class) {
            self.bend(turn, e);
        }
        match (x.class, s.size()) {
            (mep::IFCPIPESEGMENT, Some(Size::Round(d))) => {
                let mut props = Vec::new();
                if called_by_outside(s.material) {
                    props.push(("NominalDiameter", Prop::Length(d)));
                }
                props.push(("OuterDiameter", Prop::Length(d)));
                props.extend(inside(s).map(|v| ("InnerDiameter", Prop::Length(v))));
                self.common(CommonSet::new("Pset_PipeSegmentTypeCommon", props), e);
                if net.by_gravity() {
                    self.falls(x, s, e);
                }
            }
            (mep::IFCDUCTSEGMENT, Some(size)) => {
                let props = match size {
                    Size::Round(d) => vec![("NominalDiameterOrWidth", Prop::Length(d))],
                    Size::Rect(w, h) => vec![
                        ("NominalDiameterOrWidth", Prop::Length(w)),
                        ("NominalHeight", Prop::Length(h)),
                    ],
                };
                self.common(CommonSet::new("Pset_DuctSegmentTypeCommon", props), e);
            }
            _ => {}
        }
        if let Some(long) = x.length {
            self.quantities(x, s, long, straight, e);
        }
    }

    /// How a pipe that flows by its weight falls, and how high its bottom is at its lower end.
    fn falls(&mut self, x: &Part, s: &Segment, e: EntityId) {
        let [from, to] = [x.ports[0].at, x.ports[1].at];
        let level = length3([to[0] - from[0], to[1] - from[1], 0.0]);
        let mut props = Vec::new();
        if level > 0.0 && from[2] > to[2] {
            props.push(("Gradient", Prop::Ratio((from[2] - to[2]) / level)));
        }
        if let (true, Some(d)) = (level > 0.0, inside(s)) {
            let bottom = from[2].min(to[2]) - d / 2.0;
            props.push(("InvertElevation", Prop::Level(bottom)));
        }
        if !props.is_empty() {
            self.common(CommonSet::new("Pset_PipeSegmentOccurrence", props), e);
        }
    }

    fn quantities(&mut self, x: &Part, s: &Segment, long: f64, straight: bool, e: EntityId) {
        let set = match x.class {
            mep::IFCPIPESEGMENT => "Qto_PipeSegmentBaseQuantities",
            mep::IFCPIPEFITTING => "Qto_PipeFittingBaseQuantities",
            mep::IFCDUCTSEGMENT => "Qto_DuctSegmentBaseQuantities",
            mep::IFCDUCTFITTING => "Qto_DuctFittingBaseQuantities",
            _ => "Qto_CableSegmentBaseQuantities",
        };
        let mut all = vec![self.ent(
            "IfcQuantityLength",
            vec![("Name", t("Length")), ("LengthValue", f(long))],
        )];
        let mut areas = Vec::new();
        if let (Some(size), true, true) = (s.size(), straight, x.class != mep::IFCCABLESEGMENT) {
            let (gross, edge) = measures(size);
            areas.push(("GrossCrossSectionArea", gross));
            if let Some(d) = inside(s) {
                let hollow = measures(Size::Round(d)).0;
                areas.push(("NetCrossSectionArea", gross - hollow));
            }
            areas.push(("OuterSurfaceArea", edge * long));
        }
        for (name, mm2) in areas {
            all.push(self.ent(
                "IfcQuantityArea",
                vec![("Name", t(name)), ("AreaValue", f(mm2 / MM2_IN_M2))],
            ));
        }
        let key = |first: &'static str| {
            let mut k = vec![first];
            k.extend(x.key());
            k
        };
        let set = self.ent(
            "IfcElementQuantity",
            vec![
                ("GlobalId", t(&self.gid(&key("quantities")))),
                ("Name", t(set)),
                ("MethodOfMeasurement", t("BaseQuantities")),
                ("Quantities", refs(&all)),
            ],
        );
        self.ent(
            "IfcRelDefinesByProperties",
            vec![
                ("GlobalId", t(&self.gid(&key("measures")))),
                ("RelatedObjects", refs(&[e])),
                ("RelatingPropertyDefinition", r(set)),
            ],
        );
    }

    /// A material of the trade by its name.
    fn trade_material(&mut self, name: &str, category: &str) -> EntityId {
        let key = format!("trade {name}");
        if let Some(&m) = self.materials.get(&key) {
            return m;
        }
        let m = self.ent(
            "IfcMaterial",
            vec![("Name", t(name)), ("Category", t(category))],
        );
        self.materials.insert(key, m);
        m
    }

    /// The pipe gets its material; an insulated one the pair, by the words of the standard.
    fn pipe_material(&mut self, s: &Segment, e: EntityId) {
        let Some(material) = s.material else { return };
        let (name, category) = material_name(material);
        if s.insulation_mm.is_none() {
            let m = self.trade_material(name, category);
            self.associate(format!("trade {name}"), m, e);
            return;
        }
        let key = format!("trade {name} insulated");
        if let Some((set, _)) = self.associations.get(&key) {
            let set = *set;
            self.associate(key, set, e);
            return;
        }
        let pairs = [
            ("Casing", self.trade_material(name, category)),
            (
                "Insulation",
                self.trade_material("Pipe insulation", "insulation"),
            ),
        ];
        let constituents: Vec<EntityId> = pairs
            .iter()
            .map(|(word, m)| {
                self.ent(
                    "IfcMaterialConstituent",
                    vec![("Name", t(word)), ("Material", r(*m))],
                )
            })
            .collect();
        let set = self.ent(
            "IfcMaterialConstituentSet",
            vec![
                ("Name", t(&format!("{name}, insulated"))),
                ("MaterialConstituents", refs(&constituents)),
            ],
        );
        self.associate(key, set, e);
    }

    /// The id and the origin of every element of the model, on all the products it became.
    fn of_elements(&mut self, all: &Parts, entities: &[EntityId]) {
        let mut at = 0;
        while at < all.parts.len() {
            let of = all.parts[at].of;
            let same = |x: &&Part| x.of.id() == of.id();
            let n = all.parts[at..].iter().take_while(same).count();
            let origin = match of {
                Of::Device(x) => x.origin.as_ref(),
                Of::Run(x) => x.origin.as_ref(),
                Of::Fitting(x) => x.origin.as_ref(),
                Of::Appliance(x) => x.origin.as_ref(),
            };
            self.skt_elements(of.id(), origin, &entities[at..at + n]);
            at += n;
        }
        for (room, things) in std::mem::take(&mut self.rooms) {
            let Some(&space) = self.spaces.get(&room) else {
                self.fail(format!("no room {room}"));
                return;
            };
            self.ent(
                "IfcRelReferencedInSpatialStructure",
                vec![
                    ("GlobalId", t(&self.gid(&["stands in", &room]))),
                    ("RelatedElements", refs(&things)),
                    ("RelatingStructure", r(space)),
                ],
            );
        }
    }

    // ------------------------------------------------------------------ systems

    /// Every net as a system with all that is joined to it.
    fn systems(&mut self, all: &Parts, entities: &[EntityId], building: EntityId) {
        let p = self.p;
        let members = members(p, all);
        for n in by_number(&p.mep.nets, |n| n.id.as_str()) {
            let id = n.id.as_str();
            let mut attrs = vec![
                ("GlobalId", t(&self.gid(&[id]))),
                ("Name", t(n.name())),
                ("PredefinedType", en(system_type(n.kind))),
            ];
            // Two kinds of ours share a word of the standard.
            attrs.push(("ObjectType", t(n.kind.as_str())));
            let system = self.ent("IfcDistributionSystem", attrs);
            self.skt_element(id, n.origin.as_ref(), system);
            let of = &members[id];
            let of: Vec<EntityId> = of.iter().map(|&i| entities[i]).collect();
            if !of.is_empty() {
                self.ent(
                    "IfcRelAssignsToGroup",
                    vec![
                        ("GlobalId", t(&self.gid(&["members", id]))),
                        ("RelatedObjects", refs(&of)),
                        ("RelatingGroup", r(system)),
                    ],
                );
            }
            self.ent(
                "IfcRelServicesBuildings",
                vec![
                    ("GlobalId", t(&self.gid(&["serves", id]))),
                    ("RelatingSystem", r(system)),
                    ("RelatedBuildings", refs(&[building])),
                ],
            );
        }
    }

    // ------------------------------------------------------------------ openings

    /// An opening in its wall, slab or footing, and the sleeve in it.
    fn mep_opening(&mut self, o: &MepOpening, all: &Parts) {
        let id = o.id.as_str();
        let Some(&host) = self.hosts.get(o.host.as_str()) else {
            self.fail(format!("{id}: no host {}", o.host.as_str()));
            return;
        };
        let margin = mm(map::OPENING_MARGIN_MM);
        let need = |v: Option<sikkatu_model::Mm>| v.map(|v| mm(v.0));
        let (place, depth, middle) = match host.cut {
            Cut::Side {
                from,
                thickness,
                zero,
            } => {
                let (Some(along), Some(up)) = (need(o.offset_mm), need(o.axis_z_mm)) else {
                    self.fail(format!("{id}: no offset_mm or axis_z_mm"));
                    return;
                };
                let at = [along, from - margin, up - zero];
                let place = self.place(Some(host.place), at, Some(Y), Some(X));
                (place, thickness + 2.0 * margin, thickness)
            }
            Cut::Down { thickness } => {
                let (Some(x), Some(y)) = (need(o.x_mm), need(o.y_mm)) else {
                    self.fail(format!("{id}: no x_mm or y_mm"));
                    return;
                };
                let place = self.place(Some(host.place), [x, y, 0.0 - margin], None, None);
                (place, thickness + 2.0 * margin, thickness)
            }
        };
        let (profile, shape) = match o.shape {
            Hole::Round(h) => {
                let d = mm(h.d_mm.0);
                let attrs = vec![("ProfileType", en("AREA")), ("Radius", f(d / 2.0))];
                let profile = self.ent("IfcCircleProfileDef", attrs);
                (profile, vec![("Diameter", Prop::Length(d))])
            }
            Hole::Rect(h) => {
                let (w, h) = (mm(h.w_mm.0), mm(h.h_mm.0));
                let profile = self.rect(0.0, 0.0, w, h, None);
                let shape = vec![("Width", Prop::Length(w)), ("Height", Prop::Length(h))];
                (profile, shape)
            }
        };
        let solid = self.extrude(profile, depth, None);
        let body = self.body(&[solid]);
        let void = self.occ(
            table::IFCOPENINGELEMENT,
            &self.gid(&[id]),
            "OPENING",
            id,
            place,
            Some(body),
        );
        self.ent(
            "IfcRelVoidsElement",
            vec![
                ("GlobalId", t(&self.gid(&["voids", id]))),
                ("RelatingBuildingElement", r(host.entity)),
                ("RelatedOpeningElement", r(void)),
            ],
        );
        self.skt_element(id, o.origin.as_ref(), void);
        let serves: Vec<String> = o
            .serves
            .iter()
            .map(|x| self.gid(&nearest(all, x.as_str(), o, self.p)))
            .collect();
        let props = vec![
            ("Kind", Prop::Label(o.kind.as_str().to_string())),
            ("For", Prop::Text(serves.join(" "))),
            ("Sleeve", Prop::Bool(o.sleeve.is_some())),
            ("Locked", Prop::Bool(o.locked)),
        ];
        self.common(CommonSet::new("SKT_MepOpening", props), void);
        self.common(CommonSet::new("SKT_Auto", shape), void);
        if let Some(s) = &o.sleeve {
            self.sleeve(o, s, place, void, (depth - middle) / 2.0, middle);
        }
    }

    /// The sleeve in the middle of the thickness `middle` of its host, which begins `from` the
    /// origin of the opening.
    fn sleeve(
        &mut self,
        o: &MepOpening,
        s: &Sleeve,
        opening: EntityId,
        void: EntityId,
        from: f64,
        middle: f64,
    ) {
        let id = o.id.as_str();
        let (od, wall, long) = (s.od_mm.0, s.wall_mm.0, mm(s.length_mm.0));
        let at = from + (middle - long) / 2.0;
        let place = self.place(Some(opening), [0.0, 0.0, at], None, None);
        let profile = self.outline_of(Outline::Round {
            d: od,
            wall: Some(wall),
        });
        let solid = self.extrude(profile, long, None);
        self.paint(solid, SLEEVE);
        let body = self.body(&[solid]);
        let name = format!("{id} sleeve");
        let draft = OccurrenceDraft::new()
            .name(&name)
            .object_type("SLEEVE")
            .placement(place)
            .representation(body);
        let gid = self.gid(&[id, "sleeve"]);
        let kind = table::IFCBUILDINGELEMENTPROXY;
        let e = self.occurrence(kind, &gid, "USERDEFINED", draft);
        self.ent(
            "IfcRelFillsElement",
            vec![
                ("GlobalId", t(&self.gid(&["fills", id]))),
                ("RelatingOpeningElement", r(void)),
                ("RelatedBuildingElement", r(e)),
            ],
        );
        let (name, category) = material_name(s.material);
        let m = self.trade_material(name, category);
        self.associate(format!("trade {name}"), m, e);
        let mut props = vec![
            ("OuterDiameter", Prop::Length(od)),
            ("WallThickness", Prop::Length(wall)),
            ("InnerDiameter", Prop::Length(od - 2.0 * wall)),
            ("Length", Prop::Length(long)),
            ("Material", Prop::Label(name.to_string())),
        ];
        props.extend(s.set.as_ref().map(|v| ("Set", Prop::Label(v.clone()))));
        self.common(CommonSet::new("SKT_Sleeve", props), e);
        let made = vec![
            ("Source", Prop::Label("sleeve".to_string())),
            ("From", Prop::Label(self.gid(&[id]))),
        ];
        self.common(CommonSet::new("SKT_Auto", made), e);
        let storey = self.storey_of(o);
        self.contain(&storey, e);
    }

    /// The storey of the host of an opening.
    fn storey_of(&self, o: &MepOpening) -> String {
        use sikkatu_model::mep::HostId;
        let p = self.p;
        let found = match &o.host {
            HostId::Wall(id) => p.arch.walls.iter().find(|w| &w.id == id).map(|w| &w.level),
            HostId::Slab(id) => {
                let slabs = &p.structure.slabs;
                slabs.iter().find(|s| &s.id == id).map(|s| &s.level)
            }
            HostId::Footing(id) => {
                let host = p.structure.footings.iter().find(|x| &x.id == id);
                return self.storey_at(host.map_or(0, |x| x.top_z_mm.0));
            }
        };
        found.map(|l| l.as_str().to_string()).unwrap_or_default()
    }
}

/// A direction across `way`, for the X of a port.
fn mep_across(way: V3) -> V3 {
    if way[0] == 0.0 && way[1] == 0.0 {
        X
    } else {
        [0.0 - way[1], way[0], 0.0]
    }
}

/// The products of every net, in the order they are written: its runs and fittings, the
/// devices and appliances joined to them, and what stands on such a device without a pipe
/// between: a pump on the outlet of a tank.
fn members<'p>(
    p: &'p Project,
    all: &Parts,
) -> BTreeMap<&'p str, std::collections::BTreeSet<usize>> {
    let nets = p.mep.nets.iter();
    let mut out: BTreeMap<&str, std::collections::BTreeSet<usize>> =
        nets.map(|n| (n.id.as_str(), Default::default())).collect();
    let net_of = |x: &Part| match x.of {
        Of::Run(s) => Some(s.net.as_str().to_string()),
        Of::Fitting(k) => Some(k.net.as_str().to_string()),
        _ => None,
    };
    let mut add = |net: &str, i: usize| out.get_mut(net).is_some_and(|m| m.insert(i));
    for (i, x) in all.parts.iter().enumerate() {
        if let Some(net) = net_of(x) {
            add(&net, i);
        }
        if let Of::Device(d) = x.of {
            if let Some(net) = &d.net {
                add(net.as_str(), i);
            }
        }
    }
    // The net of every port of a device, as far as it is known.
    let mut known: BTreeMap<(usize, usize), String> = BTreeMap::new();
    loop {
        let mut more = false;
        for [a, b] in &all.joints {
            for (one, other) in [(a, b), (b, a)] {
                let net = net_of(&all.parts[one.0]).or_else(|| known.get(one).cloned());
                let Some(net) = net else { continue };
                if net_of(&all.parts[other.0]).is_some() || known.contains_key(other) {
                    continue;
                }
                add(&net, other.0);
                // What stands in the line has the same net at its other ports of that kind.
                let x = &all.parts[other.0];
                let kind = x.ports[other.1].net;
                for (n, q) in x.ports.iter().enumerate() {
                    let through = matches!(x.of, Of::Device(_)) && q.net == kind;
                    if (n == other.1 || through) && !known.contains_key(&(other.0, n)) {
                        known.insert((other.0, n), net.clone());
                    }
                }
                more = true;
            }
        }
        if !more {
            break;
        }
    }
    out
}

/// The key of the product of `id` that passes nearest to an opening: of a run of several
/// pieces the one that goes through.
fn nearest<'a>(all: &'a Parts, id: &str, o: &MepOpening, p: &Project) -> Vec<&'a str> {
    let at = o.middle(p);
    let of = all.parts.iter().filter(|x| x.of.id() == id);
    let off = |x: &&Part| -> f64 {
        let (Some(at), [from, to]) = (at, &x.ports[..]) else {
            return 0.0;
        };
        // From the point to the line between the two ends.
        let (line, to_point) = (sub3(to.at, from.at), sub3(at, from.at));
        let share = dot3(to_point, line) / dot3(line, line);
        let share = share.clamp(0.0, 1.0);
        let foot = [0, 1, 2].map(|i| to_point[i] - line[i] * share);
        dot3(foot, foot)
    };
    let best = of.min_by(|a, b| off(a).total_cmp(&off(b)));
    best.map(|x| x.key()).unwrap_or_default()
}

fn occurrence_of(class: &str) -> Occurrence {
    match class {
        mep::IFCPIPESEGMENT => table::IFCPIPESEGMENT,
        mep::IFCPIPEFITTING => table::IFCPIPEFITTING,
        mep::IFCDUCTSEGMENT => table::IFCDUCTSEGMENT,
        mep::IFCDUCTFITTING => table::IFCDUCTFITTING,
        mep::IFCCABLESEGMENT => table::IFCCABLESEGMENT,
        mep::IFCCABLEFITTING => table::IFCCABLEFITTING,
        mep::IFCUNITARYEQUIPMENT => table::IFCUNITARYEQUIPMENT,
        mep::IFCPUMP => table::IFCPUMP,
        mep::IFCVALVE => table::IFCVALVE,
        mep::IFCAIRTERMINAL => table::IFCAIRTERMINAL,
        mep::IFCFAN => table::IFCFAN,
        mep::IFCELECTRICAPPLIANCE => table::IFCELECTRICAPPLIANCE,
        mep::IFCWASTETERMINAL => table::IFCWASTETERMINAL,
        map::IFCTANK => table::IFCTANK,
        map::IFCSANITARYTERMINAL => table::IFCSANITARYTERMINAL,
        _ => table::IFCBUILDINGELEMENTPROXY,
    }
}
