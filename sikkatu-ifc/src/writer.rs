// SPDX-License-Identifier: AGPL-3.0-or-later
//! The writer: the model as an IFC4 file (`openbim-ifc` 0.42.0), lengths in millimetres.
//!
//! Spatial structure, geometry, materials, property sets, relationships, the types of
//! the doors and windows and the doors and windows themselves (which carry their
//! overall size) are written with the schema-checked `EntityBuilder`; the other
//! building elements with `ifc_occurrence::create`, which also checks the
//! `PredefinedType`; the building services by [`services`]. The STEP header has
//! no clock: its time is `meta.updated_at`. Placements and bodies use only `+ - * /` and
//! `sqrt` on `f64`, which round the same on every machine, and `libm` where a pipe bends or a
//! device is turned, so one model gives the same bytes on x86_64 and on aarch64 (S-IFC).
//! Elements are written in the order of their id numbers.

use std::collections::BTreeMap;

use ifc::occurrence::table::{self, Occurrence};
use ifc::occurrence::{create, OccurrenceDraft};
use ifc::schema::Schema;
use ifc::{Codec, EntityBuilder, EntityId, Model, StepCodec, Transaction, Value};
use sikkatu_geom::ortho::Rect;
use sikkatu_geom::{Location, Pt};
use sikkatu_model::extent::Piece;
use sikkatu_model::landing;
use sikkatu_model::rafters::{bodies, Brace, Made, Member, PartKind, RafterKind, RoofFrame, Way};
use sikkatu_model::solid::{normal, scale, unit, Solid};
use sikkatu_model::things::Placed;
use sikkatu_model::{
    catalog, units, Column, Flank, FlankSide, Footing, FootingKind, GrdId, GridDir, Hemisphere,
    Jamb, Level, LvlId, MatId, Node, Opening, OpeningKind, OpeningType, Operation, Origin, Pile,
    Project, Roof, SecId, Slab, Space, Stair, StairHand, StairKind, StairStart, StrId, SwingSide,
    Wall, WtpId, Xy,
};

use crate::ifc_map::{self as map, by_number, guid, CommonSet, Prop};

pub(crate) mod bars;
mod facade;
mod services;
pub use bars::Bars;
use services::Cut;

/// How many of the bars the file carries.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Rebar {
    #[default]
    Full,
    /// Main bars only, no ligatures.
    Main,
    None,
}

/// What `export` writes besides the model.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct IfcOptions {
    pub rebar: Rebar,
    /// The frame of the roof as it stands (`roof.run`, PR 5.7): its members are drawn, and the
    /// covering over them.
    pub rafters: Option<RoofFrame>,
    /// The quantities of the elements by their ids, those of a layer in front of a wall by
    /// `wal-1/1` (PR 5.5). They are reckoned where the schedules are, so that the two agree.
    pub quantities: BTreeMap<String, Vec<Quantity>>,
    /// The bars of the design as it stands (`rebar.json`, PR 5.6), of which `rebar` says how many
    /// go into the file.
    pub bars: Option<Bars>,
    /// The marks of the elements by their ids, as the drawings and the schedules have them: they
    /// are the `Tag` of these.
    pub marks: BTreeMap<String, String>,
    /// How thick the floor on the ground is, mm; the file has none of nought.
    pub ground_mm: i64,
}

/// A quantity by its name in the sets of IFC (`Qto_WallBaseQuantities`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quantity {
    pub name: &'static str,
    /// In metres, square metres, cubic metres.
    pub value: f64,
    pub of: QuantityOf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuantityOf {
    Length,
    Area,
    Volume,
}

/// Why the model could not be written: an entity the schema refused, or a reference the
/// model does not resolve. The checks of `schema` run before `export.all`, so either is
/// a fault of the program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IfcError(pub String);

impl std::fmt::Display for IfcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for IfcError {}

/// The schema the file is written against: IFC4 ADD2 TC1.
pub fn schema() -> &'static Schema {
    ifc::schema::ifc4()
}

/// The model as STEP bytes.
pub fn export(p: &Project, options: &IfcOptions) -> Result<Vec<u8>, IfcError> {
    let model = build(p, options)?;
    let mut out = Vec::new();
    StepCodec
        .write(&model, &mut out)
        .map_err(|e| IfcError(format!("writing STEP: {e}")))?;
    Ok(out)
}

/// The model as an IFC model in memory.
pub fn build<'p>(p: &'p Project, options: &'p IfcOptions) -> Result<Model, IfcError> {
    let mut w = Writer::new(p);
    w.rafters = options.rafters.as_ref();
    w.quantities = Some(&options.quantities);
    w.marks = Some(&options.marks);
    w.project(options);
    match w.error {
        Some(e) => Err(IfcError(e)),
        None => Ok(w.m),
    }
}

const UP: [f64; 3] = [0.0, 0.0, 1.0];
const X: [f64; 3] = [1.0, 0.0, 0.0];
const Y: [f64; 3] = [0.0, 1.0, 0.0];

fn r(id: EntityId) -> Value {
    Value::Ref(id)
}
fn t(s: &str) -> Value {
    Value::Text(s.into())
}
fn en(s: &str) -> Value {
    Value::Enum(s.into())
}
fn f(x: f64) -> Value {
    Value::Real(x)
}
fn refs(ids: &[EntityId]) -> Value {
    Value::List(ids.iter().map(|&i| Value::Ref(i)).collect())
}
fn typed(type_name: &str, value: Value) -> Value {
    Value::Typed {
        type_name: type_name.into(),
        value: Box::new(value),
    }
}
fn mm(v: i64) -> f64 {
    v as f64
}
/// An angle as `IfcCompoundPlaneAngleMeasure`: degrees, minutes, seconds and millionths of
/// a second, all of its sign; to a hundredth of a second, 30 cm on the ground.
fn compound(deg: f64) -> Value {
    let all = (deg * 360_000.0).round() as i64;
    let parts = [
        all / 360_000,
        all / 6000 % 60,
        all / 100 % 60,
        all % 100 * 10_000,
    ];
    Value::List(parts.iter().map(|&v| Value::Integer(v)).collect())
}
fn xy(p: &Xy) -> [f64; 2] {
    [mm(p.0 .0), mm(p.1 .0)]
}
fn sub3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn length3(a: [f64; 3]) -> f64 {
    dot3(a, a).sqrt()
}

/// The least the covering with its battens is drawn thick where its rafters are drawn too.
const COVERING_MM: f64 = 60.0;

/// How high the backs of the rafters are over the lines of the slopes, straight up where they are
/// the steepest.
fn over_rafters(f: &RoofFrame) -> f64 {
    let high = |m: &Member| {
        let part = f.parts.iter().find(|p| p.mark == m.mark)?;
        let own = matches!(
            part.kind,
            PartKind::Rafter | PartKind::Edge | PartKind::Jack
        );
        let d = sub3(m.b.map(mm), m.a.map(mm));
        let flat = (d[0] * d[0] + d[1] * d[1]).sqrt();
        (own && flat > 0.0).then(|| part.made.h_mm * length3(d) / flat)
    };
    mm(f.lift_mm) + f.members.iter().filter_map(high).fold(0.0, f64::max)
}

/// A strap over the rafters, flat on their backs: its broad side lies in the slope, that goes on
/// level across them.
fn strap_body(frame: &RoofFrame, x: &Brace, made: &Made) -> Solid {
    let [a, b] = [x.a, x.b].map(|p| p.map(mm));
    let rafter = frame
        .members
        .iter()
        .find(|m| m.b[2] > m.a[2] && m.turn_deg.is_none());
    let [u, v] = rafter.map_or([0.0, 1.0], |m| Way::of(m).along);
    let mut up = unit(cross3([-v, u, 0.0], sub3(b, a)));
    if up[2] < 0.0 {
        up = scale(up, -1.0);
    }
    let side = scale(unit(cross3(up, sub3(b, a))), made.b_mm / 2.0);
    let face = [
        sub3(a, side),
        sub3(b, side),
        [0, 1, 2].map(|k| b[k] + side[k]),
        [0, 1, 2].map(|k| a[k] + side[k]),
    ];
    // Where it takes more than one they lie on each other.
    Solid::pushed(&face, scale(up, f64::from(made.n) * made.h_mm))
}

/// Elements that end up in one storey, and what is aggregated there.
#[derive(Default)]
struct Storey {
    placement: Option<EntityId>,
    entity: Option<EntityId>,
    elevation: i64,
    contained: Vec<EntityId>,
    spaces: Vec<EntityId>,
}

struct Writer<'p> {
    p: &'p Project,
    rafters: Option<&'p RoofFrame>,
    quantities: Option<&'p BTreeMap<String, Vec<Quantity>>>,
    marks: Option<&'p BTreeMap<String, String>>,
    /// The products of the elements by their ids: what bars lie in.
    made: BTreeMap<String, EntityId>,
    uuid: String,
    m: Model,
    s: &'static Schema,
    error: Option<String>,
    dirs: BTreeMap<[u64; 3], EntityId>,
    origin: EntityId,
    ident: EntityId,
    body_ctx: EntityId,
    axis_ctx: EntityId,
    model_ctx: EntityId,
    storeys: BTreeMap<String, Storey>,
    lowest: Option<&'p Level>,
    materials: BTreeMap<String, EntityId>,
    /// Elements by the material entity they are associated with (a material, a layer
    /// set usage or a profile set usage), in the order of first use.
    associations: BTreeMap<String, (EntityId, Vec<EntityId>)>,
    /// Elements by their common property set.
    commons: BTreeMap<String, (CommonSet, Vec<EntityId>)>,
    /// Doors and windows by their type (`otp` and the way it opens).
    fill_types: BTreeMap<String, (EntityId, Vec<EntityId>)>,
    /// Walls, slabs and footings, for the openings of the building services.
    hosts: BTreeMap<String, services::Host>,
    /// The rooms, and the devices and appliances that stand in them.
    spaces: BTreeMap<String, EntityId>,
    rooms: BTreeMap<String, Vec<EntityId>>,
    /// The colours of the systems, by their names.
    styles: BTreeMap<&'static str, EntityId>,
}

