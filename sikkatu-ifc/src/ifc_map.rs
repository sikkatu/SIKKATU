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

use sikkatu_model::{
    BeamKind, FootingKind, Level, OpeningKind, Project, RoofKind, RoomKind, StairKind, Wall,
};

pub const IFCSITE: &str = "IFCSITE";
pub const IFCBUILDING: &str = "IFCBUILDING";
pub const IFCBUILDINGSTOREY: &str = "IFCBUILDINGSTOREY";
pub const IFCSPACE: &str = "IFCSPACE";
pub const IFCWALL: &str = "IFCWALL";
pub const IFCOPENINGELEMENT: &str = "IFCOPENINGELEMENT";
pub const IFCDOOR: &str = "IFCDOOR";
pub const IFCWINDOW: &str = "IFCWINDOW";
pub const IFCSTAIR: &str = "IFCSTAIR";
pub const IFCROOF: &str = "IFCROOF";
pub const IFCSLAB: &str = "IFCSLAB";
pub const IFCCOLUMN: &str = "IFCCOLUMN";
pub const IFCBEAM: &str = "IFCBEAM";
pub const IFCFOOTING: &str = "IFCFOOTING";
pub const IFCPILE: &str = "IFCPILE";

/// The thickness the planes of a roof are drawn with: a pitched roof on timber rafters,
/// rafters 50 x 150, counter-battens 50 x 50, battens 25 x 100 and about 25 of covering
/// (the usual build-up; the model keeps a roof as its planes and its load, the roof
/// structure is not designed in v1). The roof type takes it over when it has one.
pub const ROOF_PLANE_MM: i64 = 250;
/// How far the void of an opening reaches out of each face of its wall, so it cuts the
/// wall cleanly.
pub const OPENING_MARGIN_MM: i64 = 10;
/// The depth of the body of a door: the width of the bars of its box, 74 mm in
/// GOST 6629-88. The opening type takes it over when it has one.
pub const DOOR_DEPTH_MM: i64 = 74;
/// The depth of the body of a window: an aluminium sliding window, the usual window
/// made to order for a house (100 mm deep in the ready-made ranges). Hinged warm
/// aluminium systems are 72-75 mm deep, lift-and-slide systems about 160 mm, PVC
/// systems 58-82 mm. The opening type takes it over when it has one.
pub const WINDOW_DEPTH_MM: i64 = 100;

/// The depth of the body of a door or a window, not deeper than its wall.
pub fn fill_depth(kind: OpeningKind, wall_mm: i64) -> i64 {
    let d = match kind {
        OpeningKind::Door => DOOR_DEPTH_MM,
        OpeningKind::Window => WINDOW_DEPTH_MM,
    };
    d.min(wall_mm)
}
/// The depth of the waist under the steps of a flight and of a landing (proposed).
pub const STAIR_WAIST_MM: i64 = 200;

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
        out.push(element(IFCFOOTING, f.id.as_str()));
    }
    for x in by_number(&p.structure.piles, |x| x.id.as_str()) {
        out.push(element(IFCPILE, x.id.as_str()));
    }
    out
}

/// `IfcDoor` or `IfcWindow` for an opening.
pub fn fill_class(kind: OpeningKind) -> &'static str {
    match kind {
        OpeningKind::Door => IFCDOOR,
        OpeningKind::Window => IFCWINDOW,
    }
}

/// `SOLIDWALL` for an outer or a load-bearing wall, `PARTITIONING` for the rest. `SHEAR`
/// waits for walls that carry lateral load, which the frame of v1 does not have.
pub fn wall_type(w: &Wall) -> &'static str {
    if w.external || w.load_bearing {
        "SOLIDWALL"
    } else {
        "PARTITIONING"
    }
}

/// `BASESLAB` for a slab of the lowest level, `FLOOR` above it.
pub fn slab_type(level: &Level, lowest: &Level) -> &'static str {
    if level.id == lowest.id {
        "BASESLAB"
    } else {
        "FLOOR"
    }
}

pub fn beam_type(kind: BeamKind) -> &'static str {
    match kind {
        BeamKind::Floor | BeamKind::Roof => "BEAM",
        BeamKind::Lintel => "LINTEL",
    }
}

/// `PILE_CAP` for a raft on piles and a separate cap, `FOOTING_BEAM` for a grade beam.
pub fn footing_type(kind: FootingKind) -> &'static str {
    match kind {
        FootingKind::Raft | FootingKind::PileCap => "PILE_CAP",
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
    Length(f64),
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

    #[test]
    fn doors_and_windows_take_their_depth_and_stay_in_the_wall() {
        assert_eq!(fill_depth(OpeningKind::Door, 200), DOOR_DEPTH_MM);
        assert_eq!(fill_depth(OpeningKind::Window, 200), WINDOW_DEPTH_MM);
        assert_eq!(
            fill_depth(OpeningKind::Door, 60),
            60,
            "not deeper than the wall"
        );
    }
}
