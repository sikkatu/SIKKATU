// SPDX-License-Identifier: AGPL-3.0-or-later
//! S-IFC probe: a synthetic two-storey house on a piled raft with about 5000
//! reinforcing bars, written to IFC4 through `openbim-ifc` 0.42.0 and
//! `ifc-occurrence` 0.4.0, then read back and counted.
//!
//! * Spatial structure, geometry, types, materials, properties and
//!   relationships are written with the schema-checked `EntityBuilder`
//!   (attributes by name, checked against IFC4 ADD2 TC1).
//! * Building elements and bars are written with `ifc_occurrence::create`,
//!   which also checks `PredefinedType` and the occurrence/type pairing.
//! * Every `GlobalId` is `name_based_guid` over a stable key, so writing the
//!   same variant twice gives the same bytes, and an element keeps its
//!   `GlobalId` across the `rebar` variants.
//! * Lengths are integer millimetres and every direction is axis-aligned or a
//!   3-4-5 roof slope: no trigonometry, the same file on every machine.

use std::collections::{BTreeMap, BTreeSet};

use ifc::schema::Schema;
use ifc::{Codec, EntityBuilder, EntityId, Model, StepCodec, Transaction, Value};
use ifc_occurrence::table::{self, Occurrence};
use ifc_occurrence::{create, OccurrenceDraft};

/// How many bars the file carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rebar {
    /// Every bar.
    Full,
    /// Main bars only, no ligatures.
    Main,
    /// No bars, no bar types, no steel.
    None,
}

/// How a bar carries its body.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Body {
    /// Its own `IfcSweptDiskSolid` along its own polyline.
    Swept,
    /// One body per bar position in the type (`IfcRepresentationMap`),
    /// an `IfcMappedItem` at the bar.
    Mapped,
}

impl Rebar {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "full" => Some(Self::Full),
            "main" => Some(Self::Main),
            "none" => Some(Self::None),
            _ => None,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Main => "main",
            Self::None => "none",
        }
    }
}

impl Body {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "swept" => Some(Self::Swept),
            "mapped" => Some(Self::Mapped),
            _ => None,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Swept => "swept",
            Self::Mapped => "mapped",
        }
    }
}

/// The five files the probe writes: both bodies for `full` and `main`, one
/// file for `none` (no bars, so the body does not matter).
pub const VARIANTS: [(Rebar, Body); 5] = [
    (Rebar::Full, Body::Swept),
    (Rebar::Full, Body::Mapped),
    (Rebar::Main, Body::Swept),
    (Rebar::Main, Body::Mapped),
    (Rebar::None, Body::Swept),
];

/// File name of one variant.
pub fn file_name(rebar: Rebar, body: Body) -> String {
    match rebar {
        Rebar::None => "house-none.ifc".to_string(),
        _ => format!("house-{}-{}.ifc", rebar.name(), body.name()),
    }
}

/// Classes the house must contain in every variant (`REBAR_CLASSES` are added
/// when `rebar` is not `none`).
pub const REQUIRED_CLASSES: [&str; 31] = [
    "IFCPROJECT",
    "IFCSITE",
    "IFCBUILDING",
    "IFCBUILDINGSTOREY",
    "IFCSPACE",
    "IFCWALL",
    "IFCOPENINGELEMENT",
    "IFCDOOR",
    "IFCWINDOW",
    "IFCRELVOIDSELEMENT",
    "IFCRELFILLSELEMENT",
    "IFCSLAB",
    "IFCCOLUMN",
    "IFCBEAM",
    "IFCFOOTING",
    "IFCPILE",
    "IFCROOF",
    "IFCSTAIR",
    "IFCMATERIAL",
    "IFCRELASSOCIATESMATERIAL",
    "IFCRELAGGREGATES",
    "IFCRELCONTAINEDINSPATIALSTRUCTURE",
    "IFCRELDEFINESBYPROPERTIES",
    "IFCPROPERTYSET",
    "IFCEXTRUDEDAREASOLID",
    "IFCRECTANGLEPROFILEDEF",
    "IFCARBITRARYCLOSEDPROFILEDEF",
    "IFCSIUNIT",
    "IFCGEOMETRICREPRESENTATIONSUBCONTEXT",
    "IFCLOCALPLACEMENT",
    "IFCSHAPEREPRESENTATION",
];

/// Extra classes when the file carries bars.
pub const REBAR_CLASSES: [&str; 4] = [
    "IFCREINFORCINGBAR",
    "IFCREINFORCINGBARTYPE",
    "IFCRELDEFINESBYTYPE",
    "IFCSWEPTDISKSOLID",
];

/// The IFC4 ADD2 TC1 schema the probe writes against.
pub fn schema() -> &'static Schema {
    ifc::schema::ifc4()
}

/// A written house and what went into it.
pub struct House {
    pub model: Model,
    /// Number of `IfcReinforcingBar`.
    pub bars: usize,
    /// Number of `IfcReinforcingBarType` (bar positions).
    pub bar_types: usize,
}

/// Build the house for one variant.
pub fn build(rebar: Rebar, body: Body) -> House {
    let mut w = Writer::new(rebar, body);
    w.house();
    House {
        bars: w.bars,
        bar_types: w.types.len(),
        model: w.m,
    }
}

/// Serialize to STEP (ISO 10303-21).
pub fn write(model: &Model) -> Vec<u8> {
    let mut out = Vec::new();
    StepCodec
        .write(model, &mut out)
        .expect("writing STEP to memory");
    out
}

/// Parse STEP bytes back into a model.
pub fn read(bytes: &[u8]) -> Result<Model, String> {
    ifc::from_step_bytes(bytes).map_err(|e| e.to_string())
}