impl<'p> Writer<'p> {
    fn new(p: &'p Project) -> Writer<'p> {
        let mut m = Model::new();
        let h = m.header_mut();
        h.description = vec!["ViewDefinition [ReferenceView_V1.2]".into()];
        h.implementation_level = "2;1".into();
        h.name = "model.ifc".into();
        // No clock: the time of the model.
        h.time_stamp = p.meta.updated_at.as_str().trim_end_matches('Z').to_string();
        h.author = vec![String::new()];
        h.organization = vec![String::new()];
        h.preprocessor_version = "openbim-ifc 0.42.0".into();
        h.originating_system = format!("Sikkatu {}", env!("CARGO_PKG_VERSION"));
        h.authorization = String::new();
        h.schema = vec!["IFC4".into()];
        let mut w = Writer {
            p,
            rafters: None,
            quantities: None,
            marks: None,
            made: BTreeMap::new(),
            uuid: p.meta.uuid.as_str().to_string(),
            m,
            s: schema(),
            error: None,
            dirs: BTreeMap::new(),
            origin: EntityId(0),
            ident: EntityId(0),
            body_ctx: EntityId(0),
            axis_ctx: EntityId(0),
            model_ctx: EntityId(0),
            storeys: BTreeMap::new(),
            lowest: p
                .levels
                .iter()
                .min_by_key(|l| (l.elevation_mm.0, l.id.number())),
            materials: BTreeMap::new(),
            associations: BTreeMap::new(),
            commons: BTreeMap::new(),
            fill_types: BTreeMap::new(),
            hosts: BTreeMap::new(),
            spaces: BTreeMap::new(),
            rooms: BTreeMap::new(),
            styles: BTreeMap::new(),
        };
        w.origin = w.point3([0.0, 0.0, 0.0]);
        w.ident = w.ent("IfcAxis2Placement3D", vec![("Location", r(w.origin))]);
        w
    }

    fn fail(&mut self, message: String) {
        if self.error.is_none() {
            self.error = Some(message);
        }
    }

    fn gid(&self, key: &[&str]) -> String {
        guid(&self.uuid, key)
    }

    /// One schema-checked entity; a refusal is kept and the export fails.
    fn ent(&mut self, entity: &str, attrs: Vec<(&str, Value)>) -> EntityId {
        let mut b = EntityBuilder::new(self.s, entity);
        for (k, v) in attrs {
            b = b.set(k, v);
        }
        match b.insert(&mut self.m) {
            Ok(id) => id,
            Err(e) => {
                self.fail(format!("{entity}: {e}"));
                EntityId(0)
            }
        }
    }

    /// One building element through `ifc-occurrence`.
    fn occ(
        &mut self,
        kind: Occurrence,
        guid: &str,
        predefined: &str,
        name: &str,
        placement: EntityId,
        shape: Option<EntityId>,
    ) -> EntityId {
        let mut draft = OccurrenceDraft::new().name(name).placement(placement);
        // The void of an opening has the name of the door in it, but no mark.
        let marks = self.marks.filter(|_| kind.type_name != "IFCOPENINGELEMENT");
        if let Some(mark) = marks.and_then(|m| m.get(name)) {
            draft = draft.tag(mark);
        }
        if let Some(s) = shape {
            draft = draft.representation(s);
        }
        self.occurrence(kind, guid, predefined, draft)
    }

    fn occurrence(
        &mut self,
        kind: Occurrence,
        guid: &str,
        predefined: &str,
        draft: OccurrenceDraft,
    ) -> EntityId {
        let mut tx = Transaction::new(&self.m);
        let id = match create(&mut tx, &self.m, kind, guid, Some(predefined), None, draft) {
            Ok(id) => id,
            Err(e) => {
                self.fail(format!("{}: {e}", kind.type_name));
                return EntityId(0);
            }
        };
        if let Err(c) = tx.commit(&mut self.m) {
            self.fail(format!("{}: {} commit conflicts", kind.type_name, c.len()));
        }
        id
    }

    // ------------------------------------------------------------------ geometry

    fn point3(&mut self, p: [f64; 3]) -> EntityId {
        let c = Value::List(p.iter().map(|&x| f(x)).collect());
        self.ent("IfcCartesianPoint", vec![("Coordinates", c)])
    }

    fn point2(&mut self, p: [f64; 2]) -> EntityId {
        let c = Value::List(vec![f(p[0]), f(p[1])]);
        self.ent("IfcCartesianPoint", vec![("Coordinates", c)])
    }

    fn dir(&mut self, d: [f64; 3]) -> EntityId {
        let key = [d[0].to_bits(), d[1].to_bits(), d[2].to_bits()];
        if let Some(&id) = self.dirs.get(&key) {
            return id;
        }
        let ratios = Value::List(d.iter().map(|&x| f(x)).collect());
        let id = self.ent("IfcDirection", vec![("DirectionRatios", ratios)]);
        self.dirs.insert(key, id);
        id
    }

    /// An `IfcAxis2Placement3D` at `at` with local Z `z` and local X `x` (ratios, not
    /// unit vectors; IFC normalises them).
    fn axis(&mut self, at: [f64; 3], z: Option<[f64; 3]>, x: Option<[f64; 3]>) -> EntityId {
        if at == [0.0; 3] && z.is_none() && x.is_none() {
            return self.ident;
        }
        let loc = if at == [0.0; 3] {
            self.origin
        } else {
            self.point3(at)
        };
        let mut attrs = vec![("Location", r(loc))];
        if z.is_some() || x.is_some() {
            let z = self.dir(z.unwrap_or(UP));
            let x = self.dir(x.unwrap_or(X));
            attrs.push(("Axis", r(z)));
            attrs.push(("RefDirection", r(x)));
        }
        self.ent("IfcAxis2Placement3D", attrs)
    }

    fn place(
        &mut self,
        rel: Option<EntityId>,
        at: [f64; 3],
        z: Option<[f64; 3]>,
        x: Option<[f64; 3]>,
    ) -> EntityId {
        let a = self.axis(at, z, x);
        let mut attrs = vec![("RelativePlacement", r(a))];
        if let Some(p) = rel {
            attrs.insert(0, ("PlacementRelTo", r(p)));
        }
        self.ent("IfcLocalPlacement", attrs)
    }

    fn rep(&mut self, ctx: EntityId, id: &str, kind: &str, items: &[EntityId]) -> EntityId {
        self.ent(
            "IfcShapeRepresentation",
            vec![
                ("ContextOfItems", r(ctx)),
                ("RepresentationIdentifier", t(id)),
                ("RepresentationType", t(kind)),
                ("Items", refs(items)),
            ],
        )
    }

    fn shape(&mut self, reps: &[EntityId]) -> EntityId {
        self.ent(
            "IfcProductDefinitionShape",
            vec![("Representations", refs(reps))],
        )
    }

    /// A body of swept solids.
    fn body(&mut self, solids: &[EntityId]) -> EntityId {
        let rep = self.rep(self.body_ctx, "Body", "SweptSolid", solids);
        self.shape(&[rep])
    }

    /// A `w` by `d` rectangle centred at (`cx`, `cy`).
    fn rect(&mut self, cx: f64, cy: f64, w: f64, d: f64, name: Option<&str>) -> EntityId {
        let c = self.point2([cx, cy]);
        let pos = self.ent("IfcAxis2Placement2D", vec![("Location", r(c))]);
        let mut attrs = vec![
            ("ProfileType", en("AREA")),
            ("Position", r(pos)),
            ("XDim", f(w)),
            ("YDim", f(d)),
        ];
        if let Some(n) = name {
            attrs.insert(1, ("ProfileName", t(n)));
        }
        self.ent("IfcRectangleProfileDef", attrs)
    }

    fn polyline2(&mut self, pts: &[[f64; 2]], closed: bool) -> EntityId {
        let mut ids: Vec<EntityId> = pts.iter().map(|&p| self.point2(p)).collect();
        if closed {
            ids.push(ids[0]);
        }
        self.ent("IfcPolyline", vec![("Points", refs(&ids))])
    }

    /// A closed outline with holes.
    fn outline(&mut self, outer: &[[f64; 2]], holes: &[Vec<[f64; 2]>]) -> EntityId {
        let curve = self.polyline2(outer, true);
        if holes.is_empty() {
            return self.ent(
                "IfcArbitraryClosedProfileDef",
                vec![("ProfileType", en("AREA")), ("OuterCurve", r(curve))],
            );
        }
        let inner: Vec<EntityId> = holes.iter().map(|h| self.polyline2(h, true)).collect();
        self.ent(
            "IfcArbitraryProfileDefWithVoids",
            vec![
                ("ProfileType", en("AREA")),
                ("OuterCurve", r(curve)),
                ("InnerCurves", refs(&inner)),
            ],
        )
    }

    /// `profile` swept `depth` along local Z of `position` (the placement of the
    /// element when `None`).
    fn extrude(&mut self, profile: EntityId, depth: f64, position: Option<EntityId>) -> EntityId {
        self.extrude_to(profile, UP, depth, position)
    }

    /// The profile swept `depth` along `way`, in the axes of `position`.
    fn extrude_to(
        &mut self,
        profile: EntityId,
        way: [f64; 3],
        depth: f64,
        position: Option<EntityId>,
    ) -> EntityId {
        let way = self.dir(way);
        let mut attrs = vec![
            ("SweptArea", r(profile)),
            ("ExtrudedDirection", r(way)),
            ("Depth", f(depth)),
        ];
        if let Some(p) = position {
            attrs.insert(1, ("Position", r(p)));
        }
        self.ent("IfcExtrudedAreaSolid", attrs)
    }

    // ------------------------------------------------------------------ the model

    fn level(&self, id: &LvlId) -> Option<&'p Level> {
        self.p.levels.iter().find(|l| &l.id == id)
    }

    fn need<T>(&mut self, what: Option<T>, message: impl FnOnce() -> String) -> Option<T> {
        if what.is_none() {
            self.fail(message());
        }
        what
    }

    /// The storey an element at height `z` belongs to: the highest level at or below
    /// it, or the lowest level for the foundation under it.
    fn storey_at(&self, z: i64) -> String {
        let mut levels: Vec<&Level> = self.p.levels.iter().collect();
        levels.sort_by_key(|l| (l.elevation_mm.0, l.id.number()));
        levels
            .iter()
            .rev()
            .find(|l| l.elevation_mm.0 <= z)
            .or(levels.first())
            .map(|l| l.id.as_str().to_string())
            .unwrap_or_default()
    }

    /// The placement and the elevation of a storey.
    fn storey(&mut self, id: &str) -> Option<(EntityId, i64)> {
        let s = self.storeys.get(id);
        match s.and_then(|s| s.placement.map(|p| (p, s.elevation))) {
            Some(x) => Some(x),
            None => {
                self.fail(format!("no storey {id}"));
                None
            }
        }
    }

    fn contain(&mut self, storey: &str, element: EntityId) {
        if let Some(s) = self.storeys.get_mut(storey) {
            s.contained.push(element);
        }
    }

    fn grid(&self, id: &GrdId) -> Option<i64> {
        self.p.grid.iter().find(|g| &g.id == id).map(|g| g.pos_mm.0)
    }

    fn node(&mut self, n: &Node) -> Option<[f64; 2]> {
        let x = self.grid(&n.x);
        let y = self.grid(&n.y);
        match (x, y) {
            (Some(x), Some(y)) => Some([mm(x), mm(y)]),
            _ => {
                self.fail(format!("node {}/{}", n.x.as_str(), n.y.as_str()));
                None
            }
        }
    }

    fn section(&mut self, id: &SecId) -> Option<(f64, f64)> {
        let s = self.p.lib.sections.iter().find(|s| &s.id == id);
        let s = self.need(s, || format!("no section {}", id.as_str()))?;
        Some((mm(s.b_mm.0), mm(s.h_mm.0)))
    }

    fn material(&mut self, id: &MatId) -> Option<EntityId> {
        if let Some(&e) = self.materials.get(id.as_str()) {
            return Some(e);
        }
        let mat = self.p.lib.materials.iter().find(|m| &m.id == id);
        let mat = self.need(mat, || format!("no material {}", id.as_str()))?;
        let category = match mat.kind {
            sikkatu_model::MaterialKind::Concrete => "concrete",
            sikkatu_model::MaterialKind::Rebar => "steel",
            sikkatu_model::MaterialKind::Masonry => "masonry",
            sikkatu_model::MaterialKind::Panel => "concrete",
            sikkatu_model::MaterialKind::Insulation => "insulation",
            sikkatu_model::MaterialKind::Facing => "facing",
        };
        let e = self.ent(
            "IfcMaterial",
            vec![
                ("Name", t(&mat.grade)),
                ("Description", t(&mat.norm_class)),
                ("Category", t(category)),
            ],
        );
        let density = self.ent(
            "IfcPropertySingleValue",
            vec![
                ("Name", t("MassDensity")),
                (
                    "NominalValue",
                    typed("IFCMASSDENSITYMEASURE", f(mat.density_kg_m3.0)),
                ),
            ],
        );
        self.ent(
            "IfcMaterialProperties",
            vec![
                ("Name", t("Pset_MaterialCommon")),
                ("Properties", refs(&[density])),
                ("Material", r(e)),
            ],
        );
        // In W/(m K), as the standard measures it.
        if let Some(v) = mat.lambda_w_mk {
            let conducts = self.ent(
                "IfcPropertySingleValue",
                vec![
                    ("Name", t("ThermalConductivity")),
                    (
                        "NominalValue",
                        typed("IFCTHERMALCONDUCTIVITYMEASURE", f(v.0)),
                    ),
                ],
            );
            self.ent(
                "IfcMaterialProperties",
                vec![
                    ("Name", t("Pset_MaterialThermal")),
                    ("Properties", refs(&[conducts])),
                    ("Material", r(e)),
                ],
            );
        }
        self.materials.insert(id.as_str().to_string(), e);
        Some(e)
    }

