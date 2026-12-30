// SPDX-License-Identifier: AGPL-3.0-or-later
//! The bars of the design and the floor on the ground (PR 5.6).
//!
//! Every bar of `rebar.json` is an `IfcReinforcingBar`, a part of the element it lies in, and so
//! placed against that. Bars cut and bent alike are one position: an `IfcReinforcingBarType` with
//! the thickness, the length, the shape and its sizes, the record for a bending machine, and the
//! body all of them share (S-IFC: a file a quarter smaller, that opens as fast). A bar turns
//! round the mandrel in an arc, as it is bent: its axis is lines and arcs.
//!
//! What IFC4 has taken from a bar and given to its type and its material, the thickness, the
//! length and the grade of the steel, stays empty on the bar.

use std::collections::BTreeMap;

use sikkatu_model::rebar::{BarSet, BarShape, Position, Role};

use super::*;

/// The bars of a house as they go into its file.
#[derive(Clone, Debug, PartialEq)]
pub struct Bars {
    pub list: sikkatu_model::rebar::Rebar,
    /// The grade in the shops and the class: of the bars that carry, and of the stirrups.
    pub steel: [[String; 2]; 2],
    /// What a bending machine reads of each position (BVBS), by their order.
    pub records: Vec<String>,
}

/// The mass of steel, kg/m3, and the class whose bars have no ribs.
const STEEL: f64 = 7850.0;
const PLAIN: &str = "A240";

/// Where something lies and which way its axes go.
#[derive(Clone, Copy, Debug)]
struct Frame {
    at: [f64; 3],
    axes: [[f64; 3]; 3],
}

impl Frame {
    /// The same place and the same axes, seen from this one.
    fn seen(&self, at: [f64; 3], axes: [[f64; 3]; 2]) -> ([f64; 3], [[f64; 3]; 2]) {
        let turned = |v: [f64; 3]| self.axes.map(|a| dot3(a, v));
        let short = |v: f64, by: f64| (v * by).round() / by + 0.0;
        let place = turned(sub3(at, self.at)).map(|v| short(v, 1e3));
        (place, axes.map(|a| turned(a).map(|v| short(v, 1e9))))
    }
}

/// The way of a shape as the file names it.
fn shape_code(s: BarShape) -> &'static str {
    match s {
        BarShape::Straight => "straight",
        BarShape::Leg => "leg",
        BarShape::TwoLegs => "two_legs",
        BarShape::Ring => "ring",
        BarShape::Bent => "bent",
    }
}

/// The name of a role as `rebar.json` has it.
fn role_name(r: Role) -> String {
    let v = serde_json::to_value(r).unwrap_or_default();
    v.as_str().unwrap_or_default().to_string()
}

/// Whether bars of a position go into the file.
pub(crate) fn goes(rebar: Rebar, p: &Position) -> bool {
    match rebar {
        Rebar::Full => true,
        Rebar::Main => !p.ties,
        Rebar::None => false,
    }
}

/// The sets of `bars` that go into the file, each with its position.
pub(crate) fn going(rebar: Rebar, bars: &Bars) -> impl Iterator<Item = (&BarSet, &Position)> {
    let sets = bars.list.sets.iter();
    let sets = sets.filter_map(|s| Some((s, bars.list.position(s.pos)?)));
    sets.filter(move |(_, p)| goes(rebar, p))
}

/// The id of the bar `i` of a set.
pub(crate) fn bar_id(s: &BarSet, i: usize) -> String {
    format!("{}.b{}", s.part(), s.first() as usize + i)
}