/// What a model holds: entities per class and the set of `GlobalId`s.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Census {
    /// Entity count per upper-case class name (all entities).
    pub classes: BTreeMap<String, usize>,
    /// Products (`IfcProduct` subtypes) per class.
    pub products: BTreeMap<String, usize>,
    /// `GlobalId` of every `IfcRoot`.
    pub guids: BTreeSet<String>,
    /// Number of `IfcRoot` entities (equals `guids.len()` when all are unique).
    pub roots: usize,
}

/// Count a model.
pub fn census(model: &Model) -> Census {
    let s = schema();
    let mut classes: BTreeMap<String, usize> = BTreeMap::new();
    let mut products: BTreeMap<String, usize> = BTreeMap::new();
    let mut guids = BTreeSet::new();
    let mut roots = 0;
    for (_, e) in model.iter() {
        let name = e.type_name.to_ascii_uppercase();
        *classes.entry(name.clone()).or_default() += 1;
        if s.is_a(&name, "IFCPRODUCT") {
            *products.entry(name.clone()).or_default() += 1;
        }
        if s.is_a(&name, "IFCROOT") {
            roots += 1;
            if let Some(g) = e.text(0) {
                guids.insert(g.to_string());
            }
        }
    }
    Census {
        classes,
        products,
        guids,
        roots,
    }
}

// ------------------------------------------------------------------ values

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
fn mm(x: i64) -> Value {
    Value::Real(x as f64)
}
fn refs(ids: &[EntityId]) -> Value {
    Value::List(ids.iter().map(|&i| Value::Ref(i)).collect())
}
fn boolean(b: bool) -> Value {
    Value::Typed {
        type_name: "IFCBOOLEAN".into(),
        value: Box::new(Value::Bool(b)),
    }
}

/// `GlobalId` from a stable key.
fn gid(parts: &[&str]) -> String {
    let mut all = vec!["sikkatu-s-ifc"];
    all.extend_from_slice(parts);
    ifc::name_based_guid(&all).as_str().to_string()
}

// ---------------------------------------------------------- orientation

/// Local axes of a placement as integer vectors (local X, Y, Z in parent
/// coordinates). Only the bars need the transform, and theirs are unit
/// axis vectors, so it stays exact.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Orient {
    x: [i64; 3],
    y: [i64; 3],
    z: [i64; 3],
}

const ID: Orient = Orient {
    x: [1, 0, 0],
    y: [0, 1, 0],
    z: [0, 0, 1],
};
/// Local X along global Y (walls, beams and bars running along Y).
const ALONG_Y: Orient = Orient {
    x: [0, 1, 0],
    y: [-1, 0, 0],
    z: [0, 0, 1],
};
/// Local X up (vertical bars of columns and piles).
const VERTICAL: Orient = Orient {
    x: [0, 0, 1],
    y: [0, 1, 0],
    z: [-1, 0, 0],
};
/// Local X along host Y, local Y up: a ligature loop across a beam.
const LOOP_YZ: Orient = Orient {
    x: [0, 1, 0],
    y: [0, 0, 1],
    z: [1, 0, 0],
};
/// Local X along X, local Y up: the stair side profile, extruded along -Y.
const STAIR: Orient = Orient {
    x: [1, 0, 0],
    y: [0, 0, 1],
    z: [0, -1, 0],
};
/// Roof plane rising to the ridge from y = 0 at slope 3:4.
const ROOF_SOUTH: Orient = Orient {
    x: [1, 0, 0],
    y: [0, 4, 3],
    z: [0, -3, 4],
};
/// Roof plane rising to the ridge from y = 10000, local X along -X.
const ROOF_NORTH: Orient = Orient {
    x: [-1, 0, 0],
    y: [0, -4, 3],
    z: [0, 3, 4],
};

fn apply(o: Orient, p: [i64; 3]) -> [i64; 3] {
    [
        o.x[0] * p[0] + o.y[0] * p[1] + o.z[0] * p[2],
        o.x[1] * p[0] + o.y[1] * p[1] + o.z[1] * p[2],
        o.x[2] * p[0] + o.y[2] * p[1] + o.z[2] * p[2],
    ]
}

