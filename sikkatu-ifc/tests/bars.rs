// SPDX-License-Identifier: AGPL-3.0-or-later
//! The bars of the samples lie in the concrete of their IFC (PR 5.3): whoever opens the model
//! beside the list of bars finds none that sticks out of a part. The check `bars` knows the
//! concrete by a reckoning of its own; here it is read back from the file.

use std::fs;
use std::path::PathBuf;

use ifc::{Entity, Model, Value};
use sikkatu_ifc::{export, IfcOptions};
use sikkatu_model::rebar::Rebar;
use sikkatu_model::{from_json_str, FootingKind, Project};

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

#[test]
fn the_bars_lie_in_the_concrete_of_the_file() {
    for name in ["house-a", "house-b"] {
        let p: Project = sample(&format!("fixtures/{name}/project.json"), |t| {
            from_json_str(t).unwrap()
        });
        let bars: Rebar = sample(&format!("design/{name}.rebar.json"), |t| {
            serde_json::from_str(t).unwrap()
        });
        let bytes = export(&p, &IfcOptions::default()).unwrap();
        let m = ifc::from_step_bytes(&bytes).unwrap();
        let solids = concrete(&m);
        // The floor on the ground of a house without a raft is not in the file yet: its bars
        // come with it (PR 5.6).
        let footings = p.structure.footings.iter();
        let raft = footings.clone().any(|f| f.kind == FootingKind::Raft);
        let floor = |q: P3| !raft && (-120.0..=0.0).contains(&q[2]);
        let mut out: Vec<String> = Vec::new();
        let mut seen = 0;
        for s in bars.sets.iter().filter(|s| !s.part().starts_with("lvl")) {
            let position = bars.position(s.pos).unwrap();
            for i in 0..s.places_mm.len() {
                let axis = s.axis(position, i);
                let points = axis.windows(2).flat_map(|w| {
                    let long = dot(sub(w[1], w[0]), sub(w[1], w[0])).sqrt();
                    let n = (long / 20.0).ceil().max(1.0) as u32;
                    let (a, v) = (w[0], sub(w[1], w[0]));
                    let on = move |i: u32| {
                        let t = f64::from(i) / f64::from(n);
                        [0, 1, 2].map(|k| a[k] + v[k] * t)
                    };
                    (0..=n).map(on)
                });
                seen += 1;
                let bare = |q: &P3| !floor(*q) && !solids.iter().any(|s| s.has(*q));
                if let Some(q) = points.into_iter().find(bare) {
                    out.push(format!("{}.b{} {q:?}", s.part(), s.first() + i as u32));
                }
            }
        }
        assert!(seen > 2000, "{name}: {seen} bars");
        assert!(out.is_empty(), "{name}: {} of {seen}: {out:#?}", out.len());
    }
}
