// SPDX-License-Identifier: AGPL-3.0-or-later
//! The one table "element of the model -> IFC4 class, predefined type and common
//! property set" (HarnessBIM `ir/ifc_mapping.py` 38-159: the table in one place, not the
//! classes it names). [`planned`] lists every product the file carries with the key of
//! its `GlobalId`; the writer writes exactly these, and the read-back is held against
//! them.
//!
//! `GlobalId` = `name_based_guid(["sikkatu", meta.uuid, key...])`; for an element of the
//! model the key is its `id`, so an element keeps its `GlobalId` through every rebuild
//! on every machine. Parts without an `id` of their own (the void of an opening, the
//! planes of a roof) and the spatial structure get keys of their own words.

use sikkatu_model::facade::{skins, Skin};
use sikkatu_model::rafters::{Made, PartKind};
use sikkatu_model::things::{places, Placed};
use sikkatu_model::walls::LayerOf;
use sikkatu_model::{
    BeamKind, FootingKind, GridAxis, GridDir, Level, LvlId, OpeningKind, OpeningMaterial,
    Operation, Project, RoofKind, RoomKind, SlabKind, StairKind, ThingKind, Wall,
};

use crate::writer::bars::{bar_id, going};
use crate::writer::IfcOptions;

pub const IFCSITE: &str = "IFCSITE";
pub const IFCBUILDING: &str = "IFCBUILDING";
pub const IFCBUILDINGSTOREY: &str = "IFCBUILDINGSTOREY";
pub const IFCGRID: &str = "IFCGRID";
pub const IFCSPACE: &str = "IFCSPACE";
pub const IFCWALL: &str = "IFCWALL";
pub const IFCCOVERING: &str = "IFCCOVERING";
pub const IFCOPENINGELEMENT: &str = "IFCOPENINGELEMENT";
pub const IFCDOOR: &str = "IFCDOOR";
pub const IFCWINDOW: &str = "IFCWINDOW";
pub const IFCSTAIR: &str = "IFCSTAIR";
pub const IFCROOF: &str = "IFCROOF";
pub const IFCSLAB: &str = "IFCSLAB";
pub const IFCCOLUMN: &str = "IFCCOLUMN";
pub const IFCBEAM: &str = "IFCBEAM";
pub const IFCMEMBER: &str = "IFCMEMBER";
pub const IFCFOOTING: &str = "IFCFOOTING";
pub const IFCPILE: &str = "IFCPILE";
pub const IFCREINFORCINGBAR: &str = "IFCREINFORCINGBAR";
pub const IFCTANK: &str = "IFCTANK";
pub const IFCSANITARYTERMINAL: &str = "IFCSANITARYTERMINAL";
pub const IFCFURNITURE: &str = "IFCFURNITURE";
pub const IFCBUILDINGELEMENTPROXY: &str = "IFCBUILDINGELEMENTPROXY";

/// How far the void of an opening reaches out of each face of its wall, so it cuts the
/// wall cleanly.
pub const OPENING_MARGIN_MM: i64 = 10;
/// From this width a sliding door has two leaves sliding apart (`DOUBLE_DOOR_SLIDING`),
/// below it one (`SLIDING_TO_LEFT`).
pub const DOUBLE_SLIDING_MM: i64 = 1500;
/// The widest sash of a hinged window, and the widest sliding window of two sashes.
pub const HINGED_SASH_MM: i64 = 700;
pub const SLIDING_TWO_MM: i64 = 2400;

/// `IfcDoorTypeOperationEnum` of a door that opens by `op`, `width_mm` wide; a hinged
/// leaf has its hinges at the low x of the frame of the door when `hinge_low` (the frame
/// of IFC: x across the width, the leaf opening towards +y). A fixed door is refused by
/// the checks of the model.
pub fn door_operation(op: Operation, width_mm: i64, hinge_low: bool) -> &'static str {
    match op {
        Operation::Hinged | Operation::Fixed if hinge_low => "SINGLE_SWING_LEFT",
        Operation::Hinged | Operation::Fixed => "SINGLE_SWING_RIGHT",
        Operation::Sliding | Operation::LiftSlide if width_mm >= DOUBLE_SLIDING_MM => {
            "DOUBLE_DOOR_SLIDING"
        }
        Operation::Sliding | Operation::LiftSlide => "SLIDING_TO_LEFT",
    }
}

