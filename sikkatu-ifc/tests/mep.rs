// SPDX-License-Identifier: AGPL-3.0-or-later
//! The building services in the file (PR 8.2), on a small house with at least one of
//! everything: the same bytes twice, the products and `GlobalId`s of the model read back, every
//! class of the table under its own name and type, no fault by the schema and by the rules of
//! geometry, ports that lie at one point where they are joined, the systems with all that is of
//! them, and every opening cut in its host for the pipe that goes through it.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;

use ifc::{EntityId, Model, Value};
use sikkatu_ifc::mep::{parts, Flow};
use sikkatu_ifc::{build, expected, export, guid, planned, read_census, IfcOptions};
use sikkatu_model::mep::{Hole, NetKind};
use sikkatu_model::{from_json_str, Project};

fn sample() -> Project {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tests/mep/ifc/project.json");
    from_json_str(&fs::read_to_string(p).unwrap()).unwrap()
}

fn refs(v: Option<&Value>) -> Vec<EntityId> {
    match v {
        Some(Value::Ref(id)) => vec![*id],
        Some(Value::List(l)) => l.iter().flat_map(|x| refs(Some(x))).collect(),
        _ => Vec::new(),
    }
}

fn word(v: Option<&Value>) -> String {
    match v {
        Some(Value::Text(s)) => s.to_string(),
        Some(Value::Enum(s)) => s.to_string(),
        Some(Value::Typed { value, .. }) => word(Some(value)),
        Some(Value::Bool(b)) => b.to_string(),
        Some(Value::Real(x)) => format!("{x}"),
        _ => String::new(),
    }
}

fn of_class<'m>(m: &'m Model, class: &str) -> Vec<(EntityId, &'m ifc::Entity)> {
    let all = m.iter().filter(|(_, e)| &*e.type_name == class);
    all.collect()
}

/// The properties of every product by its `GlobalId`: set, name, value.
fn properties(m: &Model) -> BTreeMap<String, BTreeSet<(String, String, String)>> {
    let mut out: BTreeMap<String, BTreeSet<_>> = BTreeMap::new();
    for (_, rel) in of_class(m, "IFCRELDEFINESBYPROPERTIES") {
        let set = m.get(refs(rel.attribute(5))[0]).unwrap();
        if &*set.type_name != "IFCPROPERTYSET" {
            continue;
        }
        let name = set.text(2).unwrap();
        for id in refs(rel.attribute(4)) {
            let owner = m.get(id).unwrap().text(0).unwrap().to_string();
            for q in refs(set.attribute(4)) {
                let q = m.get(q).unwrap();
                let value = word(q.attribute(2));
                let row = (name.to_string(), q.text(0).unwrap().to_string(), value);
                out.entry(owner.clone()).or_default().insert(row);
            }
        }
    }
    out
}

fn property(all: &BTreeSet<(String, String, String)>, set: &str, name: &str) -> Option<String> {
    let mut found = all.iter().filter(|(s, n, _)| s == set && n == name);
    found.next().map(|x| x.2.clone())
}

#[test]
fn what_is_written_is_read_back() {
    let p = sample();
    let bytes = export(&p, &IfcOptions::default()).unwrap();
    assert_eq!(bytes, export(&p, &IfcOptions::default()).unwrap());
    let found = read_census(&bytes).unwrap();
    assert_eq!(found, expected(&p));
    assert_eq!(found.repeated, 0, "every GlobalId once");
    let u = p.meta.uuid.as_str();
    let ids = planned(&p)
        .into_iter()
        .filter_map(|x| x.id.map(|id| (id, x.guid)));
    let ids: BTreeMap<String, String> = ids.collect();
    let m = &p.mep;
    let mut elements: Vec<&str> = m.equipment.iter().map(|x| x.id.as_str()).collect();
    elements.extend(m.segments.iter().map(|x| x.id.as_str()));
    elements.extend(m.fittings.iter().map(|x| x.id.as_str()));
    elements.extend(m.fixtures.iter().map(|x| x.id.as_str()));
    elements.extend(m.openings.iter().map(|x| x.id.as_str()));
    for id in elements {
        assert_eq!(ids.get(id), Some(&guid(u, &[id])), "{id}");
    }
}

