// SPDX-License-Identifier: AGPL-3.0-or-later
//! The bars of the samples in their IFC (PR 5.6): every one of the list is there, where the list
//! has it, with all that is said of it; and all of them lie in the concrete of the same file: whoever
//! opens the model finds none that sticks out of a part. The check `bars` knows the concrete by a
//! reckoning of its own; here it is read back from the file, and so are the bars.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;

use ifc::{Entity, EntityId, Model, Value};
use sikkatu_ifc::{expected_with, export, guid, read_census, Bars, IfcOptions, Rebar as Which};
use sikkatu_model::design::Design;
use sikkatu_model::rebar::{BarShape, Rebar};
use sikkatu_model::{from_json_str, Project};

type P3 = [f64; 3];

fn sample<T>(path: &str, read: impl Fn(&str) -> T) -> T {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../tests")
        .join(path);
    read(&fs::read_to_string(p).unwrap())
}

fn dot(a: P3, b: P3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn sub(a: P3, b: P3) -> P3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: P3, b: P3) -> P3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn unit(a: P3) -> P3 {
    let l = dot(a, a).sqrt();
    a.map(|v| v / l)
}

/// A frame: its place and its three axes.
#[derive(Clone, Copy)]
struct Frame {
    at: P3,
    axes: [P3; 3],
}

const WORLD: Frame = Frame {
    at: [0.0; 3],
    axes: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
};

impl Frame {
    fn out(&self, p: P3) -> P3 {
        let of = |k: usize| self.at[k] + (0..3).map(|i| self.axes[i][k] * p[i]).sum::<f64>();
        [of(0), of(1), of(2)]
    }

    fn local(&self, p: P3) -> P3 {
        let v = [0, 1, 2].map(|k| p[k] - self.at[k]);
        self.axes.map(|a| dot(a, v))
    }

    fn within(&self, o: Frame) -> Frame {
        let turned = |v: P3| {
            let of = |k: usize| (0..3).map(|i| self.axes[i][k] * v[i]).sum::<f64>();
            [of(0), of(1), of(2)]
        };
        Frame {
            at: self.out(o.at),
            axes: o.axes.map(turned),
        }
    }
}

struct File<'m>(&'m Model);

impl<'m> File<'m> {
    fn at(&self, v: Option<&Value>) -> Option<&'m Entity> {
        match v {
            Some(Value::Ref(id)) => self.0.get(*id),
            _ => None,
        }
    }

    fn all(&self, v: Option<&Value>) -> Vec<&'m Entity> {
        match v {
            Some(Value::List(l)) => l.iter().filter_map(|x| self.at(Some(x))).collect(),
            other => self.at(other).into_iter().collect(),
        }
    }

    /// The numbers of a point or of a direction, of three coordinates.
    fn point(&self, v: Option<&Value>) -> Option<P3> {
        let Some(Value::List(l)) = self.at(v)?.attribute(0) else {
            return None;
        };
        let of = |k: usize| match l.get(k) {
            Some(Value::Real(x)) => *x,
            _ => 0.0,
        };
        Some([of(0), of(1), of(2)])
    }

    /// `IfcAxis2Placement3D`.
    fn frame(&self, e: Option<&Entity>) -> Frame {
        let Some(e) = e else { return WORLD };
        let z = unit(self.point(e.attribute(1)).unwrap_or(WORLD.axes[2]));
        let x = self.point(e.attribute(2)).unwrap_or(WORLD.axes[0]);
        // The part of it that is square to the axis.
        let off = dot(x, z);
        let x = unit([0, 1, 2].map(|k| x[k] - off * z[k]));
        Frame {
            at: self.point(e.attribute(0)).unwrap(),
            axes: [x, cross(z, x), z],
        }
    }

    /// `IfcLocalPlacement` in the world.
    fn placed(&self, e: Option<&Entity>) -> Frame {
        let Some(e) = e else { return WORLD };
        let whole = self.placed(self.at(e.attribute(0)));
        whole.within(self.frame(self.at(e.attribute(1))))
    }

    /// The outlines of a profile, those of its openings after the first.
    fn outlines(&self, e: &Entity) -> Vec<Vec<[f64; 2]>> {
        let number = |k: usize| match e.attribute(k) {
            Some(Value::Real(x)) => *x,
            other => panic!("{other:?}"),
        };
        let curve = |c: &Entity| -> Vec<[f64; 2]> {
            assert_eq!(&*c.type_name, "IFCPOLYLINE");
            let Some(Value::List(l)) = c.attribute(0) else {
                panic!("{c:?}")
            };
            let of = l.iter().filter_map(|p| self.point(Some(p)));
            of.map(|p| [p[0], p[1]]).collect()
        };
        match &*e.type_name {
            "IFCRECTANGLEPROFILEDEF" => {
                let middle = self.at(e.attribute(2));
                let middle = middle.and_then(|q| self.point(q.attribute(0)));
                let [x, y, _] = middle.unwrap_or([0.0; 3]);
                let (a, b) = (number(3) / 2.0, number(4) / 2.0);
                let corners = [[-a, -b], [a, -b], [a, b], [-a, b]];
                vec![corners.map(|c| [x + c[0], y + c[1]]).into()]
            }
            "IFCARBITRARYCLOSEDPROFILEDEF" | "IFCARBITRARYPROFILEDEFWITHVOIDS" => {
                let mut all = self.all(e.attribute(2));
                all.extend(self.all(e.attribute(3)));
                all.into_iter().map(curve).collect()
            }
            "IFCCIRCLEPROFILEDEF" => Vec::new(),
            other => panic!("{other}"),
        }
    }
}