/// The panels of a door of `operation` (`IfcDoorPanelProperties`): position, the way
/// the panel moves, its share of the width (none for the whole width).
pub fn door_panels(operation: &str) -> Vec<(&'static str, &'static str, Option<f64>)> {
    match operation {
        "DOUBLE_DOOR_SLIDING" => vec![
            ("LEFT", "SLIDING", Some(0.5)),
            ("RIGHT", "SLIDING", Some(0.5)),
        ],
        "SLIDING_TO_LEFT" | "SLIDING_TO_RIGHT" => vec![("MIDDLE", "SLIDING", None)],
        _ => vec![("MIDDLE", "SWINGING", None)],
    }
}

/// `IfcWindowTypePartitioningEnum` of a window that opens by `op`, `width_mm` wide, and
/// the user-defined partitioning when the enumeration has none: a fixed light is one
/// panel; hinged sashes are up to `HINGED_SASH_MM` wide, one to three of them; a
/// sliding window has two sashes up to `SLIDING_TWO_MM`, four above it.
pub fn window_partitioning(op: Operation, width_mm: i64) -> (&'static str, Option<&'static str>) {
    match op {
        Operation::Fixed => ("SINGLE_PANEL", None),
        Operation::Hinged if width_mm <= HINGED_SASH_MM => ("SINGLE_PANEL", None),
        Operation::Hinged if width_mm <= 2 * HINGED_SASH_MM => ("DOUBLE_PANEL_VERTICAL", None),
        Operation::Hinged => ("TRIPLE_PANEL_VERTICAL", None),
        Operation::Sliding | Operation::LiftSlide if width_mm <= SLIDING_TWO_MM => {
            ("DOUBLE_PANEL_VERTICAL", None)
        }
        Operation::Sliding | Operation::LiftSlide => {
            ("USERDEFINED", Some("QUADRUPLE_PANEL_VERTICAL"))
        }
    }
}

/// The material of a door or window frame in IFC: name and category.
pub fn opening_material(m: OpeningMaterial) -> (&'static str, &'static str) {
    match m {
        OpeningMaterial::Aluminium => ("Aluminium", "aluminium"),
        OpeningMaterial::Pvc => ("PVC", "plastic"),
        OpeningMaterial::Wood => ("Wood", "wood"),
    }
}

/// The `GlobalId` of `key` in the project `uuid`.
pub fn guid(uuid: &str, key: &[&str]) -> String {
    let mut all = vec!["sikkatu", uuid];
    all.extend_from_slice(key);
    ifc::name_based_guid(&all).as_str().to_string()
}

/// One product the file carries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Planned {
    /// The IFC class in upper case, as a STEP file writes it.
    pub class: &'static str,
    pub guid: String,
    /// The id of the model element, written into `SKT_Element`.
    pub id: Option<String>,
}

/// Elements of a list in the order of their id numbers.
pub fn by_number<T>(items: &[T], id: impl Fn(&T) -> &str) -> Vec<&T> {
    let mut v: Vec<&T> = items.iter().collect();
    v.sort_by_key(|x| {
        let s = id(x);
        (
            sikkatu_model::split_id(s).map_or(u64::MAX, |(_, n)| n),
            s.to_string(),
        )
    });
    v
}

/// Every product of the file of `p`, in the order the writer writes them.
pub fn planned(p: &Project) -> Vec<Planned> {
    planned_with(p, &IfcOptions::default())
}