/// What `openbim-ifc` writes of the table: every class under its own name. Only a sleeve is a
/// proxy: the standard has no class for it.
#[test]
fn every_class_has_its_own_name_and_type() {
    let m = build(&sample(), &IfcOptions::default()).unwrap();
    let mut found: BTreeSet<String> = BTreeSet::new();
    for x in planned(&sample()) {
        // Of the classes of the services: the type is the last attribute.
        for (_, e) in of_class(&m, x.class) {
            let last = (0..12)
                .rev()
                .find_map(|i| e.attribute(i))
                .map(|v| word(Some(v)));
            let own = e.text(4).unwrap_or_default();
            let ty = last.unwrap_or_default();
            found.insert(match ty.as_str() {
                "USERDEFINED" => format!("{} {ty} {own}", x.class),
                _ => format!("{} {ty}", x.class),
            });
        }
    }
    for want in [
        "IFCUNITARYEQUIPMENT AIRCONDITIONINGUNIT",
        "IFCUNITARYEQUIPMENT SPLITSYSTEM",
        "IFCUNITARYEQUIPMENT USERDEFINED MS_BOX",
        "IFCUNITARYEQUIPMENT USERDEFINED HYDRO_MODULE",
        "IFCTANK STORAGE",
        "IFCTANK EXPANSION",
        "IFCPUMP CIRCULATOR",
        "IFCVALVE ISOLATING",
        "IFCVALVE CHECK",
        "IFCVALVE PRESSURERELIEF",
        "IFCVALVE PRESSUREREDUCING",
        "IFCVALVE MIXING",
        "IFCVALVE AIRRELEASE",
        "IFCVALVE DRAWOFFCOCK",
        "IFCVALVE FAUCET",
        "IFCPIPESEGMENT RIGIDSEGMENT",
        "IFCPIPEFITTING BEND",
        "IFCPIPEFITTING JUNCTION",
        "IFCPIPEFITTING TRANSITION",
        "IFCPIPEFITTING CONNECTOR",
        "IFCPIPEFITTING USERDEFINED CLEANOUT",
        "IFCPIPEFITTING USERDEFINED CAP",
        "IFCDUCTSEGMENT RIGIDSEGMENT",
        "IFCDUCTFITTING BEND",
        "IFCCABLESEGMENT CABLESEGMENT",
        "IFCAIRTERMINAL LOUVRE",
        "IFCFAN PROPELLORAXIAL",
        "IFCFAN USERDEFINED KITCHEN_HOOD",
        "IFCSANITARYTERMINAL TOILETPAN",
        "IFCSANITARYTERMINAL WASHHANDBASIN",
        "IFCSANITARYTERMINAL BATH",
        "IFCSANITARYTERMINAL SHOWER",
        "IFCSANITARYTERMINAL SINK",
        "IFCELECTRICAPPLIANCE DISHWASHER",
        "IFCELECTRICAPPLIANCE WASHINGMACHINE",
        "IFCELECTRICAPPLIANCE ELECTRICCOOKER",
        "IFCWASTETERMINAL FLOORTRAP",
        "IFCOPENINGELEMENT OPENING",
        "IFCBUILDINGELEMENTPROXY USERDEFINED SLEEVE",
    ] {
        assert!(found.contains(want), "{want}: {found:#?}");
    }
    let proxies: Vec<&String> = found.iter().filter(|x| x.contains("PROXY")).collect();
    assert_eq!(proxies, ["IFCBUILDINGELEMENTPROXY USERDEFINED SLEEVE"]);
}

#[test]
fn the_schema_and_the_rules_of_geometry_find_nothing() {
    use ifc::validate::Severity::{Error, EvaluationError};
    let m = build(&sample(), &IfcOptions::default()).unwrap();
    let report = ifc::validate::validate(&m, sikkatu_ifc::schema());
    let faults: Vec<String> = report
        .findings()
        .iter()
        .filter(|f| matches!(f.severity, Error | EvaluationError))
        .map(|f| format!("{}: {}", f.rule, f.message))
        .collect();
    assert!(faults.is_empty(), "{}", faults.join("\n"));
    let faults = ifc::geometry::rules::validate_model(&m);
    let faults: Vec<String> = faults
        .iter()
        .map(|v| format!("{} {}: {}", v.type_name, v.rule, v.detail))
        .collect();
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}

