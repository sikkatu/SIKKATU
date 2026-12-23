// SPDX-License-Identifier: AGPL-3.0-or-later
//! The loads of a project as `out/model.loads.json` holds them for a program that draws
//! them (PR 4.3, `sikkatu_model::loads_file`): the points of every load in space, what lies
//! on roofs and stairs, the way down to the ground and what goes through each part.

use std::collections::BTreeMap;

use serde::Deserialize;
use sikkatu_model::lang::{object, ByLang, TextFile};
use sikkatu_model::loads_file::{
    CaseOf, CombinationOf, ElementOf, LoadOf, LoadShape, LoadsFile, ModelFile, PassOf, ProjectOf,
    SurfaceOf, Units, FORMAT, VERSION,
};
use sikkatu_model::units::poly;
use sikkatu_model::{Load, LoadValue, LoadWhat, Project, Real, RoomKind, Xy, Xyz};
use sikkatu_norms::{CaseSpec, Duration, LimitState};

use crate::cases::{kind_key, lying, OPENING};
use crate::down::way_down;
use crate::frame::Frame;

/// The words for the kinds of loads (`data/texts_<lang>.json`, object `load_names`).
#[derive(Deserialize)]
#[serde(transparent)]
struct Names(BTreeMap<LoadWhat, String>);

fn names() -> &'static BTreeMap<LoadWhat, String> {
    static T: ByLang<Names> = ByLang::new();
    &object::<Names>(TextFile::Texts, "load_names", &T).0
}

fn round(v: f64, places: f64) -> Real {
    // No minus before a zero.
    Real((v * places).round() / places + 0.0)
}

/// Kilonewtons to the hundredth: a kilogram.
fn kn(v: f64) -> Real {
    round(v, 100.0)
}

/// The numbers of a case a load is made with, by their places in `values`: those of its kind
/// that speak of `on`, the part it lies on, of `from`, what it comes from, or of all alike.
fn made_with(
    p: &Project,
    values: &[LoadValue],
    what: LoadWhat,
    on: &str,
    from: Option<&str>,
) -> Vec<usize> {
    let mut of: Vec<String> = Vec::new();
    let st = &p.structure;
    let material = (st.columns.iter().map(|c| (c.id.as_str(), &c.material)))
        .chain(st.beams.iter().map(|b| (b.id.as_str(), &b.material)))
        .chain(st.slabs.iter().map(|s| (s.id.as_str(), &s.material)))
        .chain(st.footings.iter().map(|f| (f.id.as_str(), &f.material)));
    of.extend(material.filter(|x| x.0 == on).map(|x| x.1.to_string()));
    if let Some(id) = from {
        of.push(id.to_string());
        let rooms = p.arch.spaces.iter().filter(|s| s.id.as_str() == id);
        of.extend(rooms.map(|s| kind_key(s.kind)));
        if p.arch.stairs.iter().any(|s| s.id.as_str() == id) {
            of.push(kind_key(RoomKind::Stair));
        }
        let walls = p.arch.walls.iter().filter(|w| w.id.as_str() == id);
        of.extend(walls.map(|w| w.wall_type.to_string()));
        if p.arch.openings.iter().any(|o| o.host.as_str() == id) {
            of.push(OPENING.to_string());
        }
    }
    let speaks = |v: &LoadValue| v.of.is_empty() || v.of.iter().any(|x| of.contains(x));
    let all = values.iter().enumerate();
    all.filter(|(_, v)| v.what == what && speaks(v))
        .map(|(i, _)| i)
        .collect()
}