/// The same with what `options` add: the members of the frame of its roof (PR 5.7), the floor on
/// the ground and the bars (PR 5.6).
pub fn planned_with(p: &Project, options: &IfcOptions) -> Vec<Planned> {
    let u = p.meta.uuid.as_str();
    let element = |class, id: &str| Planned {
        class,
        guid: guid(u, &[id]),
        id: Some(id.to_string()),
    };
    let part = |class, key: &[&str]| Planned {
        class,
        guid: guid(u, key),
        id: None,
    };
    let mut out = vec![part(IFCSITE, &["site"]), part(IFCBUILDING, &["building"])];
    for l in by_number(&p.levels, |l| l.id.as_str()) {
        out.push(element(IFCBUILDINGSTOREY, l.id.as_str()));
    }
    for s in by_number(&p.arch.spaces, |s| s.id.as_str()) {
        out.push(element(IFCSPACE, s.id.as_str()));
    }
    for w in by_number(&p.arch.walls, |w| w.id.as_str()) {
        out.push(element(IFCWALL, w.id.as_str()));
    }
    for s in skins(p) {
        if let Some(key) = covering_key(&s) {
            let key: Vec<&str> = key.iter().map(String::as_str).collect();
            out.push(part(IFCCOVERING, &key));
        }
    }
    for o in by_number(&p.arch.openings, |o| o.id.as_str()) {
        out.push(part(IFCOPENINGELEMENT, &[o.id.as_str(), "void"]));
        out.push(element(fill_class(o.kind), o.id.as_str()));
    }
    for s in by_number(&p.arch.stairs, |s| s.id.as_str()) {
        out.push(element(IFCSTAIR, s.id.as_str()));
    }
    for r in by_number(&p.arch.roofs, |r| r.id.as_str()) {
        out.push(element(IFCROOF, r.id.as_str()));
        for i in 1..=r.planes.len() {
            out.push(part(IFCSLAB, &[r.id.as_str(), "plane", &i.to_string()]));
        }
    }
    if let Some(f) = &options.rafters {
        for (what, n) in [("member", f.members.len()), ("brace", f.braces.len())] {
            for i in 1..=n {
                let key = [f.roof.as_str(), what, &i.to_string()];
                out.push(part(IFCMEMBER, &key));
            }
        }
    }
    for s in by_number(&p.structure.slabs, |s| s.id.as_str()) {
        out.push(element(IFCSLAB, s.id.as_str()));
    }
    for c in by_number(&p.structure.columns, |c| c.id.as_str()) {
        out.push(element(IFCCOLUMN, c.id.as_str()));
    }
    for b in by_number(&p.structure.beams, |b| b.id.as_str()) {
        out.push(element(IFCBEAM, b.id.as_str()));
    }
    for f in by_number(&p.structure.footings, |f| f.id.as_str()) {
        out.push(element(footing_class(f.kind), f.id.as_str()));
    }
    for x in by_number(&p.structure.piles, |x| x.id.as_str()) {
        out.push(element(IFCPILE, x.id.as_str()));
    }
    if options.ground_mm > 0 {
        if let Some(f) = sikkatu_model::extent::ground_floor(p, options.ground_mm) {
            let [level, own] = ground_key(&f.level);
            out.push(part(IFCSLAB, &[&level, &own]));
        }
    }
    if let Some(bars) = &options.bars {
        for (s, _) in going(options.rebar, bars) {
            let ids = (0..s.places_mm.len()).map(|i| bar_id(s, i));
            out.extend(ids.map(|id| part(IFCREINFORCINGBAR, &[&id])));
        }
    }
    for x in placed(p) {
        out.push(element(thing_class(x.thing.kind).0, x.thing.id.as_str()));
    }
    for x in crate::mep::parts(p).parts {
        let mut key = x.key();
        out.push(match key[..] {
            [id] => element(x.class, id),
            _ => part(x.class, &key),
        });
        key.push("port");
        for q in &x.ports {
            key.push(&q.name);
            out.push(part(crate::mep::IFCDISTRIBUTIONPORT, &key));
            key.pop();
        }
    }
    for o in by_number(&p.mep.openings, |o| o.id.as_str()) {
        out.push(element(IFCOPENINGELEMENT, o.id.as_str()));
        if o.sleeve.is_some() {
            out.push(part(IFCBUILDINGELEMENTPROXY, &[o.id.as_str(), "sleeve"]));
        }
    }
    let (across, along) = axes(p);
    if !across.is_empty() && !along.is_empty() && !p.levels.is_empty() {
        out.push(part(IFCGRID, &["grid"]));
    }
    out
}