/// The middle of a bar with its corners round: straight parts and arcs by three points.
pub(crate) fn rounded(p: &Position) -> (Vec<[f64; 3]>, Vec<Vec<i64>>) {
    let at: Vec<[f64; 3]> = p.axis_mm.iter().map(|q| q.map(|v| v.0)).collect();
    let r = p.mandrel_mm.map_or(0.0, |m| (m.0 + p.d_mm as f64) / 2.0);
    let short = |v: [f64; 3]| v.map(|v| (v * 1e4).round() / 1e4 + 0.0);
    let on = |a: [f64; 3], w: [f64; 3], t: f64| [0, 1, 2].map(|k| a[k] + w[k] * t);
    let mut points = vec![short(at[0])];
    let mut parts: Vec<Vec<i64>> = Vec::new();
    // Two turns may follow each other with nothing straight between them.
    let apart = |a: [f64; 3], b: [f64; 3]| length3(sub3(b, a)) > 1e-2;
    for i in 1..at.len() {
        let last = i + 1 == at.len();
        let turn = (!last && r > 0.0).then(|| {
            let (a, b) = (unit(sub3(at[i - 1], at[i])), unit(sub3(at[i + 1], at[i])));
            // Half of the angle between the two ways from the corner.
            let c = dot3(a, b).clamp(-1.0, 1.0);
            let (half_cos, half_sin) = (((1.0 + c) / 2.0).sqrt(), ((1.0 - c) / 2.0).sqrt());
            let far = r * half_cos / half_sin.max(1e-9);
            let middle = unit([0, 1, 2].map(|k| a[k] + b[k]));
            let deep = r / half_sin.max(1e-9) - r;
            (
                on(at[i], a, far),
                on(at[i], middle, deep),
                on(at[i], b, far),
                c,
            )
        });
        // One that does not turn there goes on.
        let turn = turn.filter(|t| t.3 > -1.0 + 1e-9);
        let next = turn.map_or(at[i], |t| t.0);
        if apart(points[points.len() - 1], next) {
            let from = points.len() as i64;
            points.push(short(next));
            parts.push(vec![from, from + 1]);
        }
        if let Some((_, middle, end, _)) = turn {
            let from = points.len() as i64;
            points.extend([short(middle), short(end)]);
            parts.push(vec![from, from + 1, from + 2]);
        }
    }
    (points, parts)
}