/// The loads of `p` for the model file `model`, whose elements `guid` names by their ids.
/// `None` for a project without loads.
pub fn loads_file(
    p: &Project,
    model: ModelFile,
    guid: &dyn Fn(&str) -> String,
) -> Option<LoadsFile> {
    if p.loads.cases.is_empty() {
        return None;
    }
    let f = Frame::new(p);
    let tops: BTreeMap<&str, i64> = f
        .plates
        .iter()
        .map(|s| (s.id.as_str(), s.top))
        .chain(f.bars.iter().map(|b| (b.id.as_str(), b.top)))
        .chain(f.posts.iter().map(|c| (c.id.as_str(), c.top)))
        .collect();
    let mut loads = Vec::new();
    for c in &p.loads.cases {
        for l in &c.loads {
            let z = tops.get(l.on()).copied().unwrap_or(0);
            let up = |q: &Xy| Xyz::new(q.0 .0, q.1 .0, z);
            let mut out = LoadOf {
                case: c.id.clone(),
                kind: LoadShape::Point,
                what: l.what(),
                on: guid(l.on()),
                from: l.from().map(guid),
                points: Vec::new(),
                holes: Vec::new(),
                kpa: None,
                kn_m: None,
                kn: kn(l.kn()),
                values: made_with(p, &c.values, l.what(), l.on(), l.from()),
            };
            match l {
                Load::Area {
                    kpa,
                    contour,
                    holes,
                    ..
                } => {
                    out.kind = LoadShape::Area;
                    out.points = contour.iter().map(up).collect();
                    out.holes = holes.iter().map(|h| h.iter().map(up).collect()).collect();
                    out.kpa = Some(*kpa);
                }
                Load::Line { a, b, kn_m, .. } => {
                    out.kind = LoadShape::Line;
                    out.points = vec![up(a), up(b)];
                    out.kn_m = Some(*kn_m);
                }
                Load::Height { on, z_mm, kn_m, .. } => {
                    let post = f.posts.iter().find(|c| &c.id == on);
                    let (x, y) = post.map_or((0, 0), |c| c.at);
                    out.kind = LoadShape::Height;
                    out.points = z_mm.iter().map(|z| Xyz::new(x, y, z.0)).collect();
                    out.kn_m = Some([*kn_m; 2]);
                }
                Load::Point { at, .. } => out.points = vec![up(at)],
            }
            loads.push(out);
        }
    }
    let surfaces = lying(p).into_iter().filter_map(|s| {
        let plan: Vec<Xy> = s.points.iter().map(|q| Xy::new(q.0 .0, q.1 .0)).collect();
        let area = poly(&plan).area() as f64 * 1e-6;
        let case = p.loads.cases.get(s.case)?;
        Some(SurfaceOf {
            case: case.id.clone(),
            what: s.what,
            on: guid(&s.on),
            points: s.points,
            kpa: round(s.kpa, 1000.0),
            kn: kn(s.kpa * area),
            values: made_with(p, &case.values, s.what, "", Some(&s.on)),
        })
    });
    let way = way_down(p, &p.loads);
    let passes = way.passes.iter().map(|x| PassOf {
        from: guid(&x.from),
        to: guid(&x.to),
        at: Xyz::new(x.at[0], x.at[1], x.at[2]),
        kn: x.kn.iter().map(|v| kn(*v)).collect(),
    });
    let elements = way.through.iter().map(|(id, v)| {
        let column = p.structure.columns.iter().find(|c| c.id.as_str() == id);
        let pile = p.structure.piles.iter().find(|q| q.id.as_str() == id);
        let element = ElementOf {
            id: id.clone(),
            axes: column.map(|c| p.axes_at(&c.node)),
            kn: v.iter().map(|v| kn(*v)).collect(),
            allow_kn: pile.and_then(|q| q.allow_kn),
        };
        (guid(id), element)
    });
    let specs: Vec<CaseSpec> = p.loads.cases.iter().map(CaseSpec::from).collect();
    let norms = sikkatu_norms::package(p.meta.norm_package.as_str());
    let combinations = norms.map_or(Vec::new(), |n| n.combinations(&specs));
    let combinations = combinations.into_iter().map(|c| {
        let factor = |id| c.terms.iter().find(|t| &t.0 == id).map_or(0.0, |t| t.1);
        let total = p.loads.cases.iter().map(|x| factor(&x.id) * x.total_kn.0);
        CombinationOf {
            total_kn: round(total.sum(), 10.0),
            factors: specs.iter().map(|x| Real(factor(&x.id))).collect(),
            state: match c.state {
                LimitState::Uls => "ULS",
                LimitState::Sls => "SLS",
            }
            .to_string(),
            duration: match c.duration {
                Duration::Full => "full",
                Duration::Long => "long",
            }
            .to_string(),
            id: c.id,
        }
    });
    let used = |w: &LoadWhat| {
        let of_frame = p.loads.cases.iter().flat_map(|c| &c.loads);
        of_frame.into_iter().any(|l| l.what() == *w)
    };
    Some(LoadsFile {
        format: FORMAT.into(),
        version: VERSION,
        model,
        project: ProjectOf {
            uuid: p.meta.uuid.as_str().to_string(),
            title: p.meta.title.as_str().to_string(),
        },
        language: sikkatu_model::lang::current().tag().to_string(),
        units: Units::default(),
        direction: [0, 0, -1],
        house_t: p.loads.house_t.unwrap_or(Real(0.0)),
        names: names()
            .iter()
            .filter(|(w, _)| used(w))
            .map(|(w, s)| (*w, s.clone()))
            .collect(),
        cases: p
            .loads
            .cases
            .iter()
            .map(|c| CaseOf {
                id: c.id.clone(),
                name: c.name.clone(),
                nature: c.nature,
                gamma_f: c.gamma_f,
                source: c.source.clone(),
                long_share: c.long_share,
                total_kn: c.total_kn,
                total_t: c.total_t,
                values: c.values.clone(),
            })
            .collect(),
        combinations: combinations.collect(),
        loads,
        surfaces: surfaces.collect(),
        passes: passes.collect(),
        elements: elements.collect(),
    })
}