/// The axes of the building in the order they stand: the lines along Y (`x`), then the
/// lines along X (`y`).
pub fn axes(p: &Project) -> (Vec<&GridAxis>, Vec<&GridAxis>) {
    let of = |dir: GridDir| {
        let mut v: Vec<&GridAxis> = p.grid.iter().filter(|a| a.dir == dir).collect();
        v.sort_by_key(|a| (a.pos_mm, a.id.number()));
        v
    };
    (of(GridDir::X), of(GridDir::Y))
}

/// The heavy things of the user that stand somewhere in the plan (PR 4.8), in the order of
/// their ids. What lies over a whole roof has no body of its own.
pub fn placed(p: &Project) -> Vec<Placed<'_>> {
    let all = places(p).into_iter().filter_map(|(_, place)| place.ok());
    let mut all: Vec<Placed> = all.collect();
    all.sort_by_key(|x| x.thing.id.number());
    all
}

/// The class of a heavy thing, its predefined type and, where IFC has no word for it, ours.
pub fn thing_class(kind: ThingKind) -> (&'static str, &'static str, Option<&'static str>) {
    let own = |word| (IFCFURNITURE, "USERDEFINED", Some(word));
    match kind {
        ThingKind::WaterTank => (IFCTANK, "STORAGE", None),
        ThingKind::Pool => (IFCTANK, "BASIN", None),
        ThingKind::HotTub => (IFCSANITARYTERMINAL, "BATH", None),
        ThingKind::Aquarium => own("AQUARIUM"),
        ThingKind::Piano => own("PIANO"),
        ThingKind::GrandPiano => own("GRAND PIANO"),
        ThingKind::BilliardTable => own("BILLIARD TABLE"),
        ThingKind::Safe => own("SAFE"),
        ThingKind::Stove => (IFCBUILDINGELEMENTPROXY, "USERDEFINED", Some("STOVE")),
        ThingKind::SolarPanels | ThingKind::GreenRoof | ThingKind::Other => {
            (IFCBUILDINGELEMENTPROXY, "NOTDEFINED", None)
        }
    }
}

/// `IfcDoor` or `IfcWindow` for an opening.
pub fn fill_class(kind: OpeningKind) -> &'static str {
    match kind {
        OpeningKind::Door => IFCDOOR,
        OpeningKind::Window => IFCWINDOW,
    }
}

/// The wall round a terrace.
pub const PARAPET: &str = "PARAPET";

/// `PARAPET` round a terrace, `SOLIDWALL` for an outer or a load-bearing wall, `PARTITIONING` for
/// the rest. `SHEAR` waits for walls that carry lateral load, which the frame of v1 does not have.
pub fn wall_type(p: &Project, w: &Wall) -> &'static str {
    if sikkatu_model::terrace::parapet_of(p, w).is_some() {
        PARAPET
    } else if w.external || w.load_bearing {
        "SOLIDWALL"
    } else {
        "PARTITIONING"
    }
}

/// The words the `GlobalId` of a layer in front of a wall is made of (PR 4.9): the wall and the
/// place of the layer from the core outwards; none of the air between them.
pub fn covering_key(s: &Skin) -> Option<[String; 3]> {
    s.layer.material.as_ref()?;
    let n = (s.at + 1).to_string();
    Some([s.wall.id.to_string(), "layer".into(), n])
}

/// The words the `GlobalId` of the floor on the ground is made of, and its id in the file: that of
/// its storey with one word more (PR 5.6).
pub fn ground_key(level: &LvlId) -> [String; 2] {
    [level.to_string(), "ground".to_string()]
}

pub fn ground_id(level: &LvlId) -> String {
    ground_key(level).join("/")
}