/// A straight body: a profile swept so far along the third axis of its frame.
struct Swept {
    frame: Frame,
    outlines: Vec<Vec<[f64; 2]>>,
    deep: f64,
}

impl Swept {
    fn has(&self, p: P3) -> bool {
        const TOUCH: f64 = 0.5;
        let [x, y, z] = self.frame.local(p);
        let within = |c: &Vec<[f64; 2]>| {
            let mut odd = false;
            for (i, a) in c.iter().enumerate() {
                let b = c[(i + 1) % c.len()];
                if (a[1] > y) != (b[1] > y) && x < a[0] + (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1])
                {
                    odd = !odd;
                }
            }
            odd
        };
        let mut outlines = self.outlines.iter();
        (-TOUCH..=self.deep + TOUCH).contains(&z)
            && outlines.next().is_some_and(within)
            && !outlines.any(within)
    }
}

/// The concrete of a file: its slabs, stairs, beams, columns and footings.
fn concrete(m: &Model) -> Vec<Swept> {
    let f = File(m);
    let parts = [
        "IFCSLAB",
        "IFCSTAIR",
        "IFCBEAM",
        "IFCCOLUMN",
        "IFCFOOTING",
        "IFCPILE",
    ];
    let mut out = Vec::new();
    // The slopes of a roof are slabs of the file as well.
    let roof = |e: &Entity| matches!(e.attribute(8), Some(Value::Enum(k)) if &**k == "ROOF");
    let is = |e: &Entity| parts.contains(&&*e.type_name) && !roof(e);
    for (_, e) in m.iter().filter(|(_, e)| is(e)) {
        let place = f.placed(f.at(e.attribute(5)));
        let shape = f.at(e.attribute(6)).unwrap();
        for rep in f.all(shape.attribute(2)) {
            if rep.text(1) != Some("Body") {
                continue;
            }
            for s in f.all(rep.attribute(3)) {
                assert_eq!(&*s.type_name, "IFCEXTRUDEDAREASOLID");
                let Some(Value::Real(deep)) = s.attribute(3) else {
                    panic!("{s:?}")
                };
                assert_eq!(f.point(s.attribute(2)), Some([0.0, 0.0, 1.0]));
                out.push(Swept {
                    frame: place.within(f.frame(f.at(s.attribute(1)))),
                    outlines: f.outlines(f.at(s.attribute(0)).unwrap()),
                    deep: *deep,
                });
            }
        }
    }
    out
}

/// A sample with its bars.
fn house(name: &str) -> (Project, Rebar, IfcOptions) {
    let p: Project = sample(&format!("fixtures/{name}/project.json"), |t| {
        from_json_str(t).unwrap()
    });
    let list: Rebar = sample(&format!("design/{name}.rebar.json"), |t| {
        serde_json::from_str(t).unwrap()
    });
    let design: Design = sample(&format!("design/{name}.design.json"), |t| {
        serde_json::from_str(t).unwrap()
    });
    let steel = &design.steel;
    let options = IfcOptions {
        bars: Some(Bars {
            list: list.clone(),
            steel: [
                [steel.grade.clone(), steel.class.clone()],
                [steel.ties.grade.clone(), steel.ties.class.clone()],
            ],
            records: list
                .positions
                .iter()
                .map(|q| format!("BF2D@p{}", q.pos))
                .collect(),
        }),
        ground_mm: 120,
        ..IfcOptions::default()
    };
    (p, list, options)
}