impl Writer<'_> {
    /// The place and the axes of a placement in the project.
    fn frame(&self, placement: EntityId) -> Option<Frame> {
        let e = self.m.get(placement)?;
        let own = self.m.get(e.reference(1)?)?;
        let list = |id: Option<EntityId>| -> Option<[f64; 3]> {
            let v = self.m.get(id?)?.attribute(0)?.as_list()?;
            let at = |k: usize| v.get(k).and_then(Value::as_f64).unwrap_or(0.0);
            Some([at(0), at(1), at(2)])
        };
        let at = list(own.reference(0))?;
        let z = unit(list(own.reference(1)).unwrap_or(UP));
        let x = list(own.reference(2)).unwrap_or(X);
        let x = unit(sub3(x, scale(z, dot3(x, z))));
        let axes = [x, cross3(z, x), z];
        let Some(under) = e.reference(0) else {
            return Some(Frame { at, axes });
        };
        let on = self.frame(under)?;
        let out =
            |v: [f64; 3]| [0, 1, 2].map(|k| (0..3).map(|i| on.axes[i][k] * v[i]).sum::<f64>());
        let place = out(at);
        Some(Frame {
            at: [0, 1, 2].map(|k| on.at[k] + place[k]),
            axes: axes.map(out),
        })
    }

    /// The bars, each a part of its element.
    pub(super) fn bars(&mut self, rebar: Rebar, bars: &Bars) {
        let mut types: BTreeMap<u32, (EntityId, EntityId, Vec<EntityId>)> = BTreeMap::new();
        let mut parts: BTreeMap<&str, Vec<EntityId>> = BTreeMap::new();
        let mut frames: BTreeMap<&str, (EntityId, EntityId, Frame)> = BTreeMap::new();
        let mut of_steel: [Vec<EntityId>; 2] = Default::default();
        let mut same = None;
        for (s, p) in going(rebar, bars) {
            let part = s.part();
            if !frames.contains_key(part) {
                let host = self.made.get(part).copied();
                let place = host.and_then(|e| self.m.get(e)?.reference(5));
                let frame = place.and_then(|q| self.frame(q));
                let Some((host, (place, frame))) = host.zip(place.zip(frame)) else {
                    self.fail(format!("{}: nothing to lie in", s.id));
                    return;
                };
                frames.insert(part, (host, place, frame));
            }
            let (_, place, frame) = frames[part];
            let ty = types.entry(s.pos).or_insert_with(|| {
                let (ty, map) = self.bar_type(p, bars);
                of_steel[usize::from(p.ties)].push(ty);
                (ty, map, Vec::new())
            });
            let map = ty.1;
            let target = *same.get_or_insert_with(|| {
                self.ent(
                    "IfcCartesianTransformationOperator3D",
                    vec![("LocalOrigin", r(self.origin))],
                )
            });
            let of = |q: &sikkatu_model::rebar::Point| q.map(|v| v.0);
            let (x, y) = (of(&s.x), of(&s.y));
            let axes = [cross3(x, y), x];
            let pos = s.pos.to_string();
            let set = CommonSet::new(
                "SKT_Rebar",
                vec![
                    ("Position", Prop::Label(pos.clone())),
                    ("Role", Prop::Label(role_name(s.role))),
                ],
            );
            for (i, far) in s.places_mm.iter().enumerate() {
                let along = of(&s.along);
                let at = of(&s.at_mm);
                let at = [0, 1, 2].map(|k| at[k] + far.0 * along[k]);
                let (at, [z, x]) = frame.seen(at, axes);
                let own = (z != UP || x != X).then_some((z, x));
                let own = self.place(Some(place), at, own.map(|a| a.0), own.map(|a| a.1));
                let item = self.ent(
                    "IfcMappedItem",
                    vec![("MappingSource", r(map)), ("MappingTarget", r(target))],
                );
                let body = self.rep(self.body_ctx, "Body", "MappedRepresentation", &[item]);
                let shape = self.shape(&[body]);
                let id = bar_id(s, i);
                let bar = self.ent(
                    "IfcReinforcingBar",
                    vec![
                        ("GlobalId", t(&self.gid(&[&id]))),
                        ("Name", t(&id)),
                        ("ObjectPlacement", r(own)),
                        ("Representation", r(shape)),
                        ("Tag", t(&pos)),
                        ("PredefinedType", en(kind_of(p))),
                    ],
                );
                parts.entry(part).or_default().push(bar);
                of_steel[usize::from(p.ties)].push(bar);
                self.common(set.clone(), bar);
                if let Some(of) = types.get_mut(&s.pos) {
                    of.2.push(bar);
                }
            }
        }
        for (part, all) in parts {
            let host = frames[part].0;
            self.rel_aggregates(&format!("{part} bars"), host, &all);
        }
        for (pos, (ty, _, all)) in types {
            self.ent(
                "IfcRelDefinesByType",
                vec![
                    ("GlobalId", t(&self.gid(&["type", "bar", &pos.to_string()]))),
                    ("RelatedObjects", refs(&all)),
                    ("RelatingType", r(ty)),
                ],
            );
        }
        for (k, all) in of_steel.iter().enumerate().filter(|(_, v)| !v.is_empty()) {
            let steel = self.steel(&bars.steel[k]);
            let key = format!("steel {}", bars.steel[k][0]);
            for e in all {
                self.associate(key.clone(), steel, *e);
            }
        }
    }

    /// The steel of bars: that of the model where it is the same.
    fn steel(&mut self, [grade, class]: &[String; 2]) -> EntityId {
        let mut own = self.p.lib.materials.iter();
        let own = own.find(|m| &m.grade == grade && &m.norm_class == class);
        if let Some(e) = own.and_then(|m| self.material(&m.id)) {
            return e;
        }
        let key = format!("steel {grade}");
        if let Some(e) = self.materials.get(&key) {
            return *e;
        }
        let e = self.ent(
            "IfcMaterial",
            vec![
                ("Name", t(grade)),
                ("Description", t(class)),
                ("Category", t("steel")),
            ],
        );
        let density = self.ent(
            "IfcPropertySingleValue",
            vec![
                ("Name", t("MassDensity")),
                ("NominalValue", typed("IFCMASSDENSITYMEASURE", f(STEEL))),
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
        self.materials.insert(key, e);
        e
    }

    /// The type of a position, with the body of its bars.
    fn bar_type(&mut self, p: &Position, bars: &Bars) -> (EntityId, EntityId) {
        let (points, ways) = rounded(p);
        let line = match points.as_slice() {
            [a, b] => {
                let ends = [self.point3(*a), self.point3(*b)];
                self.ent("IfcPolyline", vec![("Points", refs(&ends))])
            }
            _ => {
                let place = |q: &[f64; 3]| Value::List(q.iter().map(|v| f(*v)).collect());
                let all = Value::List(points.iter().map(place).collect());
                let list = self.ent("IfcCartesianPointList3D", vec![("CoordList", all)]);
                let part = |w: &Vec<i64>| {
                    let of = if w.len() == 3 {
                        "IFCARCINDEX"
                    } else {
                        "IFCLINEINDEX"
                    };
                    typed(
                        of,
                        Value::List(w.iter().map(|i| Value::Integer(*i)).collect()),
                    )
                };
                let segments = Value::List(ways.iter().map(part).collect());
                self.ent(
                    "IfcIndexedPolyCurve",
                    vec![
                        ("Points", r(list)),
                        ("Segments", segments),
                        ("SelfIntersect", Value::Bool(false)),
                    ],
                )
            }
        };
        let d = p.d_mm as f64;
        let solid = self.ent(
            "IfcSweptDiskSolid",
            vec![("Directrix", r(line)), ("Radius", f(d / 2.0))],
        );
        let body = self.rep(self.body_ctx, "Body", "AdvancedSweptSolid", &[solid]);
        let map = self.ent(
            "IfcRepresentationMap",
            vec![
                ("MappingOrigin", r(self.ident)),
                ("MappedRepresentation", r(body)),
            ],
        );
        let pos = p.pos.to_string();
        let prop = |w: &mut Self, name: &str, value: Value| {
            w.ent(
                "IfcPropertySingleValue",
                vec![("Name", t(name)), ("NominalValue", value)],
            )
        };
        let mut props = vec![prop(self, "Position", typed("IFCLABEL", t(&pos)))];
        if let Some(m) = &p.mandrel_mm {
            let value = typed("IFCPOSITIVELENGTHMEASURE", f(m.0));
            props.push(prop(self, "Mandrel", value));
        }
        let record = (p.pos as usize)
            .checked_sub(1)
            .and_then(|i| bars.records.get(i));
        if let Some(line) = record {
            props.push(prop(self, "BVBS", typed("IFCTEXT", t(line))));
        }
        let own = self.ent(
            "IfcPropertySet",
            vec![
                ("GlobalId", t(&self.gid(&["pset", "bar", &pos]))),
                ("Name", t("SKT_Rebar")),
                ("HasProperties", refs(&props)),
            ],
        );
        // Of all the bars of the position in the house.
        let long = mm(p.length_mm) * f64::from(p.n);
        let count = self.ent(
            "IfcQuantityCount",
            vec![("Name", t("Count")), ("CountValue", f(f64::from(p.n)))],
        );
        let length = self.ent(
            "IfcQuantityLength",
            vec![("Name", t("Length")), ("LengthValue", f(long))],
        );
        let weight = self.ent(
            "IfcQuantityWeight",
            vec![("Name", t("Weight")), ("WeightValue", f(p.kg.0))],
        );
        let amounts = self.ent(
            "IfcElementQuantity",
            vec![
                ("GlobalId", t(&self.gid(&["quantities", "bar", &pos]))),
                ("Name", t("Qto_ReinforcingElementBaseQuantities")),
                ("MethodOfMeasurement", t("BaseQuantities")),
                ("Quantities", refs(&[count, length, weight])),
            ],
        );
        let sizes = p.sides_mm.iter();
        let sizes = sizes.map(|v| typed("IFCLENGTHMEASURE", f(mm(*v))));
        // Square metres, to a tenth of a square millimetre.
        let area = (core::f64::consts::PI * d * d / 4.0 * 10.0).round() / 1e7;
        let plain = p.ties && bars.steel[1][1] == PLAIN;
        let ty = self.ent(
            "IfcReinforcingBarType",
            vec![
                ("GlobalId", t(&self.gid(&["bar", &pos]))),
                ("Name", t(&pos)),
                ("HasPropertySets", refs(&[own, amounts])),
                ("RepresentationMaps", refs(&[map])),
                ("Tag", t(&pos)),
                ("PredefinedType", en(kind_of(p))),
                ("NominalDiameter", f(d)),
                ("CrossSectionArea", f(area)),
                ("BarLength", f(mm(p.length_mm))),
                ("BarSurface", en(if plain { "PLAIN" } else { "TEXTURED" })),
                ("BendingShapeCode", t(shape_code(p.shape))),
                ("BendingParameters", Value::List(sizes.collect())),
            ],
        );
        (ty, map)
    }

    /// The floor on the ground: the slab the bars of the lowest storey lie in.
    pub(super) fn ground(&mut self, thick_mm: i64) {
        let Some(floor) = sikkatu_model::extent::ground_floor(self.p, thick_mm) else {
            return;
        };
        let id = floor.level.as_str();
        let Some((pl, elevation)) = self.storey(id) else {
            return;
        };
        let place = self.place(
            Some(pl),
            [0.0, 0.0, mm(floor.top_mm - elevation)],
            None,
            None,
        );
        let ring = |c: &[(i64, i64)]| -> Vec<[f64; 2]> {
            c.iter().map(|&(x, y)| [mm(x), mm(y)]).collect()
        };
        let mut solids = Vec::new();
        for (outer, holes, thick) in &floor.parts {
            let holes: Vec<Vec<[f64; 2]>> = holes.iter().map(|h| ring(h)).collect();
            let profile = self.outline(&ring(outer), &holes);
            let low = self.axis([0.0, 0.0, -mm(*thick)], None, None);
            solids.push(self.extrude(profile, mm(*thick), Some(low)));
        }
        let body = self.body(&solids);
        let (key, own) = (map::ground_key(&floor.level), map::ground_id(&floor.level));
        let mut draft = OccurrenceDraft::new().name(id).placement(place);
        if let Some(mark) = self.marks.and_then(|m| m.get(&own)) {
            draft = draft.tag(mark);
        }
        let e = self.occurrence(
            table::IFCSLAB,
            &self.gid(&[&key[0], &key[1]]),
            "BASESLAB",
            draft.representation(body),
        );
        self.skt_element(&own, None, e);
        // It is of the concrete of the foundation.
        let of = self
            .p
            .structure
            .footings
            .first()
            .map(|f| f.material.clone());
        if let Some(of) = of {
            self.associate_material(&of, e);
        }
        self.common(
            CommonSet::new(
                "Pset_SlabCommon",
                vec![
                    ("IsExternal", Prop::Bool(false)),
                    ("LoadBearing", Prop::Bool(false)),
                ],
            ),
            e,
        );
        self.contain(id, e);
        self.made.insert(id.to_string(), e);
    }
}

/// A stirrup is a ligature, any other bar a main one.
fn kind_of(p: &Position) -> &'static str {
    if p.ties {
        "LIGATURE"
    } else {
        "MAIN"
    }
}
