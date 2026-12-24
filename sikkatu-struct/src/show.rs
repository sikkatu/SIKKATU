// SPDX-License-Identifier: AGPL-3.0-or-later
//! The loads of a project as `out/model.loads.json` holds them for a program that draws
//! them (PR 4.3, `sikkatu_model::loads_file`): the points of every load in space, what lies
//! on roofs and stairs, the way down to the ground and what goes through each part.
//!
//! The way down is by the levers. Where the house has been analysed its piles carry what the
//! analysis says (PR 4.8), so that a person never sees two numbers for one pile.

use std::collections::BTreeMap;

use serde::Deserialize;
use sikkatu_model::lang::num;
use sikkatu_model::lang::{object, ByLang, TextFile};
use sikkatu_model::loads_file::{
    version_of, CaseOf, CombinationOf, ElementOf, LoadOf, LoadShape, LoadsFile, ModelFile, PassOf,
    ProjectOf, SurfaceOf, Units, BASE, FORMAT, ROOF,
};
use sikkatu_model::units::poly;
use sikkatu_model::{
    BeamKind, FootingKind, Level, Load, LoadCase, LoadNature, LoadValue, LoadWhat, LvlId, Project,
    Real, RoomKind, SlabKind, Xy, Xyz,
};
use sikkatu_norms::ends::Ends;
use sikkatu_norms::{CaseSpec, Combination, Duration, LimitState, NormPackage};

use crate::cases::{kind_key, lying, OPENING};
use crate::down::way_down;
use crate::drawn::RunOf;
use crate::frame::Frame;

/// The words for the kinds of loads (`data/texts_<lang>.json`, object `load_names`).
#[derive(Deserialize)]
#[serde(transparent)]
struct Names(BTreeMap<LoadWhat, String>);

fn names() -> &'static BTreeMap<LoadWhat, String> {
    static T: ByLang<Names> = ByLang::new();
    &object::<Names>(TextFile::Texts, "load_names", &T).0
}

pub(crate) fn case_of(c: &LoadCase) -> CaseOf {
    CaseOf {
        id: c.id.clone(),
        name: c.name.clone(),
        nature: c.nature,
        gamma_f: c.gamma_f,
        source: c.source.clone(),
        long_share: c.long_share,
        instead_of: c.instead_of.clone(),
        total_kn: c.total_kn,
        total_t: c.total_t,
        values: c.values.clone(),
    }
}

/// The words for a combination (object `combination_names`).
#[derive(Deserialize)]
struct Combined {
    strength: String,
    strength_long: String,
    sag: String,
    sag_long: String,
    /// All that always lies there.
    house: String,
    /// A case that is there in part.
    part: String,
}

/// The combinations of the loads with their factors by the cases, named by what is in them:
/// `Strength: the weight of the house + people and furniture + work on the roof (90 %)`.
pub(crate) fn combinations(norms: &dyn NormPackage, cases: &[LoadCase]) -> Vec<CombinationOf> {
    static T: ByLang<Combined> = ByLang::new();
    let t = object(TextFile::Texts, "combination_names", &T);
    let specs: Vec<CaseSpec> = cases.iter().map(CaseSpec::from).collect();
    let one = |c: Combination| {
        let factor = |id| c.terms.iter().find(|t| &t.0 == id).map_or(0.0, |t| t.1);
        let factors: Vec<f64> = cases.iter().map(|x| factor(&x.id)).collect();
        let strength = c.state == LimitState::Uls;
        // What is there of each case that may be absent, the leading one first.
        let short = cases.iter().zip(&factors);
        let short = short.filter(|(x, f)| x.nature != LoadNature::Permanent && **f != 0.0);
        let mut there: Vec<(f64, String)> = short
            .map(|(x, f)| (f / if strength { x.gamma_f.0 } else { 1.0 }, small(&x.name)))
            .collect();
        there.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut what = t.house.clone();
        for (share, name) in there {
            let pct = (share * 100.0).round();
            what.push_str(" + ");
            what.push_str(&if pct == 100.0 {
                name
            } else {
                t.part.replace("{case}", &name).replace("{pct}", &num(pct))
            });
        }
        let name = match (strength, c.duration) {
            (true, Duration::Full) => &t.strength,
            (true, Duration::Long) => &t.strength_long,
            (false, Duration::Full) => &t.sag,
            (false, Duration::Long) => &t.sag_long,
        };
        let total = cases.iter().zip(&factors).map(|(x, f)| f * x.total_kn.0);
        CombinationOf {
            name: name.replace("{what}", &what),
            total_kn: round(total.sum(), 10.0),
            factors: factors.iter().map(|f| Real(*f)).collect(),
            state: if strength { "ULS" } else { "SLS" }.to_string(),
            duration: match c.duration {
                Duration::Full => "full",
                Duration::Long => "long",
            }
            .to_string(),
            id: c.id,
        }
    };
    norms.combinations(&specs).into_iter().map(one).collect()
}