/// A bar of a file: its name, its product, and the points of its middle in the house.
struct Read<'m> {
    name: &'m str,
    id: EntityId,
    product: &'m Entity,
    middle: Vec<P3>,
    radius: f64,
}

fn read(m: &Model) -> Vec<Read<'_>> {
    let f = File(m);
    let of = |(id, e): (EntityId, &'_ Entity)| -> Option<Read<'_>> {
        let product = m.get(id).filter(|_| &*e.type_name == "IFCREINFORCINGBAR")?;
        let place = f.placed(f.at(product.attribute(5)));
        let rep = f.all(f.at(product.attribute(6))?.attribute(2))[0];
        assert_eq!(rep.text(2), Some("MappedRepresentation"));
        let item = f.all(rep.attribute(3))[0];
        let shared = f.at(f.at(item.attribute(0))?.attribute(1))?;
        assert_eq!(shared.text(2), Some("AdvancedSweptSolid"));
        let solid = f.all(shared.attribute(3))[0];
        let line = f.at(solid.attribute(0))?;
        let points = match &*line.type_name {
            "IFCPOLYLINE" => {
                let Some(Value::List(l)) = line.attribute(0) else {
                    panic!()
                };
                l.iter().filter_map(|q| f.point(Some(q))).collect()
            }
            "IFCINDEXEDPOLYCURVE" => {
                let list = f.at(line.attribute(0))?;
                let Some(Value::List(l)) = list.attribute(0) else {
                    panic!()
                };
                let of = |q: &Value| -> P3 {
                    let Value::List(q) = q else { panic!() };
                    [0, 1, 2].map(|k| q[k].as_f64().unwrap())
                };
                l.iter().map(of).collect::<Vec<P3>>()
            }
            other => panic!("{other}"),
        };
        Some(Read {
            name: product.text(2)?,
            id,
            product,
            middle: points.into_iter().map(|q| place.out(q)).collect(),
            radius: solid.attribute(1)?.as_f64()?,
        })
    };
    m.iter().filter_map(of).collect()
}

fn far(a: P3, b: P3) -> f64 {
    dot(sub(a, b), sub(a, b)).sqrt()
}