/// The set of quantities IFC has for the element `id` (PR 5.5): `wal-3`, of a layer in front of it
/// `wal-3/1`, of the floor on the ground `lvl-1/ground`. A stair has none there, and gets one of
/// ours.
pub fn quantity_set(p: &Project, id: &str) -> Option<&'static str> {
    if id.ends_with("/ground") {
        return Some("Qto_SlabBaseQuantities");
    }
    if id.contains('/') {
        return Some("Qto_CoveringBaseQuantities");
    }
    let raft = || {
        let of = p.structure.footings.iter().find(|f| f.id.as_str() == id);
        of.is_some_and(|f| f.kind == FootingKind::Raft)
    };
    let door = || {
        let of = p.arch.openings.iter().find(|o| o.id.as_str() == id);
        of.is_some_and(|o| o.kind == OpeningKind::Door)
    };
    Some(match sikkatu_model::split_id(id)?.0 {
        "lvl" => "Qto_BuildingStoreyBaseQuantities",
        "wal" => "Qto_WallBaseQuantities",
        "opn" if door() => "Qto_DoorBaseQuantities",
        "opn" => "Qto_WindowBaseQuantities",
        "rof" => "Qto_RoofBaseQuantities",
        "slb" => "Qto_SlabBaseQuantities",
        "ftg" if raft() => "Qto_SlabBaseQuantities",
        "ftg" => "Qto_FootingBaseQuantities",
        "col" => "Qto_ColumnBaseQuantities",
        "bem" => "Qto_BeamBaseQuantities",
        "pil" => "Qto_PileBaseQuantities",
        "str" => "SKT_Quantities",
        _ => return None,
    })
}

/// `INSULATION` for insulation, `CLADDING` for a facing.
pub fn covering_type(of: LayerOf) -> &'static str {
    match of {
        LayerOf::Insulation | LayerOf::Air => "INSULATION",
        LayerOf::Facing => "CLADDING",
    }
}

/// `ROOF` for the slab of a flat roof, `BASESLAB` for a floor of the lowest level,
/// `FLOOR` above it.
pub fn slab_type(kind: SlabKind, level: &Level, lowest: &Level) -> &'static str {
    match kind {
        SlabKind::Roof => "ROOF",
        SlabKind::Floor if level.id == lowest.id => "BASESLAB",
        SlabKind::Floor => "FLOOR",
    }
}

pub fn beam_type(kind: BeamKind) -> &'static str {
    match kind {
        BeamKind::Floor | BeamKind::Roof => "BEAM",
        BeamKind::Lintel => "LINTEL",
    }
}

/// The predefined type of a member of the frame of a roof.
pub fn member_type(kind: PartKind) -> &'static str {
    match kind {
        PartKind::Rafter | PartKind::Edge | PartKind::Jack | PartKind::Hip | PartKind::Valley => {
            "RAFTER"
        }
        PartKind::Purlin | PartKind::Ridge | PartKind::Batten | PartKind::Lookout => "PURLIN",
        PartKind::Post => "POST",
        PartKind::Barge | PartKind::Girder => "MEMBER",
        PartKind::Brace => "BRACE",
        PartKind::Plate => "PLATE",
    }
}

/// What a member of steel is made of, by its name in the shops: channels of one size may have
/// walls of another thickness, which the body of the member does not tell. `C100x50x20x2.3`, two
/// of them toe to toe `2 x C100x50x20x2.3`, a strap `40x3`. None of timber: its sides say it all.
pub fn profile(made: &Made) -> Option<String> {
    let own = match made.name.as_deref()? {
        "glued" => return None,
        "flat" | "strap" => format!("{}x{}", made.b_mm, made.h_mm),
        name => name.to_string(),
    };
    Some(match made.n {
        1 => own,
        n => format!("{n} x {own}"),
    })
}

/// The class of a footing: a raft is the floor of the lowest storey on the ground and
/// part of the foundation, which IFC4 writes as `IfcSlab` (`BASESLAB`, "a floor slab
/// against the ground ... also called a mat foundation"; slab foundations are not
/// `IfcFooting`); a cap and a grade beam are `IfcFooting`.
pub fn footing_class(kind: FootingKind) -> &'static str {
    match kind {
        FootingKind::Raft => IFCSLAB,
        FootingKind::PileCap | FootingKind::GradeBeam => IFCFOOTING,
    }
}