    fn associate(&mut self, key: String, material: EntityId, element: EntityId) {
        self.associations
            .entry(key)
            .or_insert((material, Vec::new()))
            .1
            .push(element);
    }

    /// The element gets the material itself (slabs, footings).
    fn associate_material(&mut self, id: &MatId, element: EntityId) {
        if let Some(m) = self.material(id) {
            self.associate(format!("material {}", id.as_str()), m, element);
        }
    }

    /// The element gets the profile set of its section and material (columns, beams,
    /// piles, grade beams).
    fn associate_profile(&mut self, sec: &SecId, mat: &MatId, element: EntityId) {
        let key = format!("profile {} {}", sec.as_str(), mat.as_str());
        if let Some((usage, _)) = self.associations.get(&key) {
            let usage = *usage;
            self.associate(key, usage, element);
            return;
        }
        let (Some((b, h)), Some(m)) = (self.section(sec), self.material(mat)) else {
            return;
        };
        let profile = self.rect(0.0, 0.0, b, h, Some(sec.as_str()));
        let mp = self.ent(
            "IfcMaterialProfile",
            vec![("Material", r(m)), ("Profile", r(profile))],
        );
        let set = self.ent(
            "IfcMaterialProfileSet",
            vec![
                ("Name", t(&format!("{} {}", sec.as_str(), mat.as_str()))),
                ("MaterialProfiles", refs(&[mp])),
            ],
        );
        let usage = self.ent(
            "IfcMaterialProfileSetUsage",
            vec![
                ("ForProfileSet", r(set)),
                ("CardinalPoint", Value::Integer(5)),
            ],
        );
        self.associate(key, usage, element);
    }

    /// The wall gets the layer set of its type: one layer, its core (what covers it has layers
    /// of its own, [`facade`]), `AXIS2`, `POSITIVE`, the reference line on the axis, so the
    /// layer begins on the right of it.
    fn associate_layers(&mut self, wtp: &WtpId, element: EntityId) {
        let key = format!("layers {}", wtp.as_str());
        if let Some((usage, _)) = self.associations.get(&key) {
            let usage = *usage;
            self.associate(key, usage, element);
            return;
        }
        let ty = self.p.lib.wall_types.iter().find(|w| &w.id == wtp);
        let Some(ty) = self.need(ty, || format!("no wall type {}", wtp.as_str())) else {
            return;
        };
        let Some(m) = self.material(&ty.material) else {
            return;
        };
        let thickness = mm(ty.thickness_mm.0);
        let layer = self.ent(
            "IfcMaterialLayer",
            vec![("Material", r(m)), ("LayerThickness", f(thickness))],
        );
        let set = self.ent(
            "IfcMaterialLayerSet",
            vec![
                ("MaterialLayers", refs(&[layer])),
                ("LayerSetName", t(&ty.name)),
            ],
        );
        let usage = self.ent(
            "IfcMaterialLayerSetUsage",
            vec![
                ("ForLayerSet", r(set)),
                ("LayerSetDirection", en("AXIS2")),
                ("DirectionSense", en("POSITIVE")),
                ("OffsetFromReferenceLine", f(-ty.faces()[1])),
            ],
        );
        self.associate(key, usage, element);
    }

    fn common(&mut self, set: CommonSet, element: EntityId) {
        self.commons
            .entry(set.key())
            .or_insert((set, Vec::new()))
            .1
            .push(element);
    }

    /// `SKT_Element`: the id of the element and where it came from.
    fn skt_element(&mut self, id: &str, origin: Option<&Origin>, element: EntityId) {
        self.skt_elements(id, origin, &[element]);
    }

    /// The same of an element that became several products.
    fn skt_elements(&mut self, id: &str, origin: Option<&Origin>, elements: &[EntityId]) {
        let mut props = vec![self.ent(
            "IfcPropertySingleValue",
            vec![
                ("Name", t("id")),
                ("NominalValue", typed("IFCIDENTIFIER", t(id))),
            ],
        )];
        if let Some(o) = origin {
            let text = sikkatu_model::to_canonical_line(o).unwrap_or_default();
            props.push(self.ent(
                "IfcPropertySingleValue",
                vec![
                    ("Name", t("origin")),
                    ("NominalValue", typed("IFCTEXT", t(&text))),
                ],
            ));
        }
        let pset = self.ent(
            "IfcPropertySet",
            vec![
                ("GlobalId", t(&self.gid(&["pset", "SKT_Element", id]))),
                ("Name", t("SKT_Element")),
                ("HasProperties", refs(&props)),
            ],
        );
        self.ent(
            "IfcRelDefinesByProperties",
            vec![
                ("GlobalId", t(&self.gid(&["defines", "SKT_Element", id]))),
                ("RelatedObjects", refs(elements)),
                ("RelatingPropertyDefinition", r(pset)),
            ],
        );
        self.measures(id, elements);
        if let (false, Some(e)) = (id.starts_with("lvl"), elements.first()) {
            self.made.insert(id.to_string(), *e);
        }
    }

    /// The quantities of an element, where they are known.
    fn measures(&mut self, id: &str, elements: &[EntityId]) {
        let all = self.quantities.and_then(|q| q.get(id));
        let (Some(all), Some(set)) = (all, map::quantity_set(self.p, id)) else {
            return;
        };
        let one = |q: &Quantity| {
            // Lengths are in the unit of the file.
            let (entity, value, v) = match q.of {
                QuantityOf::Length => ("IfcQuantityLength", "LengthValue", q.value * 1000.0),
                QuantityOf::Area => ("IfcQuantityArea", "AreaValue", q.value),
                QuantityOf::Volume => ("IfcQuantityVolume", "VolumeValue", q.value),
            };
            let v = (v * 1e6).round() / 1e6;
            self.ent(entity, vec![("Name", t(q.name)), (value, f(v))])
        };
        let all: Vec<EntityId> = all.iter().map(one).collect();
        let set = self.ent(
            "IfcElementQuantity",
            vec![
                ("GlobalId", t(&self.gid(&["quantities", id]))),
                ("Name", t(set)),
                ("MethodOfMeasurement", t("BaseQuantities")),
                ("Quantities", refs(&all)),
            ],
        );
        self.ent(
            "IfcRelDefinesByProperties",
            vec![
                ("GlobalId", t(&self.gid(&["measures", id]))),
                ("RelatedObjects", refs(elements)),
                ("RelatingPropertyDefinition", r(set)),
            ],
        );
    }

    fn rel_aggregates(&mut self, key: &str, whole: EntityId, parts: &[EntityId]) {
        if parts.is_empty() {
            return;
        }
        self.ent(
            "IfcRelAggregates",
            vec![
                ("GlobalId", t(&self.gid(&["aggregates", key]))),
                ("RelatingObject", r(whole)),
                ("RelatedObjects", refs(parts)),
            ],
        );
    }

    /// The place of the project on the map, when the plot has one (`site.utm_origin`):
    /// the origin in metres of its zone of UTM, the X axis of the project on the grid
    /// (`geology.import` places boreholes by the same rule), millimetres to metres. The
    /// heights of the project are from its own 0.000: no height system is named.
    fn map_conversion(&mut self, model_ctx: EntityId) {
        let Some(o) = self.p.site.utm_origin.as_ref().map(|o| &o.value) else {
            return;
        };
        let south = o.hemisphere == Hemisphere::S;
        // The north of the grid in the project: the X axis lies as far on its other side.
        let (north_x, north_y) = sikkatu_geom::from_north(o.grid_angle_deg.0);
        let zone = format!("{}{}", o.zone, if south { "S" } else { "N" });
        let metre = self.ent(
            "IfcSIUnit",
            vec![("UnitType", en("LENGTHUNIT")), ("Name", en("METRE"))],
        );
        let crs = self.ent(
            "IfcProjectedCRS",
            vec![
                (
                    "Name",
                    t(&format!("EPSG:{}", sikkatu_geom::utm::epsg(o.zone, south))),
                ),
                ("Description", t(&format!("WGS 84 / UTM zone {zone}"))),
                ("GeodeticDatum", t("WGS84")),
                ("MapProjection", t("UTM")),
                ("MapZone", t(&zone)),
                ("MapUnit", r(metre)),
            ],
        );
        self.ent(
            "IfcMapConversion",
            vec![
                ("SourceCRS", r(model_ctx)),
                ("TargetCRS", r(crs)),
                ("Eastings", f(o.east_mm as f64 / 1000.0)),
                ("Northings", f(o.north_mm as f64 / 1000.0)),
                ("OrthogonalHeight", f(0.0)),
                ("XAxisAbscissa", f(north_y)),
                ("XAxisOrdinate", f(north_x)),
                ("Scale", f(0.001)),
            ],
        );
    }