/// Two ports that are joined lie at one point and look one way, what comes out of the first
/// goes into the second; open are only the ends of the house.
#[test]
fn joined_ports_meet() {
    let p = sample();
    let all = parts(&p);
    let near = |a: [f64; 3], b: [f64; 3]| (0..3).all(|i| (a[i] - b[i]).abs() < 1e-6);
    let mut joined = BTreeSet::new();
    for [a, b] in &all.joints {
        let (x, y) = (&all.parts[a.0], &all.parts[b.0]);
        let (one, other) = (&x.ports[a.1], &y.ports[b.1]);
        let what = format!("{:?} {} - {:?} {}", x.key, one.name, y.key, other.name);
        assert!(
            near(one.at, other.at),
            "{what}: {:?} {:?}",
            one.at,
            other.at
        );
        // The return of the hot water begins on the hot line.
        let returns = [one.net, other.net] == [NetKind::HotWater, NetKind::HotRecirc];
        assert!(one.net == other.net || returns, "{what}");
        let ways = [0, 1, 2].map(|i| one.way[i] + other.way[i]);
        match one.flow {
            Flow::Source => {
                assert_eq!(other.flow, Flow::Sink, "{what}");
                assert!(near(one.way, other.way), "{what}");
            }
            Flow::Both => {
                assert_eq!(other.flow, Flow::Both, "{what}");
                // A cable goes round a corner with no piece between.
                let corner = x.of.id() == y.of.id();
                assert!(corner || near(ways, [0.0; 3]), "{what}");
            }
            other => panic!("{what}: {other:?}"),
        }
        assert!(
            joined.insert(*a) && joined.insert(*b),
            "{what}: joined twice"
        );
    }
    let mut open = Vec::new();
    for (i, x) in all.parts.iter().enumerate() {
        for (n, q) in x.ports.iter().enumerate() {
            if !joined.contains(&(i, n)) {
                open.push(format!("{} {}", x.key.join(" "), q.name));
            }
        }
    }
    let ends = ["seg-12", "seg-22", "seg-63", "seg-74", "seg-75", "seg-76"];
    let of: Vec<&str> = open.iter().map(|x| x.split(' ').next().unwrap()).collect();
    assert_eq!(of, ends, "{open:?}");
    // As many relationships in the file.
    let m = build(&p, &IfcOptions::default()).unwrap();
    assert_eq!(of_class(&m, "IFCRELCONNECTSPORTS").len(), all.joints.len());
}

/// The pieces of a run add up to it, but for what the bends save at the corners and the fittings
/// at its ends take.
#[test]
fn the_pieces_of_a_run_add_up_to_it() {
    let p = sample();
    let all = parts(&p);
    for s in &p.mep.segments {
        let of = all.parts.iter().filter(|x| x.of.id() == s.id.as_str());
        let long: f64 = of.map(|x| x.length.unwrap()).sum();
        assert!(long <= s.length() + 1e-6, "{}: {long}", s.id);
        // The shortest are hardly more than the arms of the tees at their ends.
        let share = long / s.length();
        assert!(share > 0.19, "{}: {long} of {}", s.id, s.length());
    }
    // From the fan to the grille outside there is no fitting and no turn.
    let whole = p
        .mep
        .segments
        .iter()
        .find(|s| s.id.as_str() == "seg-75")
        .unwrap();
    let piece = all.parts.iter().find(|x| x.of.id() == "seg-75").unwrap();
    assert_eq!(piece.length, Some(whole.length()));
}

#[test]
fn every_net_is_a_system_with_all_that_is_of_it() {
    let p = sample();
    let m = build(&p, &IfcOptions::default()).unwrap();
    let mut of: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut types = BTreeMap::new();
    for (id, s) in of_class(&m, "IFCDISTRIBUTIONSYSTEM") {
        let name = s.text(2).unwrap().to_string();
        types.insert(name.clone(), word(s.attribute(6)));
        for (_, rel) in of_class(&m, "IFCRELASSIGNSTOGROUP") {
            if refs(rel.attribute(6)) == [id] {
                let members = refs(rel.attribute(4)).into_iter();
                let names = members.map(|x| m.get(x).unwrap().text(2).unwrap().to_string());
                of.insert(name.clone(), names.collect());
            }
        }
    }
    let words: Vec<(&str, &str)> = types
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    assert_eq!(
        words,
        [
            ("B1", "DOMESTICCOLDWATER"),
            ("BE1", "EXHAUST"),
            ("K1", "SEWAGE"),
            ("K3", "DRAINAGE"),
            ("T1-T2", "HEATING"),
            ("T3", "DOMESTICHOTWATER"),
            ("T4", "DOMESTICHOTWATER"),
            ("VRF-1", "REFRIGERATION"),
            ("VRF-1 control", "CONTROL"),
        ]
    );
    let in_all = |id: &str| -> Vec<&str> {
        let nets = of.iter().filter(|(_, all)| all.contains(id));
        nets.map(|(n, _)| n.as_str()).collect()
    };
    // The tank is of the cold and of the hot water, of the return and of the loop that heats
    // it; the reducing valve stands on the shut-off one with no pipe between.
    assert_eq!(in_all("eqp-5"), ["B1", "T1-T2", "T3", "T4"]);
    assert_eq!(
        (in_all("eqp-9"), in_all("eqp-10")),
        (vec!["B1"], vec!["B1"])
    );
    assert_eq!(in_all("fxt-1"), ["B1", "K1"]);
    assert_eq!(in_all("eqp-1"), ["VRF-1", "VRF-1 control"]);
}