/// `BASESLAB` for a raft (an `IfcSlab`), `PILE_CAP` for a separate cap, `FOOTING_BEAM` for
/// a grade beam.
pub fn footing_type(kind: FootingKind) -> &'static str {
    match kind {
        FootingKind::Raft => "BASESLAB",
        FootingKind::PileCap => "PILE_CAP",
        FootingKind::GradeBeam => "FOOTING_BEAM",
    }
}

pub fn roof_type(kind: RoofKind) -> &'static str {
    match kind {
        RoofKind::Gable => "GABLE_ROOF",
        RoofKind::Hip => "HIP_ROOF",
        RoofKind::Shed => "SHED_ROOF",
        RoofKind::Flat => "FLAT_ROOF",
    }
}

pub fn stair_type(kind: StairKind) -> &'static str {
    match kind {
        StairKind::Straight => "STRAIGHT_RUN_STAIR",
        StairKind::UShape => "HALF_TURN_STAIR",
    }
}

/// A terrace and a carport are outside the envelope.
pub fn space_external(kind: RoomKind) -> bool {
    matches!(kind, RoomKind::Terrace | RoomKind::Carport)
}

/// A value of a property: the IFC type and the value.
#[derive(Clone, Debug, PartialEq, PartialOrd)]
pub enum Prop {
    Bool(bool),
    Count(i64),
    /// A length above zero.
    Length(f64),
    /// A height that may lie below 0.000.
    Level(f64),
    Ratio(f64),
    /// Radians.
    Angle(f64),
    /// The heat a wall lets through, W/(m² K).
    Transmittance(f64),
    Label(String),
    Text(String),
}

/// The common property set of a class (`Pset_*Common`) and its values for one element.
#[derive(Clone, Debug, PartialEq)]
pub struct CommonSet {
    pub name: &'static str,
    pub props: Vec<(&'static str, Prop)>,
}

impl CommonSet {
    pub fn new(name: &'static str, props: Vec<(&'static str, Prop)>) -> CommonSet {
        CommonSet { name, props }
    }

    /// A key that names the set with its values: elements with equal values share one
    /// set.
    pub fn key(&self) -> String {
        let mut k = self.name.to_string();
        for (n, v) in &self.props {
            k.push_str(&format!(" {n}={v:?}"));
        }
        k
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// PR 3.9: a raft is a slab against the ground (`IfcSlab` `BASESLAB`), a cap and a
    /// grade beam are footings.
    #[test]
    fn a_raft_is_a_base_slab() {
        let of = |k| (footing_class(k), footing_type(k));
        assert_eq!(of(FootingKind::Raft), (IFCSLAB, "BASESLAB"));
        assert_eq!(of(FootingKind::PileCap), (IFCFOOTING, "PILE_CAP"));
        assert_eq!(of(FootingKind::GradeBeam), (IFCFOOTING, "FOOTING_BEAM"));
    }

    #[test]
    fn doors_and_windows_say_how_they_open() {
        assert_eq!(
            door_operation(Operation::Hinged, 800, true),
            "SINGLE_SWING_LEFT"
        );
        assert_eq!(
            door_operation(Operation::Hinged, 800, false),
            "SINGLE_SWING_RIGHT"
        );
        assert_eq!(
            door_operation(Operation::Sliding, 1800, true),
            "DOUBLE_DOOR_SLIDING"
        );
        assert_eq!(
            door_operation(Operation::Sliding, 900, true),
            "SLIDING_TO_LEFT"
        );
        assert_eq!(door_panels("DOUBLE_DOOR_SLIDING").len(), 2);
        assert_eq!(
            window_partitioning(Operation::Hinged, 600).0,
            "SINGLE_PANEL"
        );
        assert_eq!(
            window_partitioning(Operation::Sliding, 1500).0,
            "DOUBLE_PANEL_VERTICAL"
        );
        assert_eq!(
            window_partitioning(Operation::Sliding, 3000),
            ("USERDEFINED", Some("QUADRUPLE_PANEL_VERTICAL"))
        );
    }
}