    fn project(&mut self, options: &IfcOptions) {
        let p = self.p;
        let length = self.ent(
            "IfcSIUnit",
            vec![
                ("UnitType", en("LENGTHUNIT")),
                ("Prefix", en("MILLI")),
                ("Name", en("METRE")),
            ],
        );
        let area = self.ent(
            "IfcSIUnit",
            vec![("UnitType", en("AREAUNIT")), ("Name", en("SQUARE_METRE"))],
        );
        let volume = self.ent(
            "IfcSIUnit",
            vec![("UnitType", en("VOLUMEUNIT")), ("Name", en("CUBIC_METRE"))],
        );
        let angle = self.ent(
            "IfcSIUnit",
            vec![("UnitType", en("PLANEANGLEUNIT")), ("Name", en("RADIAN"))],
        );
        let mass = self.ent(
            "IfcSIUnit",
            vec![
                ("UnitType", en("MASSUNIT")),
                ("Prefix", en("KILO")),
                ("Name", en("GRAM")),
            ],
        );
        let units = self.ent(
            "IfcUnitAssignment",
            vec![("Units", refs(&[length, area, volume, angle, mass]))],
        );
        let mut ctx = vec![
            ("ContextType", t("Model")),
            ("CoordinateSpaceDimension", Value::Integer(3)),
            ("Precision", f(1e-5)),
            ("WorldCoordinateSystem", r(self.ident)),
        ];
        // True north against the Y axis of the project, when the project says where it is.
        if let Some(a) = &p.site.north_angle_deg {
            let (x, y) = sikkatu_geom::from_north(a.value.0);
            let north = self.ent(
                "IfcDirection",
                vec![("DirectionRatios", Value::List(vec![f(x), f(y)]))],
            );
            ctx.push(("TrueNorth", r(north)));
        }
        let model_ctx = self.ent("IfcGeometricRepresentationContext", ctx);
        self.map_conversion(model_ctx);
        self.model_ctx = model_ctx;
        self.body_ctx = self.ent(
            "IfcGeometricRepresentationSubContext",
            vec![
                ("ContextIdentifier", t("Body")),
                ("ContextType", t("Model")),
                ("ParentContext", r(model_ctx)),
                ("TargetView", en("MODEL_VIEW")),
            ],
        );
        self.axis_ctx = self.ent(
            "IfcGeometricRepresentationSubContext",
            vec![
                ("ContextIdentifier", t("Axis")),
                ("ContextType", t("Model")),
                ("ParentContext", r(model_ctx)),
                ("TargetView", en("GRAPH_VIEW")),
            ],
        );
        let project = self.ent(
            "IfcProject",
            vec![
                ("GlobalId", t(&self.gid(&["project"]))),
                ("Name", t(p.meta.title.as_str())),
                ("RepresentationContexts", refs(&[model_ctx])),
                ("UnitsInContext", r(units)),
            ],
        );
        let site_pl = self.place(None, [0.0; 3], None, None);
        let mut site = vec![
            ("GlobalId", t(&self.gid(&["site"]))),
            ("Name", t(p.meta.title.as_str())),
            ("ObjectPlacement", r(site_pl)),
            ("CompositionType", en("ELEMENT")),
        ];
        // Latitude and longitude, for programs that draw the sun and read no map (PR 4.8).
        if let Some(o) = p.site.utm_origin.as_ref().map(|o| &o.value) {
            let (e, n) = (o.east_mm as f64 / 1000.0, o.north_mm as f64 / 1000.0);
            let south = o.hemisphere == Hemisphere::S;
            let (lat, lon) = sikkatu_geom::utm::inverse(o.zone, south, e, n);
            site.push(("RefLatitude", compound(lat)));
            site.push(("RefLongitude", compound(lon)));
        }
        let site = self.ent("IfcSite", site);
        let bld_pl = self.place(Some(site_pl), [0.0; 3], None, None);
        let building = self.ent(
            "IfcBuilding",
            vec![
                ("GlobalId", t(&self.gid(&["building"]))),
                ("Name", t(p.meta.title.as_str())),
                ("ObjectPlacement", r(bld_pl)),
                ("CompositionType", en("ELEMENT")),
            ],
        );
        let mut storey_ids = Vec::new();
        for l in by_number(&p.levels, |l| l.id.as_str()) {
            let e = l.elevation_mm.0;
            let pl = self.place(Some(bld_pl), [0.0, 0.0, mm(e)], None, None);
            let st = self.ent(
                "IfcBuildingStorey",
                vec![
                    ("GlobalId", t(&self.gid(&[l.id.as_str()]))),
                    ("Name", t(&l.name)),
                    ("ObjectPlacement", r(pl)),
                    ("CompositionType", en("ELEMENT")),
                    ("Elevation", f(mm(e))),
                ],
            );
            self.skt_element(l.id.as_str(), l.origin.as_ref(), st);
            storey_ids.push(st);
            self.storeys.insert(
                l.id.as_str().to_string(),
                Storey {
                    placement: Some(pl),
                    entity: Some(st),
                    elevation: e,
                    ..Storey::default()
                },
            );
        }
        self.rel_aggregates("project", project, &[site]);
        self.rel_aggregates("site", site, &[building]);
        self.rel_aggregates("building", building, &storey_ids);

        for s in by_number(&p.arch.spaces, |s| s.id.as_str()) {
            self.space(s);
        }
        for w in by_number(&p.arch.walls, |w| w.id.as_str()) {
            self.wall(w);
        }
        self.coverings();
        for s in by_number(&p.arch.stairs, |s| s.id.as_str()) {
            self.stair(s);
        }
        for r in by_number(&p.arch.roofs, |r| r.id.as_str()) {
            self.roof(r);
        }
        if let Some(f) = self.rafters {
            self.frame_of_roof(f);
        }
        for s in by_number(&p.structure.slabs, |s| s.id.as_str()) {
            self.slab(s);
        }
        for c in by_number(&p.structure.columns, |c| c.id.as_str()) {
            self.column(c);
        }
        for b in by_number(&p.structure.beams, |b| b.id.as_str()) {
            self.beam(b);
        }
        for x in by_number(&p.structure.footings, |x| x.id.as_str()) {
            self.footing(x);
        }
        for x in by_number(&p.structure.piles, |x| x.id.as_str()) {
            self.pile(x);
        }
        if options.ground_mm > 0 {
            self.ground(options.ground_mm);
        }
        if let Some(bars) = &options.bars {
            self.bars(options.rebar, bars);
        }
        for x in map::placed(p) {
            self.thing(&x);
        }
        self.services(building);
        self.axes();
        self.relationships();
    }

    /// Containment, spaces, materials and the common property sets, written last so
    /// each relationship lists all its elements.
    fn relationships(&mut self) {
        let storeys = std::mem::take(&mut self.storeys);
        for (id, s) in &storeys {
            let Some(st) = s.entity else { continue };
            if !s.contained.is_empty() {
                self.ent(
                    "IfcRelContainedInSpatialStructure",
                    vec![
                        ("GlobalId", t(&self.gid(&["contains", id]))),
                        ("RelatedElements", refs(&s.contained)),
                        ("RelatingStructure", r(st)),
                    ],
                );
            }
            self.rel_aggregates(&format!("{id} spaces"), st, &s.spaces);
        }
        self.storeys = storeys;
        let associations = std::mem::take(&mut self.associations);
        for (key, (material, elements)) in &associations {
            self.ent(
                "IfcRelAssociatesMaterial",
                vec![
                    ("GlobalId", t(&self.gid(&["material", key]))),
                    ("RelatedObjects", refs(elements)),
                    ("RelatingMaterial", r(*material)),
                ],
            );
        }
        let fill_types = std::mem::take(&mut self.fill_types);
        for (key, (ty, elements)) in &fill_types {
            self.ent(
                "IfcRelDefinesByType",
                vec![
                    ("GlobalId", t(&self.gid(&["type", key]))),
                    ("RelatedObjects", refs(elements)),
                    ("RelatingType", r(*ty)),
                ],
            );
        }
        let commons = std::mem::take(&mut self.commons);
        for (key, (set, elements)) in &commons {
            let props: Vec<EntityId> = set
                .props
                .iter()
                .map(|(name, v)| {
                    let value = match v {
                        Prop::Bool(b) => typed("IFCBOOLEAN", Value::Bool(*b)),
                        Prop::Count(n) => typed("IFCCOUNTMEASURE", Value::Integer(*n)),
                        Prop::Length(x) => typed("IFCPOSITIVELENGTHMEASURE", f(*x)),
                        Prop::Level(x) => typed("IFCLENGTHMEASURE", f(*x)),
                        Prop::Ratio(x) => typed("IFCPOSITIVERATIOMEASURE", f(*x)),
                        Prop::Angle(x) => typed("IFCPOSITIVEPLANEANGLEMEASURE", f(*x)),
                        Prop::Transmittance(x) => typed("IFCTHERMALTRANSMITTANCEMEASURE", f(*x)),
                        Prop::Label(x) => typed("IFCLABEL", t(x)),
                        Prop::Text(x) => typed("IFCTEXT", t(x)),
                    };
                    self.ent(
                        "IfcPropertySingleValue",
                        vec![("Name", t(name)), ("NominalValue", value)],
                    )
                })
                .collect();
            let pset = self.ent(
                "IfcPropertySet",
                vec![
                    ("GlobalId", t(&self.gid(&["pset", key]))),
                    ("Name", t(set.name)),
                    ("HasProperties", refs(&props)),
                ],
            );
            self.ent(
                "IfcRelDefinesByProperties",
                vec![
                    ("GlobalId", t(&self.gid(&["defines", key]))),
                    ("RelatedObjects", refs(elements)),
                    ("RelatingPropertyDefinition", r(pset)),
                ],
            );
        }
    }

    // ------------------------------------------------------------------ elements

    fn space(&mut self, s: &Space) {
        let Some(level) = self.level(&s.level) else {
            self.fail(format!("{}: no level", s.id.as_str()));
            return;
        };
        let Some((pl, _)) = self.storey(s.level.as_str()) else {
            return;
        };
        let place = self.place(Some(pl), [0.0; 3], None, None);
        // The room between the faces of its walls; its contour in the model runs along
        // their axes.
        let mut solids = Vec::new();
        for (outer, holes) in sikkatu_model::extent::free_floor(self.p, s) {
            let ring = |c: &[(i64, i64)]| -> Vec<[f64; 2]> {
                c.iter().map(|&(x, y)| [mm(x), mm(y)]).collect()
            };
            let holes: Vec<Vec<[f64; 2]>> = holes.iter().map(|h| ring(h)).collect();
            let profile = self.outline(&ring(&outer), &holes);
            solids.push(self.extrude(profile, mm(level.height_mm.0), None));
        }
        let body = self.body(&solids);
        let e = self.ent(
            "IfcSpace",
            vec![
                ("GlobalId", t(&self.gid(&[s.id.as_str()]))),
                ("Name", t(s.id.as_str())),
                ("ObjectPlacement", r(place)),
                ("Representation", r(body)),
                ("LongName", t(&s.name)),
                ("CompositionType", en("ELEMENT")),
                ("PredefinedType", en("INTERNAL")),
            ],
        );
        self.skt_element(s.id.as_str(), s.origin.as_ref(), e);
        self.common(
            CommonSet::new(
                "Pset_SpaceCommon",
                vec![("IsExternal", Prop::Bool(map::space_external(s.kind)))],
            ),
            e,
        );
        // The net area of the room as the model gives it.
        let area = self.ent(
            "IfcQuantityArea",
            vec![
                ("Name", t("NetFloorArea")),
                ("AreaValue", f(s.net_area_m2.0)),
            ],
        );
        let set = self.ent(
            "IfcElementQuantity",
            vec![
                ("GlobalId", t(&self.gid(&["quantities", s.id.as_str()]))),
                ("Name", t("Qto_SpaceBaseQuantities")),
                ("MethodOfMeasurement", t("BaseQuantities")),
                ("Quantities", refs(&[area])),
            ],
        );
        self.ent(
            "IfcRelDefinesByProperties",
            vec![
                ("GlobalId", t(&self.gid(&["measures", s.id.as_str()]))),
                ("RelatedObjects", refs(&[e])),
                ("RelatingPropertyDefinition", r(set)),
            ],
        );
        if let Some(st) = self.storeys.get_mut(s.level.as_str()) {
            st.spaces.push(e);
        }
        self.spaces.insert(s.id.as_str().to_string(), e);
    }

    /// A wall, a slab or a footing that openings of the building services may be cut in.
    fn host(&mut self, id: &str, entity: EntityId, place: EntityId, cut: services::Cut) {
        let host = services::Host { entity, place, cut };
        self.hosts.insert(id.to_string(), host);
    }