/// A name inside a sentence.
fn small(name: &str) -> String {
    let mut c = name.chars();
    let first = c.next().map(|c| c.to_lowercase().to_string());
    first.unwrap_or_default() + c.as_str()
}

/// Where a part of the frame is: the labels of the axes and the part of the house.
pub(crate) struct Place {
    pub axes: Option<String>,
    pub storey: String,
}

/// The places of the parts of the frame by their ids.
pub(crate) fn places(p: &Project, guid: &dyn Fn(&str) -> String) -> BTreeMap<String, Place> {
    let st = &p.structure;
    let floor = |level: &LvlId| guid(level.as_str());
    let mut out = BTreeMap::new();
    let mut add = |id: &str, axes: Option<String>, storey: String| {
        out.insert(id.to_string(), Place { axes, storey });
    };
    for c in &st.columns {
        // The storey of its foot, which is below the floor when it stands on a cap.
        let below = |l: &&Level| l.elevation_mm.0 < c.bottom_z_mm.0 + l.height_mm.0 / 2;
        let storeys = || p.levels.iter();
        let stands = storeys().filter(below).max_by_key(|l| l.elevation_mm.0);
        let level = stands.or_else(|| storeys().min_by_key(|l| l.elevation_mm.0));
        let storey = level.map_or(BASE.to_string(), |l| floor(&l.id));
        add(c.id.as_str(), Some(p.axes_at(&c.node)), storey);
    }
    for b in &st.beams {
        let storey = match b.kind {
            BeamKind::Roof => ROOF.to_string(),
            BeamKind::Floor | BeamKind::Lintel => floor(&b.level),
        };
        add(b.id.as_str(), Some(p.axes_from(&b.a, &b.b)), storey);
    }
    let over = |contour: &[Xy]| {
        let (xs, ys) = (
            contour.iter().map(|q| q.0 .0),
            contour.iter().map(|q| q.1 .0),
        );
        let lo = [xs.clone().min()?, ys.clone().min()?];
        p.axes_over(lo, [xs.max()?, ys.max()?])
    };
    for s in &st.slabs {
        let storey = match s.kind {
            SlabKind::Roof => ROOF.to_string(),
            SlabKind::Floor => floor(&s.level),
        };
        add(s.id.as_str(), over(&s.contour), storey);
    }
    // A pile and its cap are where the column over them is.
    let of_column = |id| st.columns.iter().find(|c| &c.id == id);
    let under = |cap: &str| {
        let piles = st.piles.iter().filter(|q| q.cap.as_str() == cap);
        let mut columns = piles.filter_map(|q| of_column(q.column.as_ref()?));
        columns.next().map(|c| p.axes_at(&c.node))
    };
    for f in &st.footings {
        let id = f.id.as_str();
        let axes = match (f.kind, &f.a, &f.b) {
            (FootingKind::GradeBeam, Some(a), Some(b)) => Some(p.axes_from(a, b)),
            (FootingKind::PileCap, ..) if under(id).is_some() => under(id),
            _ => f.contour.as_deref().and_then(over),
        };
        add(id, axes, BASE.to_string());
    }
    for q in &st.piles {
        let at = [q.x_mm.0, q.y_mm.0];
        let column = q.column.as_ref().and_then(of_column);
        let axes = column.map(|c| p.axes_at(&c.node));
        let axes = axes.or_else(|| p.axes_over(at, at));
        add(q.id.as_str(), axes, BASE.to_string());
    }
    out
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

/// What a pile carries by an analysis: by the cases, and at most.
struct Carries {
    kn: Vec<Real>,
    most_kn: Real,
}

/// The piles of an analysis by their ids; empty when it is not of the loads of the project.
fn carried(p: &Project, run: &RunOf) -> BTreeMap<String, Carries> {
    let norms = sikkatu_norms::package(p.meta.norm_package.as_str());
    let ends = norms.and_then(|n| Ends::new(&p.loads.cases, &run.forces.rows, n));
    let Some(ends) = ends else {
        return BTreeMap::new();
    };
    let most = |id| run.results.piles.iter().find(|q| &q.id == id);
    let piles = run.forces.piles.iter().filter_map(|q| {
        let up: Vec<f64> = q.up.iter().map(|v| v.0).collect();
        let carries = Carries {
            kn: ends.whole(&up).into_iter().map(kn).collect(),
            most_kn: most(&q.id)?.kn,
        };
        Some((q.id.to_string(), carries))
    });
    piles.collect()
}

/// The loads of `p` for the model file `model`, whose elements `guid` names by their ids, with
/// its piles by the analysis `run` where there is one. `None` for a project without loads.
pub fn loads_file(
    p: &Project,
    model: ModelFile,
    guid: &dyn Fn(&str) -> String,
    run: Option<&RunOf>,
) -> Option<LoadsFile> {
    if p.loads.cases.is_empty() {
        return None;
    }
    let piles = run.map_or(BTreeMap::new(), |r| carried(p, r));
    let f = Frame::new(p);
    let tops: BTreeMap<&str, i64> = f
        .plates
        .iter()
        .map(|s| (s.id.as_str(), s.top))
        .chain(f.bars.iter().map(|b| (b.id.as_str(), b.top)))
        .chain(f.posts.iter().map(|c| (c.id.as_str(), c.top)))
        .collect();
    let places = places(p, guid);
    // A load from a roof, or of a thing that stands on it, belongs to the roof, on whatever
    // it lies.
    let things = p.design_settings.things();
    let on_top = |id: &str| things.iter().any(|t| t.on_roof && t.id.as_str() == id);
    let roof = |id: &str| p.arch.roofs.iter().any(|r| r.id.as_str() == id) || on_top(id);
    let storey = |l: &Load| match l.from() {
        Some(id) if roof(id) => ROOF.to_string(),
        _ => places
            .get(l.on())
            .map_or(String::new(), |q| q.storey.clone()),
    };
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
                storey: storey(l),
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
        let stair = p.arch.stairs.iter().find(|t| t.id.as_str() == s.on);
        Some(SurfaceOf {
            case: case.id.clone(),
            what: s.what,
            on: guid(&s.on),
            storey: stair.map_or(ROOF.to_string(), |t| guid(t.from.as_str())),
            points: s.points,
            kpa: round(s.kpa, 1000.0),
            kn: kn(s.kpa * area),
            values: made_with(p, &case.values, s.what, "", Some(&s.on)),
        })
    });
    let way = way_down(p, &p.loads);
    let by_levers = |v: &[f64]| -> Vec<Real> { v.iter().map(|v| kn(*v)).collect() };
    let passes = way.passes.iter().map(|x| PassOf {
        from: guid(&x.from),
        to: guid(&x.to),
        at: Xyz::new(x.at[0], x.at[1], x.at[2]),
        kn: match piles.get(&x.to) {
            Some(q) => q.kn.clone(),
            None => by_levers(&x.kn),
        },
    });
    let elements = way.through.iter().map(|(id, v)| {
        let pile = p.structure.piles.iter().find(|q| q.id.as_str() == id);
        let place = places.get(id);
        let carries = piles.get(id);
        let element = ElementOf {
            id: id.clone(),
            axes: place.and_then(|q| q.axes.clone()),
            storey: place.map_or(String::new(), |q| q.storey.clone()),
            kn: carries.map_or_else(|| by_levers(v), |q| q.kn.clone()),
            allow_kn: pile.and_then(|q| q.allow_kn),
            most_kn: carries.map(|q| q.most_kn),
        };
        (guid(id), element)
    });
    let norms = sikkatu_norms::package(p.meta.norm_package.as_str());
    let combinations = norms.map_or(Vec::new(), |n| combinations(n, &p.loads.cases));
    let used = |w: &LoadWhat| {
        let of_frame = p.loads.cases.iter().flat_map(|c| &c.loads);
        of_frame.into_iter().any(|l| l.what() == *w)
    };
    Some(LoadsFile {
        format: FORMAT.into(),
        version: version_of(&p.loads.cases),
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
        cases: p.loads.cases.iter().map(case_of).collect(),
        combinations,
        loads,
        surfaces: surfaces.collect(),
        passes: passes.collect(),
        elements: elements.collect(),
        run: run.filter(|_| !piles.is_empty()).map(|r| r.run.to_string()),
    })
}