fn add3(a: [i64; 3], b: [i64; 3]) -> [i64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

// --------------------------------------------------------------- bar types

#[derive(Clone, Copy, Debug)]
enum Shape {
    /// Straight bar of this length along local X.
    Straight(i64),
    /// Closed rectangular ligature `w` by `h` (axis to axis) in local XY.
    Loop(i64, i64),
}

/// One position of the bar schedule: one `IfcReinforcingBarType`.
#[derive(Clone, Copy, Debug)]
struct Pos {
    code: &'static str,
    diameter: i64,
    shape: Shape,
    ligature: bool,
}

impl Pos {
    fn points(&self) -> Vec<[i64; 3]> {
        match self.shape {
            Shape::Straight(l) => vec![[0, 0, 0], [l, 0, 0]],
            Shape::Loop(w, h) => vec![[0, 0, 0], [w, 0, 0], [w, h, 0], [0, h, 0], [0, 0, 0]],
        }
    }
    fn length(&self) -> i64 {
        match self.shape {
            Shape::Straight(l) => l,
            Shape::Loop(w, h) => 2 * (w + h),
        }
    }
}

const RAFT_X: Pos = Pos {
    code: "P01",
    diameter: 12,
    shape: Shape::Straight(12500),
    ligature: false,
};
const RAFT_Y: Pos = Pos {
    code: "P02",
    diameter: 12,
    shape: Shape::Straight(10500),
    ligature: false,
};
const SLAB_X: Pos = Pos {
    code: "P03",
    diameter: 10,
    shape: Shape::Straight(12100),
    ligature: false,
};
const SLAB_Y: Pos = Pos {
    code: "P04",
    diameter: 10,
    shape: Shape::Straight(10100),
    ligature: false,
};
const BEAM_4: Pos = Pos {
    code: "P05",
    diameter: 16,
    shape: Shape::Straight(3940),
    ligature: false,
};
const BEAM_5: Pos = Pos {
    code: "P06",
    diameter: 16,
    shape: Shape::Straight(4940),
    ligature: false,
};
const BEAM_LIG: Pos = Pos {
    code: "P07",
    diameter: 8,
    shape: Shape::Loop(232, 432),
    ligature: true,
};
const GRADE_LIG: Pos = Pos {
    code: "P08",
    diameter: 8,
    shape: Shape::Loop(232, 532),
    ligature: true,
};
const COL_MAIN: Pos = Pos {
    code: "P09",
    diameter: 16,
    shape: Shape::Straight(2940),
    ligature: false,
};
const COL_LIG: Pos = Pos {
    code: "P10",
    diameter: 8,
    shape: Shape::Loop(232, 232),
    ligature: true,
};
const PILE_MAIN: Pos = Pos {
    code: "P11",
    diameter: 16,
    shape: Shape::Straight(5900),
    ligature: false,
};
const PILE_LIG: Pos = Pos {
    code: "P12",
    diameter: 6,
    shape: Shape::Loop(232, 232),
    ligature: true,
};
const CAP_BAR: Pos = Pos {
    code: "P13",
    diameter: 12,
    shape: Shape::Straight(1050),
    ligature: false,
};

/// A bar type and the bars typed by it.
struct TypeEntry {
    id: EntityId,
    map: Option<EntityId>,
    bars: Vec<EntityId>,
}

// ------------------------------------------------------------------ writer

/// House geometry (millimetres).
const GRID_X: [i64; 4] = [0, 4000, 8000, 12000];
const GRID_Y: [i64; 3] = [0, 5000, 10000];
const STOREY_H: i64 = 3000;
const CAP_AT: [i64; 2] = [14500, 5000];

struct Writer {
    m: Model,
    s: &'static Schema,
    rebar: Rebar,
    body: Body,
    dirs: BTreeMap<[i64; 3], EntityId>,
    origin: EntityId,
    ident: EntityId,
    up: EntityId,
    ctx: EntityId,
    identity_op: Option<EntityId>,
    types: BTreeMap<&'static str, TypeEntry>,
    bars: usize,
    concrete: Vec<EntityId>,
}

impl Writer {
    fn new(rebar: Rebar, body: Body) -> Self {
        let mut m = Model::new();
        let h = m.header_mut();
        h.description = vec!["ViewDefinition [ReferenceView_V1.2]".into()];
        h.implementation_level = "2;1".into();
        h.name = file_name(rebar, body);
        // Fixed: the same variant must give the same bytes on every run.
        h.time_stamp = "2026-01-01T00:00:00".into();
        h.author = vec![String::new()];
        h.organization = vec![String::new()];
        h.preprocessor_version = "openbim-ifc 0.42.0".into();
        h.originating_system = "Sikkatu S-IFC probe".into();
        h.authorization = String::new();
        h.schema = vec!["IFC4".into()];
        let mut w = Writer {
            m,
            s: schema(),
            rebar,
            body,
            dirs: BTreeMap::new(),
            origin: EntityId(0),
            ident: EntityId(0),
            up: EntityId(0),
            ctx: EntityId(0),
            identity_op: None,
            types: BTreeMap::new(),
            bars: 0,
            concrete: Vec::new(),
        };
        w.origin = w.point([0, 0, 0]);
        w.ident = w.ent("IfcAxis2Placement3D", vec![("Location", r(w.origin))]);
        w.up = w.dir([0, 0, 1]);
        w
    }

    /// One schema-checked entity. A failure is a bug in this probe, so it panics
    /// with the library's own message.
    fn ent(&mut self, entity: &str, attrs: Vec<(&str, Value)>) -> EntityId {
        let mut b = EntityBuilder::new(self.s, entity);
        for (k, v) in attrs {
            b = b.set(k, v);
        }
        match b.insert(&mut self.m) {
            Ok(id) => id,
            Err(e) => panic!("{entity}: {e}"),
        }
    }

    /// One typed occurrence through `ifc-occurrence`.
    #[allow(clippy::too_many_arguments)]
    fn occ(
        &mut self,
        kind: Occurrence,
        key: &[&str],
        predefined: &str,
        name: &str,
        placement: EntityId,
        shape: Option<EntityId>,
        typed_by: Option<EntityId>,
    ) -> EntityId {
        let guid = gid(key);
        let mut draft = OccurrenceDraft::new().name(name).placement(placement);
        if let Some(s) = shape {
            draft = draft.representation(s);
        }
        let mut tx = Transaction::new(&self.m);
        let id = match create(
            &mut tx,
            &self.m,
            kind,
            &guid,
            Some(predefined),
            typed_by,
            draft,
        ) {
            Ok(id) => id,
            Err(e) => panic!("{}: {e}", kind.type_name),
        };
        if let Err(c) = tx.commit(&mut self.m) {
            panic!("{}: {} commit conflicts", kind.type_name, c.len());
        }
        id
    }

    // ------------------------------------------------------- geometry

    fn point(&mut self, p: [i64; 3]) -> EntityId {
        let c = Value::List(p.iter().map(|&x| mm(x)).collect());
        self.ent("IfcCartesianPoint", vec![("Coordinates", c)])
    }

    fn point2(&mut self, x: i64, y: i64) -> EntityId {
        self.ent(
            "IfcCartesianPoint",
            vec![("Coordinates", Value::List(vec![mm(x), mm(y)]))],
        )
    }

    fn dir(&mut self, d: [i64; 3]) -> EntityId {
        if let Some(&id) = self.dirs.get(&d) {
            return id;
        }
        let ratios = Value::List(d.iter().map(|&x| f(x as f64)).collect());
        let id = self.ent("IfcDirection", vec![("DirectionRatios", ratios)]);
        self.dirs.insert(d, id);
        id
    }

    fn axis(&mut self, at: [i64; 3], o: Orient) -> EntityId {
        if at == [0, 0, 0] && o == ID {
            return self.ident;
        }
        let loc = if at == [0, 0, 0] {
            self.origin
        } else {
            self.point(at)
        };
        let mut attrs = vec![("Location", r(loc))];
        if o != ID {
            let z = self.dir(o.z);
            let x = self.dir(o.x);
            attrs.push(("Axis", r(z)));
            attrs.push(("RefDirection", r(x)));
        }
        self.ent("IfcAxis2Placement3D", attrs)
    }

    fn place(&mut self, rel: Option<EntityId>, at: [i64; 3], o: Orient) -> EntityId {
        let a = self.axis(at, o);
        let mut attrs = vec![("RelativePlacement", r(a))];
        if let Some(p) = rel {
            attrs.insert(0, ("PlacementRelTo", r(p)));
        }
        self.ent("IfcLocalPlacement", attrs)
    }

    fn shape(&mut self, items: &[EntityId], kind: &str) -> EntityId {
        let rep = self.ent(
            "IfcShapeRepresentation",
            vec![
                ("ContextOfItems", r(self.ctx)),
                ("RepresentationIdentifier", t("Body")),
                ("RepresentationType", t(kind)),
                ("Items", refs(items)),
            ],
        );
        self.ent(
            "IfcProductDefinitionShape",
            vec![("Representations", refs(&[rep]))],
        )
    }

    /// Box body: a `w` by `d` rectangle centred at (`cx`, `cy`) in local XY,
    /// extruded `h` up local Z.
    fn boxed(&mut self, cx: i64, cy: i64, w: i64, d: i64, h: i64) -> EntityId {
        let c = self.point2(cx, cy);
        let pos = self.ent("IfcAxis2Placement2D", vec![("Location", r(c))]);
        let profile = self.ent(
            "IfcRectangleProfileDef",
            vec![
                ("ProfileType", en("AREA")),
                ("Position", r(pos)),
                ("XDim", mm(w)),
                ("YDim", mm(d)),
            ],
        );
        let solid = self.ent(
            "IfcExtrudedAreaSolid",
            vec![
                ("SweptArea", r(profile)),
                ("ExtrudedDirection", r(self.up)),
                ("Depth", mm(h)),
            ],
        );
        self.shape(&[solid], "SweptSolid")
    }

    /// Closed polyline profile in local XY, extruded `h` up local Z.
    fn prism(&mut self, outline: &[[i64; 2]], h: i64) -> EntityId {
        let mut pts: Vec<EntityId> = outline.iter().map(|p| self.point2(p[0], p[1])).collect();
        pts.push(pts[0]);
        let curve = self.ent("IfcPolyline", vec![("Points", refs(&pts))]);
        let profile = self.ent(
            "IfcArbitraryClosedProfileDef",
            vec![("ProfileType", en("AREA")), ("OuterCurve", r(curve))],
        );
        let solid = self.ent(
            "IfcExtrudedAreaSolid",
            vec![
                ("SweptArea", r(profile)),
                ("ExtrudedDirection", r(self.up)),
                ("Depth", mm(h)),
            ],
        );
        self.shape(&[solid], "SweptSolid")
    }

    fn rel_aggregates(&mut self, key: &str, whole: EntityId, parts: &[EntityId]) {
        if parts.is_empty() {
            return;
        }
        self.ent(
            "IfcRelAggregates",
            vec![
                ("GlobalId", t(&gid(&["aggregates", key]))),
                ("RelatingObject", r(whole)),
                ("RelatedObjects", refs(parts)),
            ],
        );
    }

    fn rel_contained(&mut self, key: &str, storey: EntityId, elements: &[EntityId]) {
        self.ent(
            "IfcRelContainedInSpatialStructure",
            vec![
                ("GlobalId", t(&gid(&["contains", key]))),
                ("RelatedElements", refs(elements)),
                ("RelatingStructure", r(storey)),
            ],
        );
    }

    // --------------------------------------------------------- the house

    fn house(&mut self) {
        // Units and the Body context.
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
        let units = self.ent(
            "IfcUnitAssignment",
            vec![("Units", refs(&[length, area, volume, angle]))],
        );
        let model_ctx = self.ent(
            "IfcGeometricRepresentationContext",
            vec![
                ("ContextType", t("Model")),
                ("CoordinateSpaceDimension", Value::Integer(3)),
                ("Precision", f(1e-5)),
                ("WorldCoordinateSystem", r(self.ident)),
            ],
        );
        self.ctx = self.ent(
            "IfcGeometricRepresentationSubContext",
            vec![
                ("ContextIdentifier", t("Body")),
                ("ContextType", t("Model")),
                ("ParentContext", r(model_ctx)),
                ("TargetView", en("MODEL_VIEW")),
            ],
        );
        let project = self.ent(
            "IfcProject",
            vec![
                ("GlobalId", t(&gid(&["project"]))),
                ("Name", t("S-IFC probe house")),
                ("RepresentationContexts", refs(&[model_ctx])),
                ("UnitsInContext", r(units)),
            ],
        );

        // Site, building, three storeys.
        let site_pl = self.place(None, [0, 0, 0], ID);
        let site = self.ent(
            "IfcSite",
            vec![
                ("GlobalId", t(&gid(&["site"]))),
                ("Name", t("Site")),
                ("ObjectPlacement", r(site_pl)),
                ("CompositionType", en("ELEMENT")),
            ],
        );
        let bld_pl = self.place(Some(site_pl), [0, 0, 0], ID);
        let building = self.ent(
            "IfcBuilding",
            vec![
                ("GlobalId", t(&gid(&["building"]))),
                ("Name", t("House")),
                ("ObjectPlacement", r(bld_pl)),
                ("CompositionType", en("ELEMENT")),
            ],
        );
        let mut storeys = Vec::new();
        let mut storey_pl = Vec::new();
        for (key, name, elevation) in [
            ("storey-f", "Foundation", -1000),
            ("storey-1", "Level 1", 0),
            ("storey-2", "Level 2", STOREY_H),
        ] {
            let pl = self.place(Some(bld_pl), [0, 0, elevation], ID);
            let st = self.ent(
                "IfcBuildingStorey",
                vec![
                    ("GlobalId", t(&gid(&[key]))),
                    ("Name", t(name)),
                    ("ObjectPlacement", r(pl)),
                    ("CompositionType", en("ELEMENT")),
                    ("Elevation", mm(elevation)),
                ],
            );
            storeys.push(st);
            storey_pl.push(pl);
        }
        self.rel_aggregates("project", project, &[site]);
        self.rel_aggregates("site", site, &[building]);
        self.rel_aggregates("building", building, &storeys);

        let steel = (self.rebar != Rebar::None).then(|| {
            self.ent(
                "IfcMaterial",
                vec![("Name", t("Steel A500C")), ("Category", t("steel"))],
            )
        });
        let concrete = self.ent(
            "IfcMaterial",
            vec![("Name", t("Concrete B25")), ("Category", t("concrete"))],
        );

        let found = self.foundation(storey_pl[0]);
        self.rel_contained("storey-f", storeys[0], &found);
        let mut walls = Vec::new();
        for level in 1..=2 {
            let (elements, spaces, level_walls) = self.level(level, storey_pl[level]);
            self.rel_contained(&format!("storey-{level}"), storeys[level], &elements);
            self.rel_aggregates(&format!("storey-{level}-spaces"), storeys[level], &spaces);
            walls.extend(level_walls);
        }

        // Pset_WallCommon on the outer walls.
        let props = [("IsExternal", true), ("LoadBearing", true)].map(|(name, value)| {
            self.ent(
                "IfcPropertySingleValue",
                vec![("Name", t(name)), ("NominalValue", boolean(value))],
            )
        });
        let pset = self.ent(
            "IfcPropertySet",
            vec![
                ("GlobalId", t(&gid(&["pset", "Pset_WallCommon"]))),
                ("Name", t("Pset_WallCommon")),
                ("HasProperties", refs(&props)),
            ],
        );
        self.ent(
            "IfcRelDefinesByProperties",
            vec![
                ("GlobalId", t(&gid(&["defines", "Pset_WallCommon"]))),
                ("RelatedObjects", refs(&walls)),
                ("RelatingPropertyDefinition", r(pset)),
            ],
        );

        // Bar types: typed bars and steel.
        let mut type_ids = Vec::new();
        let types = std::mem::take(&mut self.types);
        for (code, entry) in &types {
            type_ids.push(entry.id);
            if !entry.bars.is_empty() {
                self.ent(
                    "IfcRelDefinesByType",
                    vec![
                        ("GlobalId", t(&gid(&["types", code]))),
                        ("RelatedObjects", refs(&entry.bars)),
                        ("RelatingType", r(entry.id)),
                    ],
                );
            }
        }
        self.types = types;
        if let Some(steel) = steel {
            self.ent(
                "IfcRelAssociatesMaterial",
                vec![
                    ("GlobalId", t(&gid(&["material", "steel"]))),
                    ("RelatedObjects", refs(&type_ids)),
                    ("RelatingMaterial", r(steel)),
                ],
            );
        }
        let concrete_elements = std::mem::take(&mut self.concrete);
        self.ent(
            "IfcRelAssociatesMaterial",
            vec![
                ("GlobalId", t(&gid(&["material", "concrete"]))),
                ("RelatedObjects", refs(&concrete_elements)),
                ("RelatingMaterial", r(concrete)),
            ],
        );
    }

    /// Raft, grade beams, piles, a separate pile cap with its pile. Returns
    /// the elements contained in the foundation storey.
    fn foundation(&mut self, storey: EntityId) -> Vec<EntityId> {
        let mut out = Vec::new();
        // Raft 12600 x 10600 x 400, top at the storey's z = 1000 (global 0).
        let pl = self.place(Some(storey), [0, 0, 600], ID);
        let body = self.boxed(6000, 5000, 12600, 10600, 400);
        let raft = self.occ(
            table::IFCFOOTING,
            &["raft"],
            "PILE_CAP",
            "Raft",
            pl,
            Some(body),
            None,
        );
        self.concrete.push(raft);
        out.push(raft);
        let mut bars = Vec::new();
        for (layer, (zx, zy)) in [(56, 68), (344, 332)].into_iter().enumerate() {
            for (i, y) in (-250..=10250).step_by(100).enumerate() {
                bars.push(self.bar(
                    "raft",
                    pl,
                    RAFT_X,
                    &format!("x{layer}-{i}"),
                    [-250, y, zx],
                    ID,
                ));
            }
            for (i, x) in (-250..=12250).step_by(100).enumerate() {
                bars.push(self.bar(
                    "raft",
                    pl,
                    RAFT_Y,
                    &format!("y{layer}-{i}"),
                    [x, -250, zy],
                    ALONG_Y,
                ));
            }
        }
        self.host_bars("raft", raft, &bars);

        // Grade beams on the grid lines, 300 x 600, under the raft.
        out.extend(self.beams("grade", storey, 0, 600, true));

        // Piles under the grid points and under the separate cap.
        let mut pile_at: Vec<(String, [i64; 2])> = Vec::new();
        for &x in &GRID_X {
            for &y in &GRID_Y {
                pile_at.push((format!("pile-{x}-{y}"), [x, y]));
            }
        }
        pile_at.push(("pile-cap".to_string(), CAP_AT));
        for (key, [x, y]) in pile_at {
            let pl = self.place(Some(storey), [x, y, -6000], ID);
            let body = self.boxed(0, 0, 300, 300, 6000);
            let pile = self.occ(
                table::IFCPILE,
                &[&key],
                "DRIVEN",
                "Pile",
                pl,
                Some(body),
                None,
            );
            self.concrete.push(pile);
            out.push(pile);
            let bars = self.column_cage(&key, pl, PILE_MAIN, PILE_LIG, 6000, 150);
            self.host_bars(&key, pile, &bars);
        }

        // Separate pile cap 1200 x 1200 x 600.
        let pl = self.place(Some(storey), [CAP_AT[0], CAP_AT[1], 0], ID);
        let body = self.boxed(0, 0, 1200, 1200, 600);
        let cap = self.occ(
            table::IFCFOOTING,
            &["cap"],
            "PILE_CAP",
            "Pile cap",
            pl,
            Some(body),
            None,
        );
        self.concrete.push(cap);
        out.push(cap);
        let mut bars = Vec::new();
        for (layer, (zx, zy)) in [(56, 68), (544, 532)].into_iter().enumerate() {
            for (i, v) in (-525..=525).step_by(150).enumerate() {
                bars.push(self.bar(
                    "cap",
                    pl,
                    CAP_BAR,
                    &format!("x{layer}-{i}"),
                    [-525, v, zx],
                    ID,
                ));
                bars.push(self.bar(
                    "cap",
                    pl,
                    CAP_BAR,
                    &format!("y{layer}-{i}"),
                    [v, -525, zy],
                    ALONG_Y,
                ));
            }
        }
        self.host_bars("cap", cap, &bars);
        out
    }

    /// One above-ground level: columns, beams, walls with door and window
    /// (level 1), floor slab (level 2), stair (level 1), roof and top slab
    /// (level 2), one space. Returns (contained elements, spaces, walls).
    fn level(
        &mut self,
        level: usize,
        storey: EntityId,
    ) -> (Vec<EntityId>, Vec<EntityId>, Vec<EntityId>) {
        let mut out = Vec::new();
        let lv = format!("l{level}");

        // Columns 300 x 300 on the grid.
        for &x in &GRID_X {
            for &y in &GRID_Y {
                let key = format!("column-{lv}-{x}-{y}");
                let pl = self.place(Some(storey), [x, y, 0], ID);
                let body = self.boxed(0, 0, 300, 300, STOREY_H);
                let col = self.occ(
                    table::IFCCOLUMN,
                    &[&key],
                    "COLUMN",
                    "Column",
                    pl,
                    Some(body),
                    None,
                );
                self.concrete.push(col);
                out.push(col);
                let bars = self.column_cage(&key, pl, COL_MAIN, COL_LIG, STOREY_H, 100);
                self.host_bars(&key, col, &bars);
            }
        }

        // Beams 300 x 500 under the slab above.
        out.extend(self.beams(&lv, storey, STOREY_H - 500, 500, false));

        // Outer walls, 200 thick, between the columns' faces.
        let mut walls = Vec::new();
        let wall_runs: [(&str, [i64; 3], Orient, i64); 4] = [
            ("south", [0, 0, 0], ID, 12000),
            ("north", [0, 10000, 0], ID, 12000),
            ("west", [0, 0, 0], ALONG_Y, 10000),
            ("east", [12000, 0, 0], ALONG_Y, 10000),
        ];
        for (side, at, o, len) in wall_runs {
            let key = format!("wall-{lv}-{side}");
            let pl = self.place(Some(storey), at, o);
            let body = self.boxed(len / 2, 0, len, 200, STOREY_H - 500);
            let wall = self.occ(
                table::IFCWALL,
                &[&key],
                "SOLIDWALL",
                "Outer wall",
                pl,
                Some(body),
                None,
            );
            self.concrete.push(wall);
            out.push(wall);
            walls.push(wall);
            if level == 1 && side == "south" {
                out.extend(self.door_and_window(wall, pl));
            }
        }

        // Floor slab of level 2: 200 thick, top at the storey's z = 0.
        if level == 2 {
            out.push(self.slab("slab-floor-2", storey, -200));
            out.push(self.slab("slab-top-2", storey, STOREY_H - 200));
            out.push(self.roof(storey));
        } else {
            out.push(self.stair(storey));
        }

        // One internal space inside the outer walls.
        let pl = self.place(Some(storey), [0, 0, 0], ID);
        let body = self.boxed(6000, 5000, 11600, 9600, STOREY_H - 500);
        let guid = gid(&["space", &lv]);
        let space = self.ent(
            "IfcSpace",
            vec![
                ("GlobalId", t(&guid)),
                ("Name", t(&format!("Room {level}"))),
                ("ObjectPlacement", r(pl)),
                ("Representation", r(body)),
                ("CompositionType", en("ELEMENT")),
                ("PredefinedType", en("INTERNAL")),
            ],
        );
        (out, vec![space], walls)
    }

    /// Opening with a door and opening with a window in the wall at `wall_pl`.
    fn door_and_window(&mut self, wall: EntityId, wall_pl: EntityId) -> Vec<EntityId> {
        let mut fills = Vec::new();
        for (what, x, sill, w, h) in [
            ("door", 2000, 0, 1000, 2100),
            ("window", 6000, 900, 1500, 1200),
        ] {
            let pl = self.place(Some(wall_pl), [x, 0, sill], ID);
            let body = self.boxed(w / 2, 0, w, 400, h);
            let opening = self.occ(
                table::IFCOPENINGELEMENT,
                &["opening", what],
                "OPENING",
                "Opening",
                pl,
                Some(body),
                None,
            );
            self.ent(
                "IfcRelVoidsElement",
                vec![
                    ("GlobalId", t(&gid(&["voids", what]))),
                    ("RelatingBuildingElement", r(wall)),
                    ("RelatedOpeningElement", r(opening)),
                ],
            );
            let fill_pl = self.place(Some(pl), [0, 0, 0], ID);
            let fill_body = self.boxed(w / 2, 0, w, 60, h);
            let element = if what == "door" {
                self.occ(
                    table::IFCDOOR,
                    &[what],
                    "DOOR",
                    "Door",
                    fill_pl,
                    Some(fill_body),
                    None,
                )
            } else {
                self.occ(
                    table::IFCWINDOW,
                    &[what],
                    "WINDOW",
                    "Window",
                    fill_pl,
                    Some(fill_body),
                    None,
                )
            };
            self.ent(
                "IfcRelFillsElement",
                vec![
                    ("GlobalId", t(&gid(&["fills", what]))),
                    ("RelatingOpeningElement", r(opening)),
                    ("RelatedBuildingElement", r(element)),
                ],
            );
            fills.push(element);
        }
        fills
    }

    /// Floor slab 12200 x 10200 x 200 at `z` with two layers of bars each way.
    fn slab(&mut self, key: &str, storey: EntityId, z: i64) -> EntityId {
        let pl = self.place(Some(storey), [0, 0, z], ID);
        let body = self.boxed(6000, 5000, 12200, 10200, 200);
        let slab = self.occ(
            table::IFCSLAB,
            &[key],
            "FLOOR",
            "Floor slab",
            pl,
            Some(body),
            None,
        );
        self.concrete.push(slab);
        let mut bars = Vec::new();
        for (layer, (zx, zy)) in [(30, 40), (170, 160)].into_iter().enumerate() {
            for (i, y) in (-50..=10050).step_by(100).enumerate() {
                bars.push(self.bar(key, pl, SLAB_X, &format!("x{layer}-{i}"), [-50, y, zx], ID));
            }
            for (i, x) in (-50..=12050).step_by(100).enumerate() {
                bars.push(self.bar(
                    key,
                    pl,
                    SLAB_Y,
                    &format!("y{layer}-{i}"),
                    [x, -50, zy],
                    ALONG_Y,
                ));
            }
        }
        self.host_bars(key, slab, &bars);
        slab
    }

    /// Gable roof: `IfcRoof` with two sloped `IfcSlab` (ROOF), slope 3:4.
    fn roof(&mut self, storey: EntityId) -> EntityId {
        let pl = self.place(Some(storey), [0, 0, STOREY_H], ID);
        let roof = self.occ(
            table::IFCROOF,
            &["roof"],
            "GABLE_ROOF",
            "Roof",
            pl,
            None,
            None,
        );
        let mut parts = Vec::new();
        for (side, at, o) in [
            ("south", [0, 0, 0], ROOF_SOUTH),
            ("north", [12000, 10000, 0], ROOF_NORTH),
        ] {
            let spl = self.place(Some(pl), at, o);
            // 6250 = the slope length over a 5000 half-span at 3:4.
            let body = self.boxed(6000, 3125, 12000, 6250, 200);
            let slab = self.occ(
                table::IFCSLAB,
                &["roof-slab", side],
                "ROOF",
                "Roof slab",
                spl,
                Some(body),
                None,
            );
            self.concrete.push(slab);
            parts.push(slab);
        }
        self.rel_aggregates("roof", roof, &parts);
        roof
    }

    /// Straight stair, 15 risers of 200 and treads of 280, 1000 wide.
    fn stair(&mut self, storey: EntityId) -> EntityId {
        let pl = self.place(Some(storey), [1000, 9000, 0], STAIR);
        let mut outline = vec![[0, 0]];
        for k in 0..15 {
            outline.push([k * 280, (k + 1) * 200]);
            outline.push([(k + 1) * 280, (k + 1) * 200]);
        }
        outline.push([15 * 280, 15 * 200 - 200]);
        outline.push([200, 0]);
        let body = self.prism(&outline, 1000);
        let stair = self.occ(
            table::IFCSTAIR,
            &["stair"],
            "STRAIGHT_RUN_STAIR",
            "Stair",
            pl,
            Some(body),
            None,
        );
        self.concrete.push(stair);
        stair
    }

    /// Beams on every grid span at `z`, 300 wide and `depth` deep, with main
    /// bars and ligatures. `footing` writes them as `IfcFooting` FOOTING_BEAM.
    fn beams(
        &mut self,
        lv: &str,
        storey: EntityId,
        z: i64,
        depth: i64,
        footing: bool,
    ) -> Vec<EntityId> {
        let mut spans: Vec<([i64; 3], Orient, i64)> = Vec::new();
        for &y in &GRID_Y {
            for w in GRID_X.windows(2) {
                spans.push(([w[0], y, z], ID, w[1] - w[0]));
            }
        }
        for &x in &GRID_X {
            for w in GRID_Y.windows(2) {
                spans.push(([x, w[0], z], ALONG_Y, w[1] - w[0]));
            }
        }
        let mut out = Vec::new();
        for (at, o, len) in spans {
            let key = format!("beam-{lv}-{}-{}", at[0], at[1]) + if o == ID { "-x" } else { "-y" };
            let pl = self.place(Some(storey), at, o);
            let body = self.boxed(len / 2, 0, len, 300, depth);
            let beam = if footing {
                self.occ(
                    table::IFCFOOTING,
                    &[&key],
                    "FOOTING_BEAM",
                    "Grade beam",
                    pl,
                    Some(body),
                    None,
                )
            } else {
                self.occ(
                    table::IFCBEAM,
                    &[&key],
                    "BEAM",
                    "Beam",
                    pl,
                    Some(body),
                    None,
                )
            };
            self.concrete.push(beam);
            out.push(beam);
            let main = if len == 4000 { BEAM_4 } else { BEAM_5 };
            let lig = if footing { GRADE_LIG } else { BEAM_LIG };
            let mut bars = Vec::new();
            let (lo, hi) = (46, depth - 46);
            for (i, (y, zz)) in [(-104, lo), (104, lo), (-104, hi), (104, hi)]
                .into_iter()
                .enumerate()
            {
                bars.push(self.bar(&key, pl, main, &format!("m{i}"), [30, y, zz], ID));
            }
            for (i, x) in (50..=len - 50).step_by(100).enumerate() {
                bars.push(self.bar(&key, pl, lig, &format!("l{i}"), [x, -116, 34], LOOP_YZ));
            }
            self.host_bars(&key, beam, &bars);
        }
        out
    }

    /// Four corner bars and ligatures every `step` of a 300 x 300 column or pile.
    fn column_cage(
        &mut self,
        key: &str,
        pl: EntityId,
        main: Pos,
        lig: Pos,
        height: i64,
        step: usize,
    ) -> Vec<Option<EntityId>> {
        let mut bars = Vec::new();
        for (i, (x, y)) in [(-104, -104), (104, -104), (104, 104), (-104, 104)]
            .into_iter()
            .enumerate()
        {
            bars.push(self.bar(key, pl, main, &format!("m{i}"), [x, y, 30], VERTICAL));
        }
        for (i, z) in (step as i64..=height - step as i64)
            .step_by(step)
            .enumerate()
        {
            bars.push(self.bar(key, pl, lig, &format!("l{i}"), [-116, -116, z], ID));
        }
        bars
    }

    // --------------------------------------------------------------- bars

    /// The type of a position, written once: properties, and in the mapped
    /// variant the body as an `IfcRepresentationMap`.
    fn bar_type(&mut self, pos: Pos) -> EntityId {
        if let Some(e) = self.types.get(pos.code) {
            return e.id;
        }
        let map = (self.body == Body::Mapped).then(|| {
            let solid = self.swept(&pos, [0, 0, 0], ID);
            let rep = self.ent(
                "IfcShapeRepresentation",
                vec![
                    ("ContextOfItems", r(self.ctx)),
                    ("RepresentationIdentifier", t("Body")),
                    ("RepresentationType", t("AdvancedSweptSolid")),
                    ("Items", refs(&[solid])),
                ],
            );
            self.ent(
                "IfcRepresentationMap",
                vec![
                    ("MappingOrigin", r(self.ident)),
                    ("MappedRepresentation", r(rep)),
                ],
            )
        });
        let d = pos.diameter as f64;
        // IfcAreaMeasure is in the project's area unit, square metres.
        let area = std::f64::consts::PI * d * d / 4.0 * 1e-6;
        let mut attrs = vec![
            ("GlobalId", t(&gid(&["bartype", pos.code]))),
            ("Name", t(pos.code)),
            (
                "ElementType",
                t(if pos.ligature {
                    "ligature"
                } else {
                    "straight bar"
                }),
            ),
            (
                "PredefinedType",
                en(if pos.ligature { "LIGATURE" } else { "MAIN" }),
            ),
            ("NominalDiameter", mm(pos.diameter)),
            ("CrossSectionArea", f(area)),
            ("BarLength", mm(pos.length())),
            ("BarSurface", en("TEXTURED")),
        ];
        if let Some(map) = map {
            attrs.push(("RepresentationMaps", refs(&[map])));
        }
        let id = self.ent("IfcReinforcingBarType", attrs);
        self.types.insert(
            pos.code,
            TypeEntry {
                id,
                map,
                bars: Vec::new(),
            },
        );
        id
    }

    /// `IfcSweptDiskSolid` along the position's polyline, moved to `at` and
    /// turned by `o` (host coordinates).
    fn swept(&mut self, pos: &Pos, at: [i64; 3], o: Orient) -> EntityId {
        let pts: Vec<EntityId> = pos
            .points()
            .into_iter()
            .map(|p| add3(at, apply(o, p)))
            .collect::<Vec<_>>()
            .into_iter()
            .map(|p| self.point(p))
            .collect();
        let line = self.ent("IfcPolyline", vec![("Points", refs(&pts))]);
        self.ent(
            "IfcSweptDiskSolid",
            vec![
                ("Directrix", r(line)),
                ("Radius", f(pos.diameter as f64 / 2.0)),
            ],
        )
    }

    /// One bar of position `pos` in the host placed at `host_pl`, starting at
    /// `at` (host coordinates) and turned by `o`. `None` when the variant
    /// leaves the bar out (`none`, or a ligature in `main`).
    fn bar(
        &mut self,
        host: &str,
        host_pl: EntityId,
        pos: Pos,
        n: &str,
        at: [i64; 3],
        o: Orient,
    ) -> Option<EntityId> {
        if self.rebar == Rebar::None || (self.rebar == Rebar::Main && pos.ligature) {
            return None;
        }
        let ty = self.bar_type(pos);
        let (pl, body) = match self.body {
            Body::Swept => {
                let pl = self.place(Some(host_pl), [0, 0, 0], ID);
                let solid = self.swept(&pos, at, o);
                (pl, self.shape(&[solid], "AdvancedSweptSolid"))
            }
            Body::Mapped => {
                let pl = self.place(Some(host_pl), at, o);
                let map = self.types[pos.code].map.expect("mapped variant has a map");
                let op = match self.identity_op {
                    Some(op) => op,
                    None => {
                        let op = self.ent(
                            "IfcCartesianTransformationOperator3D",
                            vec![("LocalOrigin", r(self.origin))],
                        );
                        self.identity_op = Some(op);
                        op
                    }
                };
                let item = self.ent(
                    "IfcMappedItem",
                    vec![("MappingSource", r(map)), ("MappingTarget", r(op))],
                );
                (pl, self.shape(&[item], "MappedRepresentation"))
            }
        };
        let role = if pos.ligature { "LIGATURE" } else { "MAIN" };
        let bar = self.occ(
            table::IFCREINFORCINGBAR,
            &["bar", host, pos.code, n],
            role,
            pos.code,
            pl,
            Some(body),
            Some(ty),
        );
        self.types
            .get_mut(pos.code)
            .expect("type written")
            .bars
            .push(bar);
        self.bars += 1;
        Some(bar)
    }

    /// Bars of one host: `IfcRelAggregates` host -> bars.
    fn host_bars(&mut self, key: &str, host: EntityId, bars: &[Option<EntityId>]) {
        let bars: Vec<EntityId> = bars.iter().flatten().copied().collect();
        self.rel_aggregates(&format!("rebar-{key}"), host, &bars);
    }
}