    fn wall(&mut self, w: &Wall) {
        let Some((pl, _)) = self.storey(w.level.as_str()) else {
            return;
        };
        let ty = self.p.lib.wall_types.iter().find(|x| x.id == w.wall_type);
        let Some(ty) = self.need(ty, || format!("{}: no wall type", w.id.as_str())) else {
            return;
        };
        let thickness = mm(ty.thickness_mm.0);
        // The rooms are on the left of the axis; the middle of a core that is covered lies out
        // of it (PR 4.9).
        let [inside, outside] = ty.faces();
        let middle = (inside - outside) / 2.0;
        let [ax, ay] = xy(&w.a);
        let [bx, by] = xy(&w.b);
        let (dx, dy) = (bx - ax, by - ay);
        let len = (dx * dx + dy * dy).sqrt();
        let place = self.place(Some(pl), [ax, ay, 0.0], Some(UP), Some([dx, dy, 0.0]));
        // The body stops at the columns and under the beam or slab above (`extent`);
        // a wall cut under part of its length is one vertical extrusion per part.
        let pieces = sikkatu_model::extent::wall_pieces(self.p, w);
        // The axis runs from node to node: there the axes of the walls meet, and another
        // program closes the rooms between them (PR 3.19).
        let axis_line = self.polyline2(&[[0.0, 0.0], [len, 0.0]], false);
        let axis = self.rep(self.axis_ctx, "Axis", "Curve2D", &[axis_line]);
        let mut solids = Vec::new();
        // The pieces of a gable that meet under its ridge are one body.
        let goes_on = |a: &Piece, b: &Piece| {
            let sloping = a.height_mm != a.height_to_mm && b.height_mm != b.height_to_mm;
            sloping
                && a.to_mm == b.from_mm
                && a.height_to_mm == b.height_mm
                && a.base_mm == b.base_mm
        };
        for part in pieces.chunk_by(goes_on) {
            let (piece, last) = (&part[0], &part[part.len() - 1]);
            let run = piece.to_mm - piece.from_mm;
            if piece.height_mm == piece.height_to_mm {
                let along = piece.from_mm + run / 2.0;
                let profile = self.rect(along, middle, run, thickness, None);
                let base = mm(piece.base_mm);
                let pos = (piece.base_mm != 0).then(|| self.axis([0.0, 0.0, base], None, None));
                solids.push(self.extrude(profile, mm(piece.height_mm) - base, pos));
            } else {
                // A sloping top: the side of the piece in the vertical plane of the axis,
                // swept across the thickness (local X along the axis, local Y up).
                let base = mm(piece.base_mm);
                let mut side = vec![[piece.from_mm, base], [last.to_mm, base]];
                let top = part.iter().rev();
                side.extend(top.map(|q| [q.to_mm, mm(q.height_to_mm)]));
                side.push([piece.from_mm, mm(piece.height_mm)]);
                // A side with no height at one end is a triangle.
                side.dedup();
                if side.first() == side.last() {
                    side.pop();
                }
                let pos = self.axis([0.0, inside, 0.0], Some([0.0, -1.0, 0.0]), Some(X));
                let profile = self.outline(&side, &[]);
                solids.push(self.extrude(profile, thickness, Some(pos)));
            }
        }
        let body = self.rep(self.body_ctx, "Body", "SweptSolid", &solids);
        let shape = self.shape(&[axis, body]);
        let e = self.occ(
            table::IFCWALL,
            &self.gid(&[w.id.as_str()]),
            map::wall_type(self.p, w),
            w.id.as_str(),
            place,
            Some(shape),
        );
        self.skt_element(w.id.as_str(), w.origin.as_ref(), e);
        self.associate_layers(&w.wall_type, e);
        let mut props = vec![
            ("IsExternal", Prop::Bool(w.external)),
            ("LoadBearing", Prop::Bool(w.load_bearing)),
        ];
        // Of the whole wall with what covers it, where its layers are known.
        if let Some(u) = &ty.u_w_m2k {
            props.push(("ThermalTransmittance", Prop::Transmittance(u.value.0)));
        }
        self.common(CommonSet::new("Pset_WallCommon", props), e);
        self.contain(w.level.as_str(), e);
        // What passes through a wall passes through all that covers it.
        let (zero, covers) = (0.0, mm(ty.outside_mm()));
        let (from, thickness_all) = (-outside - covers, thickness + covers);
        let cut = Cut::Side {
            from,
            thickness: thickness_all,
            zero,
        };
        self.host(w.id.as_str(), e, place, cut);
        let openings: Vec<&Opening> = by_number(&self.p.arch.openings, |o| o.id.as_str())
            .into_iter()
            .filter(|o| o.host == w.id)
            .collect();
        for o in openings {
            self.opening(o, w, e, place, (thickness, middle));
        }
    }

    /// The void in the wall and the door or window that fills it, in the middle of the core,
    /// `t_mm` thick, which lies `middle` to the left of the axis.
    fn opening(
        &mut self,
        o: &Opening,
        w: &Wall,
        wall: EntityId,
        wall_pl: EntityId,
        (t_mm, middle): (f64, f64),
    ) {
        let width = mm(o.width_mm.0);
        let height = mm(o.head_mm.0 - o.sill_mm.0);
        let place = self.place(
            Some(wall_pl),
            [mm(o.offset_mm.0), middle, mm(o.sill_mm.0)],
            None,
            None,
        );
        let margin = mm(map::OPENING_MARGIN_MM);
        let profile = self.rect(width / 2.0, 0.0, width, t_mm + 2.0 * margin, None);
        let solid = self.extrude(profile, height, None);
        let body = self.body(&[solid]);
        let void = self.occ(
            table::IFCOPENINGELEMENT,
            &self.gid(&[o.id.as_str(), "void"]),
            "OPENING",
            o.id.as_str(),
            place,
            Some(body),
        );
        self.ent(
            "IfcRelVoidsElement",
            vec![
                ("GlobalId", t(&self.gid(&["voids", o.id.as_str()]))),
                ("RelatingBuildingElement", r(wall)),
                ("RelatedOpeningElement", r(void)),
            ],
        );
        let ty = self
            .p
            .lib
            .opening_types
            .iter()
            .find(|x| x.id == o.opening_type);
        let Some(ty) = self.need(ty, || format!("{}: no opening type", o.id.as_str())) else {
            return;
        };
        let op = ty.operation_or_default();
        // A leaf that opens to the right of the wall gets the frame turned round, so it
        // opens towards +y as IFC draws it; its hinges then are at the low x when they
        // are at the jamb nearer `b`.
        let (turned, hinge_low) = match (o.kind, op) {
            (OpeningKind::Door, Operation::Hinged) => {
                let sw = o.swing_or_default();
                let turned = sw.side == SwingSide::Right;
                (turned, (sw.hinge == Jamb::A) != turned)
            }
            _ => (false, true),
        };
        let fill_pl = if turned {
            self.place(
                Some(place),
                [width, 0.0, 0.0],
                Some(UP),
                Some([-1.0, 0.0, 0.0]),
            )
        } else {
            self.place(Some(place), [0.0; 3], None, None)
        };
        // The frame is as deep as its type, not deeper than the wall.
        let depth = mm(ty.depth_or_default().0.min(t_mm as i64));
        let profile = self.rect(width / 2.0, 0.0, width, depth, None);
        let solid = self.extrude(profile, height, None);
        let body = self.body(&[solid]);
        let gid = self.gid(&[o.id.as_str()]);
        let mut attrs = vec![
            ("GlobalId", t(&gid)),
            ("Name", t(o.id.as_str())),
            ("ObjectPlacement", r(fill_pl)),
            ("Representation", r(body)),
            ("OverallHeight", f(height)),
            ("OverallWidth", f(width)),
        ];
        if let Some(mark) = self.marks.and_then(|m| m.get(o.id.as_str())) {
            attrs.push(("Tag", t(mark)));
        }
        let (entity, pset, scheme, user) = match o.kind {
            OpeningKind::Door => {
                let operation = map::door_operation(op, o.width_mm.0, hinge_low);
                attrs.push(("PredefinedType", en("DOOR")));
                attrs.push(("OperationType", en(operation)));
                ("IfcDoor", "Pset_DoorCommon", operation, None)
            }
            OpeningKind::Window => {
                let (partitioning, user) = map::window_partitioning(op, o.width_mm.0);
                attrs.push(("PredefinedType", en("WINDOW")));
                attrs.push(("PartitioningType", en(partitioning)));
                if let Some(u) = user {
                    attrs.push(("UserDefinedPartitioningType", t(u)));
                }
                ("IfcWindow", "Pset_WindowCommon", partitioning, user)
            }
        };
        let e = self.ent(entity, attrs);
        let type_key = self.fill_type(ty, scheme, user);
        if let Some(x) = self.fill_types.get_mut(&type_key) {
            x.1.push(e);
        }
        self.ent(
            "IfcRelFillsElement",
            vec![
                ("GlobalId", t(&self.gid(&["fills", o.id.as_str()]))),
                ("RelatingOpeningElement", r(void)),
                ("RelatedBuildingElement", r(e)),
            ],
        );
        self.skt_element(o.id.as_str(), o.origin.as_ref(), e);
        self.common(
            CommonSet::new(pset, vec![("IsExternal", Prop::Bool(w.external))]),
            e,
        );
        self.contain(w.level.as_str(), e);
    }

    /// The `IfcDoorType` or `IfcWindowType` of an opening type that opens by `scheme`
    /// (`OperationType` of a door, `PartitioningType` of a window): written on first use,
    /// with the panels of a door and the material of the frame; its key.
    fn fill_type(&mut self, ty: &OpeningType, scheme: &str, user: Option<&str>) -> String {
        let key = format!("{} {scheme}", ty.id.as_str());
        if self.fill_types.contains_key(&key) {
            return key;
        }
        let gid = self.gid(&[ty.id.as_str(), scheme]);
        let e = match ty.kind {
            OpeningKind::Door => {
                let panels: Vec<EntityId> = map::door_panels(scheme)
                    .into_iter()
                    .map(|(position, operation, width)| {
                        let mut attrs = vec![
                            (
                                "GlobalId",
                                t(&self.gid(&[ty.id.as_str(), scheme, "panel", position])),
                            ),
                            ("PanelOperation", en(operation)),
                            ("PanelPosition", en(position)),
                        ];
                        if let Some(w) = width {
                            attrs.push(("PanelWidth", f(w)));
                        }
                        self.ent("IfcDoorPanelProperties", attrs)
                    })
                    .collect();
                self.ent(
                    "IfcDoorType",
                    vec![
                        ("GlobalId", t(&gid)),
                        ("Name", t(&ty.name)),
                        ("HasPropertySets", refs(&panels)),
                        ("Tag", t(ty.id.as_str())),
                        ("PredefinedType", en("DOOR")),
                        ("OperationType", en(scheme)),
                    ],
                )
            }
            OpeningKind::Window => {
                let mut attrs = vec![
                    ("GlobalId", t(&gid)),
                    ("Name", t(&ty.name)),
                    ("Tag", t(ty.id.as_str())),
                    ("PredefinedType", en("WINDOW")),
                    ("PartitioningType", en(scheme)),
                ];
                if let Some(u) = user {
                    attrs.push(("UserDefinedPartitioningType", t(u)));
                }
                self.ent("IfcWindowType", attrs)
            }
        };
        let material = ty.material_or_default();
        let (name, category) = map::opening_material(material);
        let mkey = format!("frame {category}");
        let m = match self.materials.get(&mkey) {
            Some(&m) => m,
            None => {
                let m = self.ent(
                    "IfcMaterial",
                    vec![("Name", t(name)), ("Category", t(category))],
                );
                self.materials.insert(mkey.clone(), m);
                m
            }
        };
        self.associate(mkey, m, e);
        self.fill_types.insert(key.clone(), (e, Vec::new()));
        key
    }

    fn slab(&mut self, s: &Slab) {
        let (Some(level), Some(lowest)) = (self.level(&s.level), self.lowest) else {
            self.fail(format!("{}: no level", s.id.as_str()));
            return;
        };
        let Some((pl, _)) = self.storey(s.level.as_str()) else {
            return;
        };
        let thickness = mm(s.thickness_mm.0);
        let bottom = mm(s.top(level).0 - level.elevation_mm.0) - thickness;
        let place = self.place(Some(pl), [0.0, 0.0, bottom], None, None);
        let mut wells = Vec::new();
        for h in &s.holes {
            let stair = self.p.arch.stairs.iter().find(|x| &x.id == h);
            let Some(stair) = self.need(stair, || {
                format!("{}: no stair {}", s.id.as_str(), h.as_str())
            }) else {
                return;
            };
            wells.push(stair.rect.clone());
        }
        let mut solids = Vec::new();
        for (outer, holes) in sikkatu_model::extent::slab_parts(&s.contour, &wells) {
            let ring = |c: &[(i64, i64)]| -> Vec<[f64; 2]> {
                c.iter().map(|&(x, y)| [mm(x), mm(y)]).collect()
            };
            let holes: Vec<Vec<[f64; 2]>> = holes.iter().map(|h| ring(h)).collect();
            let profile = self.outline(&ring(&outer), &holes);
            solids.push(self.extrude(profile, thickness, None));
        }
        let body = self.body(&solids);
        let e = self.occ(
            table::IFCSLAB,
            &self.gid(&[s.id.as_str()]),
            map::slab_type(s.kind, level, lowest),
            s.id.as_str(),
            place,
            Some(body),
        );
        self.skt_element(s.id.as_str(), s.origin.as_ref(), e);
        self.associate_material(&s.material, e);
        self.common(
            CommonSet::new(
                "Pset_SlabCommon",
                vec![
                    ("IsExternal", Prop::Bool(false)),
                    ("LoadBearing", Prop::Bool(true)),
                ],
            ),
            e,
        );
        self.contain(s.level.as_str(), e);
        self.host(s.id.as_str(), e, place, Cut::Down { thickness });
    }