/// Every opening voids its host and names the pieces that go through it, the leg of a run and
/// not its first one; a sleeve fills it from face to face.
#[test]
fn openings_are_cut_for_what_goes_through_them() {
    let p = sample();
    let u = p.meta.uuid.as_str();
    let m = build(&p, &IfcOptions::default()).unwrap();
    let props = properties(&m);
    let name = |id: EntityId| m.get(id).unwrap().text(0).unwrap().to_string();
    let pairs = |class: &str, a: usize, b: usize| -> BTreeMap<String, String> {
        let all = of_class(&m, class).into_iter();
        let of = |(_, e): (EntityId, &ifc::Entity)| {
            (name(refs(e.attribute(a))[0]), name(refs(e.attribute(b))[0]))
        };
        all.map(of).collect()
    };
    let voids = pairs("IFCRELVOIDSELEMENT", 5, 4);
    let fills = pairs("IFCRELFILLSELEMENT", 4, 5);
    let written: BTreeSet<String> = planned(&p).into_iter().map(|x| x.guid).collect();
    for o in &p.mep.openings {
        let id = o.id.as_str();
        let me = guid(u, &[id]);
        assert_eq!(voids[&me], guid(u, &[o.host.as_str()]), "{id}");
        let of = &props[&me];
        let get = |set: &str, name: &str| property(of, set, name).unwrap_or_default();
        assert_eq!(get("SKT_MepOpening", "Kind"), o.kind.as_str());
        assert_eq!(get("SKT_MepOpening", "Locked"), o.locked.to_string());
        assert_eq!(
            get("SKT_MepOpening", "Sleeve"),
            o.sleeve.is_some().to_string()
        );
        let serves = get("SKT_MepOpening", "For");
        assert_eq!(serves.split(' ').count(), o.serves.len(), "{id}");
        assert!(serves.split(' ').all(|g| written.contains(g)), "{id}");
        match o.shape {
            Hole::Round(h) => assert_eq!(get("SKT_Auto", "Diameter"), h.d_mm.0.to_string()),
            Hole::Rect(h) => assert_eq!(get("SKT_Auto", "Width"), h.w_mm.0.to_string()),
        }
        assert_eq!(
            fills.get(&me).cloned(),
            o.sleeve.as_ref().map(|_| guid(u, &[id, "sleeve"]))
        );
    }
    // The three lines come through the south wall by their third legs.
    let first = &p.mep.openings[0];
    let of = &props[&guid(u, &[first.id.as_str()])];
    let serves = property(of, "SKT_MepOpening", "For").unwrap();
    let legs: Vec<String> = ["seg-1", "seg-2", "seg-3"]
        .map(|s| guid(u, &[s, "leg", "3"]))
        .into();
    assert!(serves.starts_with(&legs.join(" ")), "{serves}");
}