/// Every bar of the list is in the file: under its name, by the `GlobalId` of that, with its number
/// in `Tag`, from where to where the list has it. It is a part of its element and is placed against
/// that. Its thickness, length, shape and record are those of its type, one for each position, and
/// its own are empty: IFC4 has given them away.
#[test]
fn rebar_in_the_file_is_that_of_the_list() {
    for name in ["house-a", "house-b"] {
        let (p, list, options) = house(name);
        let bytes = export(&p, &options).unwrap();
        assert_eq!(bytes, export(&p, &options).unwrap(), "{name}: twice");
        let found = read_census(&bytes).unwrap();
        assert_eq!(found, expected_with(&p, &options), "{name}");
        let count = |class: &str| found.products.get(class).copied().unwrap_or(0);
        assert_eq!(count("IFCREINFORCINGBAR"), list.summary.bars, "{name}");
        let m = ifc::from_step_bytes(&bytes).unwrap();
        let all: BTreeMap<&str, Read> = read(&m).into_iter().map(|b| (b.name, b)).collect();
        assert_eq!(
            all.len() as u64,
            list.summary.bars,
            "{name}: every name once"
        );
        // The wholes of the parts, and the types.
        let mut wholes: BTreeMap<EntityId, &Entity> = BTreeMap::new();
        let mut types: BTreeMap<EntityId, &Entity> = BTreeMap::new();
        for (_, e) in m.iter() {
            let (one, many, into) = match &*e.type_name {
                "IFCRELAGGREGATES" => (4, 5, &mut wholes),
                "IFCRELDEFINESBYTYPE" => (5, 4, &mut types),
                _ => continue,
            };
            let one = m.get(e.reference(one).unwrap()).unwrap();
            let ids = e.attribute(many).and_then(Value::as_list).unwrap();
            into.extend(ids.iter().filter_map(Value::as_ref_id).map(|id| (id, one)));
        }
        let uuid = p.meta.uuid.as_str();
        for s in &list.sets {
            let q = list.position(s.pos).unwrap();
            for i in 0..s.places_mm.len() {
                let id = format!("{}.b{}", s.part(), s.first() as usize + i);
                let bar = &all[id.as_str()];
                let e = bar.product;
                assert_eq!(e.text(0), Some(guid(uuid, &[&id]).as_str()), "{id}");
                assert_eq!(e.text(7), Some(s.pos.to_string().as_str()), "{id}");
                for k in [8, 9, 10, 11, 13] {
                    assert!(matches!(e.attribute(k), Some(Value::Null)), "{id} {k}");
                }
                let axis = s.axis(q, i);
                let ends = [bar.middle[0], bar.middle[bar.middle.len() - 1]];
                assert!(far(ends[0], axis[0]) < 0.02, "{id}: {ends:?} {axis:?}");
                assert!(
                    far(ends[1], axis[axis.len() - 1]) < 0.02,
                    "{id}: {ends:?} {axis:?}"
                );
                assert_eq!(bar.radius, q.d_mm as f64 / 2.0, "{id}");
                // Its host by its id, and the placement that is against that of the host.
                let host = wholes[&bar.id];
                let part = s.part();
                let same = host.text(2) == Some(part);
                assert!(same, "{id} in {:?}", host.text(2));
                let place = m.get(e.reference(5).unwrap()).unwrap();
                assert_eq!(place.reference(0), host.reference(5), "{id}");
                assert_eq!(types[&bar.id].text(2), Some(s.pos.to_string().as_str()));
            }
        }
        let own: BTreeMap<&str, &Entity> = (types.values().copied())
            .filter(|t| &*t.type_name == "IFCREINFORCINGBARTYPE")
            .map(|t| (t.text(2).unwrap(), t))
            .collect();
        assert_eq!(own.len(), list.positions.len(), "{name}");
        for q in &list.positions {
            let t = own[q.pos.to_string().as_str()];
            assert_eq!(t.number(10), Some(q.d_mm as f64));
            assert_eq!(t.number(12), Some(q.length_mm as f64));
            let kind = if q.ties { "LIGATURE" } else { "MAIN" };
            assert!(matches!(t.attribute(9), Some(Value::Enum(k)) if &**k == kind));
            let code = serde_json::to_value(q.shape).unwrap();
            assert_eq!(t.text(14), code.as_str());
            let sizes = t.attribute(15).and_then(Value::as_list).unwrap();
            let sizes = sizes
                .iter()
                .map(|v| v.unwrap_typed().as_f64().unwrap() as i64);
            assert_eq!(sizes.collect::<Vec<i64>>(), q.sides_mm);
        }
        // A stirrup is bent round, and its corners are arcs.
        let ring = list.positions.iter().find(|q| q.shape == BarShape::Ring);
        let ring = ring.unwrap();
        let set = list.sets.iter().find(|s| s.pos == ring.pos).unwrap();
        let bar = &all[format!("{}.b{}", set.part(), set.first()).as_str()];
        let r = (ring.mandrel_mm.unwrap().0 + ring.d_mm as f64) / 2.0;
        let corner = set.axis(ring, 0)[3];
        let near = bar
            .middle
            .iter()
            .map(|q| far(*q, corner))
            .fold(f64::MAX, f64::min);
        assert!((near - (2f64.sqrt() - 1.0) * r).abs() < 0.02, "{near} {r}");
    }
}

/// Neither the schema nor the rules of its geometry have anything against the file with its bars.
#[test]
fn rebar_passes_the_validation_of_the_schema() {
    use ifc::validate::Severity::{Error, EvaluationError};
    for name in ["house-a", "house-b"] {
        let (p, _, options) = house(name);
        let m = ifc::from_step_bytes(&export(&p, &options).unwrap()).unwrap();
        let report = ifc::validate::validate(&m, sikkatu_ifc::schema());
        let bad = |s| matches!(s, Error | EvaluationError);
        let schema = report.findings().iter().filter(|f| bad(f.severity));
        let schema = schema.map(|f| format!("{}: {}", f.rule, f.message));
        let geometry = ifc::geometry::rules::validate_model(&m);
        let geometry = geometry.iter();
        let geometry = geometry.map(|v| format!("{} {}: {}", v.type_name, v.rule, v.detail));
        let all: Vec<String> = schema.chain(geometry).take(20).collect();
        assert!(all.is_empty(), "{name}: {all:#?}");
    }
}