    fn column(&mut self, c: &Column) {
        let Some([x, y]) = self.node(&c.node) else {
            return;
        };
        let storey = self.storey_at(c.bottom_z_mm.0);
        let Some((pl, elevation)) = self.storey(&storey) else {
            return;
        };
        let along = match c.rotation_deg {
            0 => X,
            90 => Y,
            180 => [-1.0, 0.0, 0.0],
            270 => [0.0, -1.0, 0.0],
            other => {
                self.fail(format!("{}: rotation {other}", c.id.as_str()));
                return;
            }
        };
        let Some((b, h)) = self.section(&c.section) else {
            return;
        };
        let place = self.place(
            Some(pl),
            [x, y, mm(c.bottom_z_mm.0 - elevation)],
            Some(UP),
            Some(along),
        );
        let profile = self.rect(0.0, 0.0, b, h, Some(c.section.as_str()));
        let solid = self.extrude(profile, mm(c.top_z_mm.0 - c.bottom_z_mm.0), None);
        let body = self.body(&[solid]);
        let e = self.occ(
            table::IFCCOLUMN,
            &self.gid(&[c.id.as_str()]),
            "COLUMN",
            c.id.as_str(),
            place,
            Some(body),
        );
        self.skt_element(c.id.as_str(), c.origin.as_ref(), e);
        self.associate_profile(&c.section, &c.material, e);
        self.common(
            CommonSet::new(
                "Pset_ColumnCommon",
                vec![
                    ("IsExternal", Prop::Bool(false)),
                    ("LoadBearing", Prop::Bool(true)),
                ],
            ),
            e,
        );
        self.contain(&storey, e);
    }

    /// A member between two grid nodes with its top at `top_z`: placed at the first
    /// node with local X along it, its section swept from node to node; with the flank of a
    /// grade beam at its side, and its ledges under the posts of landings.
    fn member(
        &mut self,
        (a, b): (&Node, &Node),
        top_z: i64,
        section: &SecId,
        storey: &str,
        (flank, ledges): (Option<&Flank>, &[Rect]),
    ) -> Option<(EntityId, EntityId)> {
        let [ax, ay] = self.node(a)?;
        let [bx, by] = self.node(b)?;
        let (w, h) = self.section(section)?;
        let (pl, elevation) = self.storey(storey)?;
        let (dx, dy) = (bx - ax, by - ay);
        let len = (dx * dx + dy * dy).sqrt();
        let place = self.place(
            Some(pl),
            [ax, ay, mm(top_z - elevation) - h / 2.0],
            Some(UP),
            Some([dx, dy, 0.0]),
        );
        // In the solid's own axes local Z runs along the member, X across it, Y up.
        let position = self.axis([0.0; 3], Some(X), Some(Y));
        let profile = self.rect(0.0, 0.0, w, h, Some(section.as_str()));
        let mut solids = vec![self.extrude(profile, len, Some(position))];
        if let Some(l) = flank {
            let (from, to) = (mm(l.from_mm.0), mm(l.to_mm.0));
            let left = match l.side {
                FlankSide::Left => 1.0,
                FlankSide::Right => -1.0,
            };
            let (near, far) = (w / 2.0, mm(l.out_mm.0));
            let middle = left * (near + far) / 2.0;
            let profile = self.rect((from + to) / 2.0, middle, to - from, far - near, None);
            let position = self.axis([0.0, 0.0, -h / 2.0], None, None);
            solids.push(self.extrude(profile, h, Some(position)));
        }
        for r in ledges {
            // In the axes of the beam: along it and to its left.
            let corners = [(r.x0, r.y0), (r.x1, r.y1)].map(|(x, y)| {
                let (x, y) = (mm(x) - ax, mm(y) - ay);
                [(x * dx + y * dy) / len, (y * dx - x * dy) / len]
            });
            let [[u0, v0], [u1, v1]] = corners;
            let (u, v) = ((u0 + u1) / 2.0, (v0 + v1) / 2.0);
            let profile = self.rect(u, v, (u1 - u0).abs(), (v1 - v0).abs(), None);
            let position = self.axis([0.0, 0.0, -h / 2.0], None, None);
            solids.push(self.extrude(profile, h, Some(position)));
        }
        let body = self.body(&solids);
        Some((place, body))
    }

    fn beam(&mut self, b: &sikkatu_model::Beam) {
        let Some(level) = self.level(&b.level) else {
            self.fail(format!("{}: no level", b.id.as_str()));
            return;
        };
        let top = b.top(level).0;
        let level = b.level.as_str();
        let made = self.member((&b.a, &b.b), top, &b.section, level, (None, &[]));
        let Some((place, body)) = made else {
            return;
        };
        let e = self.occ(
            table::IFCBEAM,
            &self.gid(&[b.id.as_str()]),
            map::beam_type(b.kind),
            b.id.as_str(),
            place,
            Some(body),
        );
        self.skt_element(b.id.as_str(), b.origin.as_ref(), e);
        self.associate_profile(&b.section, &b.material, e);
        self.common(
            CommonSet::new(
                "Pset_BeamCommon",
                vec![
                    ("IsExternal", Prop::Bool(false)),
                    ("LoadBearing", Prop::Bool(true)),
                ],
            ),
            e,
        );
        self.contain(b.level.as_str(), e);
    }

    fn footing(&mut self, x: &Footing) {
        let storey = self.storey_at(x.top_z_mm.0);
        let mut cut = Cut::Down { thickness: 0.0 };
        let made = match x.kind {
            FootingKind::GradeBeam => {
                let (Some(a), Some(b), Some(sec)) = (&x.a, &x.b, &x.section) else {
                    self.fail(format!(
                        "{}: a grade beam needs a, b and section",
                        x.id.as_str()
                    ));
                    return;
                };
                if let Some((thickness, h)) = self.section(sec) {
                    let zero = mm(x.top_z_mm.0) - h / 2.0;
                    cut = Cut::Side {
                        from: -thickness / 2.0,
                        thickness,
                        zero,
                    };
                }
                let ledges = landing::ledges(self.p).into_iter();
                let ledges: Vec<Rect> = ledges.filter(|l| l.0 == x.id).map(|l| l.1).collect();
                let beside = (x.flank.as_ref(), ledges.as_slice());
                self.member((a, b), x.top_z_mm.0, sec, &storey, beside)
            }
            FootingKind::Raft | FootingKind::PileCap => {
                let (Some(contour), Some(thickness)) = (&x.contour, x.thickness_mm) else {
                    self.fail(format!(
                        "{}: a cap needs contour and thickness",
                        x.id.as_str()
                    ));
                    return;
                };
                let Some((pl, elevation)) = self.storey(&storey) else {
                    return;
                };
                let th = mm(thickness.0);
                let place = self.place(
                    Some(pl),
                    [0.0, 0.0, mm(x.top_z_mm.0 - elevation) - th],
                    None,
                    None,
                );
                let outer: Vec<[f64; 2]> = contour.iter().map(xy).collect();
                let profile = self.outline(&outer, &[]);
                let solid = self.extrude(profile, th, None);
                let body = self.body(&[solid]);
                cut = Cut::Down { thickness: th };
                Some((place, body))
            }
        };
        let Some((place, body)) = made else { return };
        // A raft is a slab (`map::footing_class`).
        let class = match x.kind {
            FootingKind::Raft => table::IFCSLAB,
            FootingKind::PileCap | FootingKind::GradeBeam => table::IFCFOOTING,
        };
        let e = self.occ(
            class,
            &self.gid(&[x.id.as_str()]),
            map::footing_type(x.kind),
            x.id.as_str(),
            place,
            Some(body),
        );
        self.skt_element(x.id.as_str(), x.origin.as_ref(), e);
        match (&x.kind, &x.section) {
            (FootingKind::GradeBeam, Some(sec)) => self.associate_profile(sec, &x.material, e),
            _ => self.associate_material(&x.material, e),
        }
        // A raft is a slab: the common set of a slab, as the floors of the storeys above.
        let common = match x.kind {
            FootingKind::Raft => CommonSet::new(
                "Pset_SlabCommon",
                vec![
                    ("IsExternal", Prop::Bool(false)),
                    ("LoadBearing", Prop::Bool(true)),
                ],
            ),
            _ => CommonSet::new(
                "Pset_FootingCommon",
                vec![("LoadBearing", Prop::Bool(true))],
            ),
        };
        self.common(common, e);
        self.contain(&storey, e);
        self.host(x.id.as_str(), e, place, cut);
    }

    fn pile(&mut self, x: &Pile) {
        let storey = self.storey_at(x.head_z_mm.0);
        let Some((pl, elevation)) = self.storey(&storey) else {
            return;
        };
        let Some((b, h)) = self.section(&x.section) else {
            return;
        };
        let place = self.place(
            Some(pl),
            [
                mm(x.x_mm.0),
                mm(x.y_mm.0),
                mm(x.head_z_mm.0 - x.length_mm.0 - elevation),
            ],
            None,
            None,
        );
        let profile = self.rect(0.0, 0.0, b, h, Some(x.section.as_str()));
        let solid = self.extrude(profile, mm(x.length_mm.0), None);
        let body = self.body(&[solid]);
        let e = self.occ(
            table::IFCPILE,
            &self.gid(&[x.id.as_str()]),
            "DRIVEN",
            x.id.as_str(),
            place,
            Some(body),
        );
        self.skt_element(x.id.as_str(), x.origin.as_ref(), e);
        self.associate_profile(&x.section, &x.material, e);
        self.common(
            CommonSet::new("Pset_PileCommon", vec![("LoadBearing", Prop::Bool(true))]),
            e,
        );
        self.contain(&storey, e);
    }

    /// A heavy thing of the user (PR 4.8): the box of its sides and its height where it
    /// stands, called as the user calls it.
    fn thing(&mut self, x: &Placed) {
        let storey = self.storey_at(x.z[0].0);
        let Some((pl, elevation)) = self.storey(&storey) else {
            return;
        };
        let ([ax, ay], [bx, by]) = (xy(&x.rect.min), xy(&x.rect.max));
        let at = [(ax + bx) / 2.0, (ay + by) / 2.0, mm(x.z[0].0 - elevation)];
        let place = self.place(Some(pl), at, None, None);
        let id = x.thing.id.as_str();
        let profile = self.rect(0.0, 0.0, bx - ax, by - ay, None);
        let solid = self.extrude(profile, mm(x.z[1].0 - x.z[0].0), None);
        let body = self.body(&[solid]);
        let (class, predefined, word) = map::thing_class(x.thing.kind);
        let kind = match class {
            map::IFCTANK => table::IFCTANK,
            map::IFCSANITARYTERMINAL => table::IFCSANITARYTERMINAL,
            map::IFCFURNITURE => table::IFCFURNITURE,
            _ => table::IFCBUILDINGELEMENTPROXY,
        };
        let mut draft = OccurrenceDraft::new()
            .name(id)
            .placement(place)
            .representation(body);
        if let Some(w) = word {
            draft = draft.object_type(w);
        }
        if let Some(name) = &x.thing.name {
            draft = draft.description(name);
        }
        let e = self.occurrence(kind, &self.gid(&[id]), predefined, draft);
        self.skt_element(id, None, e);
        self.contain(&storey, e);
    }