/// The sizes of a pipe by the words of the standard and by those of ours: a sewer pipe falls
/// and tells how high its bottom is.
#[test]
fn a_pipe_tells_its_size_and_its_fall() {
    let p = sample();
    let m = build(&p, &IfcOptions::default()).unwrap();
    let props = properties(&m);
    let of = |id: &str| &props[&guid(p.meta.uuid.as_str(), &[id])];
    let get = |id: &str, set: &str, name: &str| property(of(id), set, name).unwrap_or_default();
    assert_eq!(get("seg-1", "SKT_Element", "id"), "seg-1");
    assert_eq!(get("seg-1", "SKT_Mep", "Line"), "liquid");
    assert_eq!(get("seg-1", "SKT_Mep", "Section"), "D9.53 mm");
    assert_eq!(
        get("seg-1", "Pset_PipeSegmentTypeCommon", "OuterDiameter"),
        "9.53"
    );
    assert_eq!(get("seg-1", "SKT_Mep", "Insulation"), "20");
    assert_eq!(get("seg-76", "SKT_Mep", "NominalWidth"), "220");
    assert_eq!(get("eqp-1", "SKT_Mep", "pack"), "maker-vrf");
    assert_eq!(
        get("eqp-1", "Pset_ManufacturerTypeInformation", "ModelLabel"),
        "OU-252"
    );
    let gradient: f64 = get("seg-74", "Pset_PipeSegmentOccurrence", "Gradient")
        .parse()
        .unwrap();
    assert!((gradient - 0.02).abs() < 1e-6, "{gradient}");
    let bottom: f64 = get("seg-74", "Pset_PipeSegmentOccurrence", "InvertElevation")
        .parse()
        .unwrap();
    assert!((bottom - (-408.0 - 51.8)).abs() < 1e-6, "{bottom}");
    // A steel pipe is not called by its outside.
    let mut q = p.clone();
    q.mep.segments[0].material = Some(sikkatu_model::mep::PipeMaterial::Steel);
    let m = build(&q, &IfcOptions::default()).unwrap();
    let all = &properties(&m)[&guid(q.meta.uuid.as_str(), &["seg-1"])];
    let nominal = property(all, "Pset_PipeSegmentTypeCommon", "NominalDiameter");
    assert_eq!(nominal, None);
}

/// A house whose services are half said still comes out: devices without sizes, a fitting
/// nothing comes to, a run that turns back, legs too short for a bend, a cable of no size.
#[test]
fn what_is_not_known_yet_is_drawn_simply() {
    let mut p = sample();
    for e in &mut p.mep.equipment {
        e.size_mm = None;
    }
    for x in &mut p.mep.fixtures {
        x.size_mm = None;
    }
    let mut alone = p.mep.fittings[0].clone();
    alone.id = sikkatu_model::FitId::new(900);
    alone.pos_mm = sikkatu_model::Xyz::new(4000, 1000, 1000);
    p.mep.fittings.push(alone);
    let at = |x: i64, y: i64, z: i64| sikkatu_model::Xyz::new(x, y, z);
    for (n, path) in [
        vec![
            at(4000, 1000, 500),
            at(4500, 1000, 500),
            at(4200, 1000, 500),
        ],
        vec![
            at(5000, 1000, 500),
            at(5010, 1000, 500),
            at(5010, 1010, 500),
            at(5600, 1010, 500),
        ],
        vec![
            at(4000, 1500, 500),
            at(4300, 1500, 500),
            at(4600, 1500, 500),
        ],
    ]
    .into_iter()
    .enumerate()
    {
        let mut s = p.mep.segments[73].clone();
        s.id = sikkatu_model::SegId::new(900 + n as u64);
        s.path = path;
        p.mep.segments.push(s);
    }
    let bytes = export(&p, &IfcOptions::default()).unwrap();
    assert_eq!(read_census(&bytes).unwrap(), expected(&p));
    let all = parts(&p);
    let pieces = |id: &str| all.parts.iter().filter(|x| x.of.id() == id).count();
    // There and back; three legs and two corners; two legs in one line are one pipe.
    assert_eq!(
        [pieces("seg-900"), pieces("seg-901"), pieces("seg-902")],
        [2, 5, 1]
    );
    let finite = |v: &[f64; 3]| v.iter().all(|x| x.is_finite());
    for x in &all.parts {
        assert!(finite(&x.at) && finite(&x.z) && finite(&x.x), "{:?}", x.key);
        assert!(
            x.length.is_none_or(|l| l > 0.0),
            "{:?} {:?}",
            x.key,
            x.length
        );
    }
}

#[test]
fn an_opening_needs_its_host_and_its_place() {
    let mut p = sample();
    p.mep.openings[0].host = serde_json::from_str("\"wal-99\"").unwrap();
    let e = export(&p, &IfcOptions::default()).unwrap_err();
    assert!(e.0.contains("mop-1: no host wal-99"), "{e}");
    let mut p = sample();
    p.mep.openings[0].offset_mm = None;
    assert!(export(&p, &IfcOptions::default()).is_err());
}