/// `main` leaves the stirrups out, and `none` all the bars; the rest of the file stays.
#[test]
fn rebar_as_much_of_it_as_is_asked_for() {
    let (p, list, options) = house("house-a");
    let ties = |own: bool| -> u64 {
        let sets = list.sets.iter();
        let of = sets.filter(|s| list.position(s.pos).is_some_and(|q| q.ties == own));
        of.map(|s| s.places_mm.len() as u64).sum()
    };
    assert!(ties(true) > 500 && ties(false) > 500);
    let of = |rebar: Which| {
        let options = IfcOptions {
            rebar,
            ..options.clone()
        };
        let bytes = export(&p, &options).unwrap();
        let found = read_census(&bytes).unwrap();
        assert_eq!(found, expected_with(&p, &options));
        found.products
    };
    let (full, main, none) = (of(Which::Full), of(Which::Main), of(Which::None));
    assert_eq!(full["IFCREINFORCINGBAR"], ties(true) + ties(false));
    assert_eq!(main["IFCREINFORCINGBAR"], ties(false));
    assert_eq!(none.get("IFCREINFORCINGBAR"), None);
    let rest = |mut all: BTreeMap<String, u64>| {
        all.remove("IFCREINFORCINGBAR");
        all
    };
    assert_eq!(rest(full), none);
    assert_eq!(rest(main), none);
}

/// The marks of the drawings are the tags of the elements, and a void has none.
#[test]
fn the_marks_are_the_tags_of_the_elements() {
    let (p, _, mut options) = house("house-a");
    options.bars = None;
    let own = p.arch.openings[0].id.to_string();
    let marks = [("col-1", "C1"), ("bem-2", "B7"), (own.as_str(), "D1")];
    options.marks = marks.map(|(a, b)| (a.to_string(), b.to_string())).into();
    let m = ifc::from_step_bytes(&export(&p, &options).unwrap()).unwrap();
    let of = |class: &str, name: &str| {
        let mut all = m.iter().filter(|(_, e)| &*e.type_name == class);
        let e = all.find(|(_, e)| e.text(2) == Some(name)).unwrap().1;
        e.text(7).map(str::to_string)
    };
    assert_eq!(of("IFCCOLUMN", "col-1").as_deref(), Some("C1"));
    assert_eq!(of("IFCBEAM", "bem-2").as_deref(), Some("B7"));
    assert_eq!(of("IFCCOLUMN", "col-2"), None);
    assert_eq!(of("IFCOPENINGELEMENT", &own), None);
}

#[test]
fn the_bars_lie_in_the_concrete_of_the_file() {
    for name in ["house-a", "house-b"] {
        let (p, list, options) = house(name);
        let bytes = export(&p, &options).unwrap();
        let m = ifc::from_step_bytes(&bytes).unwrap();
        let solids = concrete(&m);
        let mut out: Vec<String> = Vec::new();
        let mut parts: BTreeSet<&str> = BTreeSet::new();
        let bars = read(&m);
        assert_eq!(bars.len() as u64, list.summary.bars, "{name}");
        for bar in &bars {
            parts.insert(bar.name.split('-').next().unwrap());
            let points = bar.middle.windows(2).flat_map(|w| {
                let n = (far(w[0], w[1]) / 20.0).ceil().max(1.0) as u32;
                let (a, v) = (w[0], sub(w[1], w[0]));
                let on = move |i: u32| {
                    let t = f64::from(i) / f64::from(n);
                    [0, 1, 2].map(|k| a[k] + v[k] * t)
                };
                (0..=n).map(on)
            });
            let bare = |q: &P3| !solids.iter().any(|s| s.has(*q));
            if let Some(q) = points.into_iter().find(bare) {
                out.push(format!("{} {q:?}", bar.name));
            }
        }
        // Those of the floor on the ground are among them, where there is one.
        assert_eq!(
            parts.contains("lvl"),
            name == "house-a",
            "{name}: {parts:?}"
        );
        assert!(
            out.is_empty(),
            "{name}: {} of {}: {out:#?}",
            out.len(),
            bars.len()
        );
    }
}