    /// The axes of the building (PR 3.19): those a drawing marks 1, 2, 3 run along Y, those
    /// it marks with letters along X. They stand in the lowest storey, the container IFC4
    /// gives a grid by default; a house without axes both ways has no `IfcGrid`.
    fn axes(&mut self) {
        let (across, along) = map::axes(self.p);
        if across.is_empty() || along.is_empty() {
            return;
        }
        let Some(level) = self.lowest else { return };
        let Some((pl, _)) = self.storey(level.id.as_str()) else {
            return;
        };
        let mut lines = Vec::new();
        let mut rows = Vec::new();
        for axes in [along, across] {
            let mut row = Vec::new();
            for a in axes {
                let (at, from, to) = (mm(a.pos_mm.0), mm(a.from_mm.0), mm(a.to_mm.0));
                let ends = match a.dir {
                    GridDir::X => [[at, from], [at, to]],
                    GridDir::Y => [[from, at], [to, at]],
                };
                let line = self.polyline2(&ends, false);
                lines.push(line);
                row.push(self.ent(
                    "IfcGridAxis",
                    vec![
                        ("AxisTag", t(&a.label)),
                        ("AxisCurve", r(line)),
                        ("SameSense", Value::Bool(true)),
                    ],
                ));
            }
            rows.push(row);
        }
        let ctx = self.ent(
            "IfcGeometricRepresentationSubContext",
            vec![
                ("ContextIdentifier", t("FootPrint")),
                ("ContextType", t("Model")),
                ("ParentContext", r(self.model_ctx)),
                ("TargetView", en("MODEL_VIEW")),
            ],
        );
        let set = self.ent("IfcGeometricCurveSet", vec![("Elements", refs(&lines))]);
        let plan = self.rep(ctx, "FootPrint", "GeometricCurveSet", &[set]);
        let shape = self.shape(&[plan]);
        let place = self.place(Some(pl), [0.0; 3], None, None);
        let e = self.ent(
            "IfcGrid",
            vec![
                ("GlobalId", t(&self.gid(&["grid"]))),
                ("ObjectPlacement", r(place)),
                ("Representation", r(shape)),
                ("UAxes", refs(&rows[0])),
                ("VAxes", refs(&rows[1])),
                ("PredefinedType", en("RECTANGULAR")),
            ],
        );
        self.contain(level.id.as_str(), e);
    }

    /// The roof on the top level; each plane a slab `ROOF` inside it, its points the
    /// underside, swept the thickness of the roof along the normal that points up. Where
    /// several planes meet they are swept straight up, as far as gives the same thickness:
    /// so their upper sides meet over the ridge and the hips too, with no gap between them,
    /// and where a slope changes on its way up, both parts by the steeper (PR 5.7).
    fn roof(&mut self, roof: &Roof) {
        let top = self
            .p
            .levels
            .iter()
            .max_by_key(|l| (l.elevation_mm.0, l.id.number()))
            .map(|l| l.id.as_str().to_string());
        let Some(storey) = self.need(top, || "no levels".to_string()) else {
            return;
        };
        let Some((pl, elevation)) = self.storey(&storey) else {
            return;
        };
        let place = self.place(Some(pl), [0.0; 3], None, None);
        let e = self.occ(
            table::IFCROOF,
            &self.gid(&[roof.id.as_str()]),
            map::roof_type(roof.kind),
            roof.id.as_str(),
            place,
            None,
        );
        self.skt_element(roof.id.as_str(), roof.origin.as_ref(), e);
        self.common(
            CommonSet::new("Pset_RoofCommon", vec![("IsExternal", Prop::Bool(true))]),
            e,
        );
        self.contain(&storey, e);
        let upright = sikkatu_model::roof::upright_mm(roof);
        let over = self.rafters.filter(|f| f.roof == roof.id).map(over_rafters);
        let mut parts = Vec::new();
        for (i, plane) in roof.planes.iter().enumerate() {
            let pts: Vec<[f64; 3]> = plane
                .points
                .iter()
                .map(|q| [mm(q.0 .0), mm(q.1 .0), mm(q.2 .0 - elevation)])
                .collect();
            if pts.len() < 3 {
                self.fail(format!(
                    "{}: plane {} has {} points",
                    roof.id.as_str(),
                    i + 1,
                    pts.len()
                ));
                return;
            }
            let o = pts[0];
            let u = sub3(pts[1], o);
            let mut n = cross3(u, sub3(pts[pts.len() - 1], o));
            if n[2] < 0.0 {
                n = [-n[0], -n[1], -n[2]];
            }
            let v = cross3(n, u);
            let (lu, lv) = (length3(u), length3(v));
            if lu == 0.0 || lv == 0.0 {
                self.fail(format!(
                    "{}: plane {} is degenerate",
                    roof.id.as_str(),
                    i + 1
                ));
                return;
            }
            let local: Vec<[f64; 2]> = pts
                .iter()
                .map(|&q| {
                    let d = sub3(q, o);
                    [dot3(d, u) / lu, dot3(d, v) / lv]
                })
                .collect();
            let spl = self.place(Some(place), o, Some(n), Some(u));
            let profile = self.outline(&local, &[]);
            let thick = mm(roof.thickness_or_default().0);
            // Straight up as the plane sees it.
            let up = [u[2] / lu, v[2] / lv, n[2] / length3(n)];
            let solid = if let Some(over) = over {
                // The covering lies on the rafters, that are drawn.
                let high = (upright.unwrap_or(thick / up[2]) - over).max(COVERING_MM);
                let start = self.axis(up.map(|k| k * over), None, None);
                self.extrude_to(profile, up, high, Some(start))
            } else if roof.planes.len() > 1 {
                let high = upright.unwrap_or(thick / up[2]);
                self.extrude_to(profile, up, high, None)
            } else {
                self.extrude(profile, thick, None)
            };
            let body = self.body(&[solid]);
            let n_text = (i + 1).to_string();
            let slab = self.occ(
                table::IFCSLAB,
                &self.gid(&[roof.id.as_str(), "plane", &n_text]),
                "ROOF",
                &format!("{} {}", roof.id.as_str(), n_text),
                spl,
                Some(body),
            );
            parts.push(slab);
        }
        self.rel_aggregates(&format!("{} planes", roof.id.as_str()), e, &parts);
    }

    /// The members of the frame of a roof, each a product with its mark and its number, its body
    /// cut as it is sawn; after them the straps over its rafters.
    fn frame_of_roof(&mut self, frame: &RoofFrame) {
        let top = self.p.levels.iter();
        let top = top.max_by_key(|l| (l.elevation_mm.0, l.id.number()));
        let Some(top) = self.need(top, || "no levels".to_string()) else {
            return;
        };
        let storey = top.id.as_str().to_string();
        let Some((pl, elevation)) = self.storey(&storey) else {
            return;
        };
        let (name, category) = match frame.material {
            RafterKind::Timber => ("Timber", "wood"),
            RafterKind::Steel => ("Steel", "steel"),
        };
        let mut all = Vec::new();
        for (n, m) in frame.members.iter().enumerate() {
            all.push(("member", n + 1, &m.mark, m.a, None));
        }
        for (n, x) in frame.braces.iter().enumerate() {
            all.push(("brace", n + 1, &x.mark, x.a, Some(x)));
        }
        for (what, number, mark, a, strap) in all {
            let part = frame.parts.iter().find(|p| p.mark == *mark);
            let Some(part) = self.need(part, || format!("no part {mark}")) else {
                return;
            };
            let solids = match strap {
                Some(x) => vec![strap_body(frame, x, &part.made)],
                None => bodies(&frame.members[number - 1], &part.made),
            };
            let place = self.place(
                Some(pl),
                [mm(a[0]), mm(a[1]), mm(a[2] - elevation)],
                None,
                None,
            );
            let faces = self.faces(&solids, a.map(mm));
            let rep = self.rep(self.body_ctx, "Body", "Tessellation", &[faces]);
            let body = self.shape(&[rep]);
            let profile = map::profile(&part.made);
            let mut draft = OccurrenceDraft::new()
                .name(mark)
                .placement(place)
                .representation(body);
            if let Some(profile) = &profile {
                draft = draft.object_type(profile);
            }
            let id = self.gid(&[frame.roof.as_str(), what, &number.to_string()]);
            let e = self.occurrence(table::IFCMEMBER, &id, map::member_type(part.kind), draft);
            // Straps are of steel under timber too.
            let (name, category) = if strap.is_some() {
                ("Steel", "steel")
            } else {
                (name, category)
            };
            let key = format!("rafters {category}");
            let material = match self.associations.get(&key) {
                Some((material, _)) => *material,
                None => self.ent(
                    "IfcMaterial",
                    vec![("Name", t(name)), ("Category", t(category))],
                ),
            };
            self.associate(key, material, e);
            self.common(
                CommonSet::new(
                    "Pset_MemberCommon",
                    vec![
                        ("IsExternal", Prop::Bool(false)),
                        ("LoadBearing", Prop::Bool(true)),
                    ],
                ),
                e,
            );
            self.contain(&storey, e);
        }
    }

    /// The flat sides of `solids` as one body, told from the point `at`, to a hundredth of a
    /// millimetre. Where two of them lie on each other all over there is nothing between: the
    /// boards of a member side by side, the halves of a tube.
    fn faces(&mut self, solids: &[Solid], at: [f64; 3]) -> EntityId {
        let mut points: Vec<[i64; 3]> = Vec::new();
        let mut known: BTreeMap<[i64; 3], usize> = BTreeMap::new();
        let mut all: Vec<Vec<usize>> = Vec::new();
        for s in solids {
            let s = s.moved(|p| sub3(p, at));
            // They look out of it.
            let out = s.faces.iter().map(|f| dot3(normal(f), f[0])).sum::<f64>() > 0.0;
            for face in &s.faces {
                let mut ring: Vec<usize> = Vec::new();
                for p in face {
                    let key = p.map(|v| (v * 100.0).round() as i64);
                    let n = *known.entry(key).or_insert_with(|| {
                        points.push(key);
                        points.len()
                    });
                    if ring.last() != Some(&n) {
                        ring.push(n);
                    }
                }
                while ring.len() > 1 && ring.first() == ring.last() {
                    ring.pop();
                }
                if ring.len() < 3 {
                    continue;
                }
                if !out {
                    ring.reverse();
                }
                all.push(ring);
            }
        }
        let key = |ring: &Vec<usize>| {
            let mut key = ring.clone();
            key.sort_unstable();
            key
        };
        let mut times: BTreeMap<Vec<usize>, usize> = BTreeMap::new();
        for ring in &all {
            *times.entry(key(ring)).or_default() += 1;
        }
        all.retain(|ring| times[&key(ring)] == 1);
        let coordinates = points.iter().map(|p| {
            let one = |v: &i64| f(*v as f64 / 100.0);
            Value::List(p.iter().map(one).collect())
        });
        let list = self.ent(
            "IfcCartesianPointList3D",
            vec![("CoordList", Value::List(coordinates.collect()))],
        );
        let faces: Vec<EntityId> = all
            .iter()
            .map(|ring| {
                let index = ring.iter().map(|n| Value::Integer(*n as i64)).collect();
                self.ent(
                    "IfcIndexedPolygonalFace",
                    vec![("CoordIndex", Value::List(index))],
                )
            })
            .collect();
        self.ent(
            "IfcPolygonalFaceSet",
            vec![
                ("Coordinates", r(list)),
                ("Closed", Value::Bool(true)),
                ("Faces", refs(&faces)),
            ],
        )
    }

    /// How far the concrete of a stair goes down under its first riser, which is at
    /// `start`, and how thick the floor it leads to is. It goes down to the floor or the
    /// raft it stands on; at the edge of a floor it is as deep there as a flight is thick.
    fn stair_ends(&self, s: &Stair, start: [f64; 2], [from, to]: [&Level; 2]) -> [f64; 2] {
        let waist = catalog::STAIR_WAIST_MM;
        let p = &self.p.structure;
        let start = Pt::new(start[0].round() as i64, start[1].round() as i64);
        let within = |c: &[Xy]| units::poly(c).locate(start) == Location::Inside;
        let well = |id: &StrId| {
            let stair = self.p.arch.stairs.iter().find(|x| &x.id == id);
            stair.is_some_and(|x| {
                let [a, b] = [&x.rect.min, &x.rect.max].map(|q| q.pt());
                a.x < start.x && start.x < b.x && a.y < start.y && start.y < b.y
            })
        };
        let on = |q: &&Slab| {
            let here = q.level == s.from && q.top(from) == from.elevation_mm;
            here && within(&q.contour) && !q.holes.iter().any(well)
        };
        let raft = p.footings.iter().find(|f| f.kind == FootingKind::Raft);
        let lowest = self.lowest.is_some_and(|l| l.id == from.id);
        let foot = match (p.slabs.iter().any(|q| on(&q)), raft) {
            (true, _) => 0,
            (_, Some(raft)) if lowest => from.elevation_mm.0 - raft.top_z_mm.0,
            _ if lowest => 0,
            _ => waist,
        };
        let above = p.slabs.iter().filter(|q| {
            let level = self.level(&q.level);
            level.is_some_and(|l| q.top(l) == to.elevation_mm)
        });
        let above = above.map(|q| q.thickness_mm.0).fold(waist, i64::min);
        [mm(foot.clamp(0, waist)), mm(above)]
    }

    /// The stair in its rectangle: the first riser on the side `start`, the flights of
    /// `catalog::flights`. A straight stair runs its flights in line with a landing as
    /// long as the stair is wide between each two; a U-shaped one has two flights side
    /// by side and a landing across the far end. The first flight lies on the `hand`
    /// side of the rectangle as one faces up it, the second flight of a U-shaped stair
    /// on the other side.
    ///
    /// The body is all of the concrete there is, the one the bars are laid in and checked
    /// against (PR 5.3): the flights go on under what they lead to and down to what they
    /// stand on, the landing goes into the wall, and what is left of the floor between the
    /// last riser and the edge of the well is there.
    fn stair(&mut self, s: &Stair) {
        let (Some(from), Some(to)) = (self.level(&s.from), self.level(&s.to)) else {
            self.fail(format!("{}: no level", s.id.as_str()));
            return;
        };
        let Some((pl, _)) = self.storey(s.from.as_str()) else {
            return;
        };
        let height = to.elevation_mm.0 - from.elevation_mm.0;
        let flights = catalog::flights(s.kind, s.risers, height);
        if flights.iter().any(|&n| n < 2) {
            self.fail(format!("{}: {} risers", s.id.as_str(), s.risers));
            return;
        }
        let rise = mm(height) / f64::from(s.risers);
        let tread = mm(s.tread_mm.0);
        let width = mm(s.width_mm.0);
        let [x0, y0] = xy(&s.rect.min);
        let [x1, y1] = xy(&s.rect.max);
        // `run` up the first flight from the side `start`, `corner` the end of that side
        // on the right hand; `at(a, b, z)` is `a` up the run and `b` to the left of it.
        let (run, corner, len, side) = match s.start_or_default() {
            StairStart::XMin => (X, [x0, y0], x1 - x0, y1 - y0),
            StairStart::XMax => ([-1.0, 0.0, 0.0], [x1, y1], x1 - x0, y1 - y0),
            StairStart::YMin => (Y, [x1, y0], y1 - y0, x1 - x0),
            StairStart::YMax => ([0.0, -1.0, 0.0], [x0, y1], y1 - y0, x1 - x0),
        };
        let right = cross3(run, UP);
        let left = [-right[0], -right[1], -right[2]];
        let at = |a: f64, b: f64, z: f64| -> [f64; 3] {
            [
                corner[0] + run[0] * a + left[0] * b,
                corner[1] + run[1] * a + left[1] * b,
                z,
            ]
        };
        let on_right = s.hand_or_default() == StairHand::Right;
        let waist = mm(catalog::STAIR_WAIST_MM);
        let mut solids = Vec::new();
        let place = self.place(Some(pl), [0.0; 3], None, None);
        // The first riser is at the start of the band of the first flight.
        let first = if on_right {
            width / 2.0
        } else {
            side - width / 2.0
        };
        let [x, y, _] = at(1.0, first, 0.0);
        let [foot, above] = self.stair_ends(s, [x, y], [from, to]);
        // A plate `thick` whose top is at `z`, from one place up the run to another and from
        // `b` as wide as `breadth` to the left.
        let plate = |w: &mut Self, a: [f64; 2], b: f64, breadth: f64, [z, thick]: [f64; 2]| {
            let centre = at((a[0] + a[1]) / 2.0, b + breadth / 2.0, z - thick);
            let pos = w.axis(centre, Some(UP), Some(run));
            let profile = w.rect(0.0, 0.0, a[1] - a[0], breadth, None);
            w.extrude(profile, thick, Some(pos))
        };
        // Less than this of a floor is no part of it.
        const SAME: f64 = 0.5;
        match s.kind {
            StairKind::Straight => {
                // The flights on the `hand` side of the rectangle.
                let (b, toward) = if on_right { (0.0, left) } else { (side, right) };
                let band = if on_right { 0.0 } else { side - width };
                let (mut a, mut z) = (0.0, 0.0);
                for (k, &n) in flights.iter().enumerate() {
                    if k > 0 {
                        solids.push(plate(self, [a, a + width], band, width, [z, waist]));
                        a += width;
                    }
                    let ends = [
                        if k == 0 { foot } else { waist },
                        if k + 1 == flights.len() { above } else { waist },
                    ];
                    let steps = (n, [rise, tread]);
                    solids.push(self.flight(at(a, b, z), run, toward, width, steps, ends));
                    a += f64::from(n - 1) * tread;
                    z += f64::from(n) * rise;
                }
                if len - a > SAME {
                    solids.push(plate(self, [a, len], band, width, [z, above]));
                }
            }
            StairKind::UShape => {
                let (first, second) = (flights[0], flights[1]);
                let run1 = f64::from(first - 1) * tread;
                let landing_z = f64::from(first) * rise;
                let (b1, toward1, b2, toward2) = if on_right {
                    (0.0, left, side, right)
                } else {
                    (side, right, 0.0, left)
                };
                let (up, ends) = ((first, [rise, tread]), [foot, waist]);
                solids.push(self.flight(at(0.0, b1, 0.0), run, toward1, width, up, ends));
                // The landing: from the end of the first flight into the wall at the far end that
                // bears it, across the whole rectangle.
                let far = landing::edge(self.p, s).map_or(0, |e| e.bearing_mm());
                let far = len + mm(far);
                solids.push(plate(self, [run1, far], 0.0, side, [landing_z, waist]));
                // The posts under its far edge, down to what they stand on (PR 5.4).
                for q in landing::posts(self.p, s).into_iter().flatten() {
                    let [x, y] = q.middle();
                    let low = q.z[0] - mm(from.elevation_mm.0);
                    let pos = self.axis([mm(x), mm(y), low], None, None);
                    let sides = [mm(q.rect.width()), mm(q.rect.height())];
                    let profile = self.rect(0.0, 0.0, sides[0], sides[1], None);
                    solids.push(self.extrude(profile, q.high(), Some(pos)));
                }
                // The second flight comes back on the other side of the rectangle.
                let back = [-run[0], -run[1], -run[2]];
                let (up, ends) = ((second, [rise, tread]), [waist, above]);
                let start = at(run1, b2, landing_z);
                solids.push(self.flight(start, back, toward2, width, up, ends));
                let end = run1 - f64::from(second - 1) * tread;
                if end > SAME {
                    let band = if on_right { side - width } else { 0.0 };
                    let top = landing_z + f64::from(second) * rise;
                    solids.push(plate(self, [0.0, end], band, width, [top, above]));
                }
            }
        }
        let body = self.body(&solids);
        let e = self.occ(
            table::IFCSTAIR,
            &self.gid(&[s.id.as_str()]),
            map::stair_type(s.kind),
            s.id.as_str(),
            place,
            Some(body),
        );
        self.skt_element(s.id.as_str(), s.origin.as_ref(), e);
        if let Some(m) = landing::concrete(self.p, s) {
            self.associate_material(&m.id, e);
        }
        self.common(
            CommonSet::new(
                "Pset_StairCommon",
                vec![
                    ("NumberOfRiser", Prop::Count(i64::from(s.risers))),
                    ("RiserHeight", Prop::Length(rise)),
                    ("TreadLength", Prop::Length(tread)),
                ],
            ),
            e,
        );
        self.contain(s.from.as_str(), e);
    }

    /// One flight of so many risers, so high and so deep, rising from `start` along `run`;
    /// its width lies on the `toward` side of `start`. The side profile is the steps over a
    /// waist, swept across the width. It goes `foot` down at its start, and what it leads to
    /// is `head` thick.
    fn flight(
        &mut self,
        start: [f64; 3],
        run: [f64; 3],
        toward: [f64; 3],
        width: f64,
        (risers, [rise, tread]): (u32, [f64; 2]),
        [foot, head]: [f64; 2],
    ) -> EntityId {
        // Steps up to the last tread; the last riser is the front of the landing or the
        // edge of the floor above. The underside runs `STAIR_WAIST_MM` under the line of
        // the nosings until it meets the underside of these.
        let mut outline = vec![[0.0, 0.0]];
        for k in 0..risers - 1 {
            let k = f64::from(k);
            outline.push([k * tread, (k + 1.0) * rise]);
            outline.push([(k + 1.0) * tread, (k + 1.0) * rise]);
        }
        let (last, all) = (f64::from(risers - 1), f64::from(risers));
        let waist = mm(catalog::STAIR_WAIST_MM);
        let under = all * rise - head;
        outline.push([last * tread, under]);
        outline.push([all * tread + (waist - head) * tread / rise, under]);
        outline.push([(waist - foot) * tread / rise, -foot]);
        outline.push([0.0, -foot]);
        // No point twice: where a part is as thick as a riser is high, and at the foot.
        let same =
            |a: &[f64; 2], b: &[f64; 2]| (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6;
        outline.dedup_by(|a, b| same(a, b));
        if outline.last().is_some_and(|p| same(p, &[0.0, 0.0])) {
            outline.pop();
        }
        // The profile lies in the plane of `run` and up: local X along `run`, local Z
        // = `run` x up, so local Y = Z x X is up. The sweep along local Z covers the
        // width; when `toward` points the other way it starts `width` further on.
        let z = cross3(run, UP);
        let origin = if dot3(z, toward) > 0.0 {
            start
        } else {
            [
                start[0] + toward[0] * width,
                start[1] + toward[1] * width,
                start[2] + toward[2] * width,
            ]
        };
        let pos = self.axis(origin, Some(z), Some(run));
        let profile = self.outline(&outline, &[]);
        self.extrude(profile, width, Some(pos))
    }
}
