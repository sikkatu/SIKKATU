// SPDX-License-Identifier: AGPL-3.0-or-later
//! `struct.derive`: the frame and the foundation of a plan, written into the model.
//!
//! An element of the same kind at the same nodes keeps its id, and all of it, when nothing
//! of it changed; a slab where it lies over the old one, a pile by its place in the group
//! of its column. The others get numbers from the counters of the model.
//! `struct.derived_from` holds the hashes of the plan, the grid, the storeys and the
//! boreholes: the check `stale-plan` compares them.
//!
//! Without boreholes the frame is made and the foundation left out: nobody can know
//! where a pile holds. The check `piles` then asks for the report.
//!
//! The sizes and the concrete a person has fixed (`design_settings.sizes`, `.concrete`, PR 5.3)
//! are taken as they are, and the rest is chosen round them ([`crate::sizes`]); [`derive_grown`]
//! gives a frame whose sizes the cycle of design has grown.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use sikkatu_geom::{Poly, Pt};
use sikkatu_model::lang::{num, object, ByLang, TextFile};
use sikkatu_model::mep::HostId;
use sikkatu_model::things::Nowhere;
use sikkatu_model::{
    cmp_ids, content_hash, site_loads_hash, Beam, BeamKind, BemId, BhId, ColId, Column, Fact,
    FixedSize, Footing, FootingKind, FoundationChoice, FoundationKind, FtgId, GrdId, GridDir,
    MatId, Material, MaterialKind, Mm, MopId, Node, Origin, PilId, Pile, Project, Real,
    SchemaVersion, SecId, Section, SectionShape, SizeOf, Slab, SlabKind, SlbId, Source, SpanType,
    StructDerivedFrom, Xy, SCHEMA_VERSION,
};
use sikkatu_norms::country::{CatalogPile, Country};
use sikkatu_norms::pile::Limit;
use sikkatu_norms::NormPackage;

use crate::foundation::{
    as_deep, on_one, shallow_advised, Ask, Bearing, Faced, Foundation, NoFoundation, Post, Why,
};
use crate::loads::{block, down, grade, Load};
use crate::map::{Map, Seg};
use crate::piles::{lengths, Driven};
use crate::rules::{struct_rules, up};
use crate::scheme::Scheme;
use crate::sizes::{
    column_room, mix, mix_name, mixes, parts, Fixed, Grown, NoRoom, Part, Size, SizeRefused, Wanted,
};
use crate::things::homeless;

/// Why there is no frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// The model has no rooms.
    NoPlan,
    /// A beam or a column of the frame stands at a point no two axes cross at.
    OffGrid { x_mm: i64, y_mm: i64 },
    /// The package has no such class of concrete.
    NoClass(String),
    /// No pile of the catalogue holds anything at the depths the report knows.
    NoCapacity,
    /// More than four piles are needed under the columns at these nodes.
    TooManyPiles(Vec<Node>),
    /// The caps of the columns at these nodes, asked for by the user, would run into each
    /// other.
    CapsMeet(Vec<Node>),
    /// The piles of the columns at these nodes would stand too close under a raft.
    PilesMeet(Vec<Node>),
    /// These things of the user have no place in the plan.
    NoPlace(Vec<(String, Nowhere)>),
    /// A size a person has fixed does not go with the plan.
    Size(SizeRefused),
    /// The country does not sell the concrete a person has chosen: what it is, and what there is.
    NoGrade(String, Vec<String>),
}

/// What the piles of the columns nearest to a borehole are.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ZoneOf {
    pub borehole: BhId,
    pub length_mm: i64,
    /// The service load one pile may carry, kN, and what limits it.
    pub allow_kn: f64,
    pub by: Limit,
}

/// What comes down a column and what it stands on.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Under {
    pub column: ColId,
    /// The preliminary service load at the top of the foundation, kN.
    pub load_kn: f64,
    pub piles: usize,
}

/// A size a person has fixed, and the parts of the frame that have it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FixedOn {
    /// As the model has it: a number or a word.
    pub of: String,
    pub on: Vec<String>,
}

/// What was made.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Report {
    pub under: Vec<Under>,
    pub zones: Vec<ZoneOf>,
    /// The pile of the catalogue.
    pub pile: Option<String>,
    /// Columns farther from every borehole than the rules allow.
    pub far: Vec<ColId>,
    /// The page where the report advises a foundation without piles.
    pub shallow_page: Option<u32>,
    pub kept: usize,
    pub made: usize,
    pub gone: usize,
    /// The sizes a person has fixed, in the order of the model.
    pub fixed: Vec<FixedOn>,
    /// Those whose part is there no longer: the model does not have them any more.
    pub dropped: Vec<String>,
    /// Openings for pipes that went with the slab or the cap they were made in.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub openings: Vec<MopId>,
}

/// The texts of the choice (`data/texts_<lang>.json`, object `struct`).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Texts {
    asked_raft: String,
    asked_caps: String,
    both: String,
    asked_weak: String,
    weak: String,
    crowded: String,
    many: String,
    report: String,
    less_caps: String,
    less_raft: String,
    only_caps: String,
}

fn texts() -> &'static Texts {
    static T: ByLang<Texts> = ByLang::new();
    object(TextFile::Texts, "struct", &T)
}

/// The report and the package of norms as what piles carry.
struct Ground<'a> {
    p: &'a Project,
    norms: &'a dyn NormPackage,
    /// The design load by the service load.
    ratio: f64,
}

impl Bearing for Ground<'_> {
    fn lengths(&self, bh: &BhId, pile: &CatalogPile, head_z: i64) -> Vec<Driven> {
        lengths(self.norms, &self.p.geology, bh, pile, head_z, self.ratio)
    }
}

/// Counters of new elements.
struct Ids(BTreeMap<String, u64>);

impl Ids {
    fn take(&mut self, prefix: &str) -> u64 {
        let n = self.0.entry(prefix.to_string()).or_insert(1);
        let id = (*n).max(1);
        *n = id + 1;
        id
    }
}

/// The nodes of the grid by their place.
struct Nodes(
    BTreeMap<i64, Vec<(GrdId, i64, i64)>>,
    BTreeMap<i64, Vec<(GrdId, i64, i64)>>,
);

impl Nodes {
    fn of(p: &Project) -> Nodes {
        let mut n = Nodes(BTreeMap::new(), BTreeMap::new());
        for g in &p.grid {
            let to = match g.dir {
                GridDir::X => &mut n.0,
                GridDir::Y => &mut n.1,
            };
            to.entry(g.pos_mm.0)
                .or_default()
                .push((g.id.clone(), g.from_mm.0, g.to_mm.0));
        }
        n
    }

    fn at(&self, (x, y): (i64, i64)) -> Result<Node, Refused> {
        let of = |m: &BTreeMap<i64, Vec<(GrdId, i64, i64)>>, pos: i64, t: i64| {
            m.get(&pos)?
                .iter()
                .find(|(_, from, to)| *from <= t && t <= *to)
                .map(|g| g.0.clone())
        };
        match (of(&self.0, x, y), of(&self.1, y, x)) {
            (Some(x), Some(y)) => Ok(Node { x, y }),
            _ => Err(Refused::OffGrid { x_mm: x, y_mm: y }),
        }
    }
}

/// The library of the model with what the frame adds.
struct Lib<'a> {
    p: &'a mut Project,
    ids: &'a mut Ids,
    origin: Origin,
}

impl Lib<'_> {
    fn section(&mut self, b: i64, h: i64) -> SecId {
        if let Some(s) = self
            .p
            .lib
            .sections
            .iter()
            .find(|s| s.b_mm.0 == b && s.h_mm.0 == h)
        {
            return s.id.clone();
        }
        let id = SecId::new(self.ids.take("sec"));
        self.p.lib.sections.push(Section {
            id: id.clone(),
            shape: SectionShape::Rect,
            b_mm: Mm(b),
            h_mm: Mm(h),
            origin: Some(self.origin.clone()),
        });
        id
    }

    fn material(&mut self, kind: MaterialKind, grade: &str, class: &str, density: f64) -> MatId {
        if let Some(m) = self.p.lib.materials.iter().find(|m| {
            m.kind == kind
                && m.grade == grade
                && m.norm_class == class
                && m.density_kg_m3.0 == density
        }) {
            return m.id.clone();
        }
        let id = MatId::new(self.ids.take("mat"));
        self.p.lib.materials.push(Material {
            id: id.clone(),
            kind,
            grade: grade.to_string(),
            norm_class: class.to_string(),
            density_kg_m3: Real(density),
            lambda_w_mk: None,
            origin: Some(self.origin.clone()),
        });
        id
    }
}

/// The free height of a column in its sides decides its size where the load does not: the
/// largest distance between two beams of one direction that hold it, twice the part above
/// the last of them.
fn side_of(s: &Scheme, at: (i64, i64), base: i64, top: i64, design_kn: f64, rb_mpa: f64) -> i64 {
    let r = &struct_rules().column;
    let free = [true, false].map(|along_x| {
        let mut z: Vec<i64> = s
            .beams
            .iter()
            .filter(|b| b.seg.along_x == along_x && b.seg.hit(at).is_some())
            .map(|b| b.top_z)
            .chain([base])
            .collect();
        z.sort_unstable();
        z.dedup();
        let last = *z.last().unwrap_or(&base);
        z.windows(2)
            .map(|w| w[1] - w[0])
            .chain([2 * (top - last)])
            .max()
            .unwrap_or(0)
    });
    let slender = free[0].max(free[1]).div_euclid(r.free_height_sides);
    let load = (design_kn * 1000.0 / (r.stress_share * rb_mpa)).sqrt();
    up(slender.max(load.ceil() as i64), r.step_mm).max(r.side_min_mm)
}

fn tenth(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

fn fill(t: &str, with: &[(&str, String)]) -> String {
    with.iter()
        .fold(t.to_string(), |t, (k, v)| t.replace(&format!("{{{k}}}"), v))
}

/// The reason of the choice in plain words.
fn reason(p: &Project, kind: FoundationKind, why: &Why) -> String {
    let t = texts();
    let weak = |t: &str, w: &crate::foundation::WeakGround| {
        let name = p
            .geology
            .boreholes
            .iter()
            .find(|b| b.id == w.bh)
            .and_then(|b| b.label.clone())
            .unwrap_or_else(|| w.bh.to_string());
        fill(
            t,
            &[
                ("bh", name),
                ("top", num(w.top_mm as f64 / 1000.0)),
                ("bottom", num(w.bottom_mm as f64 / 1000.0)),
            ],
        )
    };
    match why {
        Why::Asked { weak: ground, both } => {
            let mut said = match ground {
                _ if kind == FoundationKind::Raft => t.asked_raft.clone(),
                None => t.asked_caps.clone(),
                Some(w) => weak(&t.asked_weak, w),
            };
            if let Some((caps, raft)) = both {
                let both = fill(&t.both, &[("caps", num(*caps)), ("raft", num(*raft))]);
                said = format!("{said} {both}");
            }
            said
        }
        Why::Weak(w) => weak(&t.weak, w),
        Why::Crowded { share, gap_mm } => fill(
            &t.crowded,
            &[
                ("share", format!("{:.0}", share * 100.0)),
                ("gap", gap_mm.map_or("0".into(), |g| g.max(0).to_string())),
            ],
        ),
        Why::ManyPiles => t.many.clone(),
        Why::Report { page } => fill(&t.report, &[("page", page.to_string())]),
        Why::Concrete { raft_m3, .. } if !raft_m3.is_finite() => t.only_caps.clone(),
        Why::Concrete { caps_m3, raft_m3 } => fill(
            if kind == FoundationKind::Raft {
                &t.less_raft
            } else {
                &t.less_caps
            },
            &[("caps", num(*caps_m3)), ("raft", num(*raft_m3))],
        ),
    }
}

/// An element as it is written, without who made it and when.
fn same<T: Serialize>(a: &T, b: &T) -> bool {
    let bare = |x: &T| {
        let mut v = serde_json::to_value(x).unwrap_or_default();
        if let Some(o) = v.as_object_mut() {
            o.remove("origin");
        }
        v
    };
    bare(a) == bare(b)
}

/// The elements of one list: the ids of the old ones by what they are, and the counts.
struct Keep<'a, T> {
    old: Vec<(String, &'a T)>,
    used: BTreeSet<usize>,
}

impl<'a, T: Serialize + Clone> Keep<'a, T> {
    fn new(old: &'a [T], key: impl Fn(&T) -> String) -> Keep<'a, T> {
        Keep {
            old: old.iter().map(|x| (key(x), x)).collect(),
            used: BTreeSet::new(),
        }
    }

    /// The old element of this key that no new one took yet.
    fn take(&mut self, key: &str) -> Option<&'a T> {
        let i = (0..self.old.len()).find(|i| !self.used.contains(i) && self.old[*i].0 == key)?;
        self.used.insert(i);
        Some(self.old[i].1)
    }

    fn done(self, report: &mut Report, now: usize) {
        report.kept += self.used.len();
        report.made += now - self.used.len();
        report.gone += self.old.len() - self.used.len();
    }
}

/// Old element `old` when `new` says the same, else `new`.
fn settle<T: Serialize + Clone>(old: Option<&T>, new: T) -> T {
    match old {
        Some(o) if same(o, &new) => o.clone(),
        _ => new,
    }
}

fn xy(p: &Poly) -> Vec<Xy> {
    p.points().iter().map(|q| Xy::new(q.x, q.y)).collect()
}

/// Which old slab each new one is: of the same storey and kind, the one it lies over most,
/// when that is more than half of the smaller of the two; the pairs that share most first.
fn slabs_before(old: &[Slab], new: &[Slab]) -> Vec<Option<usize>> {
    let ring = |s: &Slab| {
        let ring = s.contour.iter().map(|v| Pt::new(v.0 .0, v.1 .0));
        Poly::new(ring.collect())
    };
    let (was, now): (Vec<Poly>, Vec<Poly>) = (
        old.iter().map(ring).collect(),
        new.iter().map(ring).collect(),
    );
    let mut pairs: Vec<(i128, usize, usize)> = Vec::new();
    for (i, a) in now.iter().enumerate() {
        for (j, b) in was.iter().enumerate() {
            if new[i].level != old[j].level || new[i].kind != old[j].kind {
                continue;
            }
            let shared = sikkatu_geom::intersection(a, b).map_or(0, |r| r.area());
            if 2 * shared > a.area().min(b.area()) {
                pairs.push((-shared, i, j));
            }
        }
    }
    pairs.sort_unstable();
    let mut out = vec![None; new.len()];
    let mut taken = BTreeSet::new();
    for (_, i, j) in pairs {
        if out[i].is_none() && taken.insert(j) {
            out[i] = Some(j);
        }
    }
    out
}

/// The frame of the plan of `p` with its foundation, as journal line `op` writes it; the
/// catalogue and the grades are those of `country`.
pub fn derive(p: &Project, country: &Country, op: u64) -> Result<(Project, Report), Refused> {
    derive_grown(p, country, op, &Grown::default())
}

/// The concrete of the frame: its grade and its class.
fn concrete_of(
    p: &Project,
    country: &Country,
    norms: &dyn NormPackage,
) -> Result<(String, String), Refused> {
    let Some(own) = &p.design_settings.concrete else {
        let class = &struct_rules().concrete.class;
        return Ok((grade_of(country, class), class.clone()));
    };
    // Another country may call the same concrete by another name.
    mix(country, norms, &own.grade)
        .or_else(|| mix(country, norms, &own.class))
        .ok_or_else(|| {
            let all = mixes(country, norms);
            Refused::NoGrade(own.grade.clone(), all.iter().map(mix_name).collect())
        })
}

/// The concrete the frame of `p` will be of, as a material `id` of its library: what is poured with
/// the frame before it is there, the parapets of a plan, is of it too (PR 5.7).
pub fn frame_concrete(p: &Project, id: MatId) -> Material {
    let place = crate::place::place_of(p);
    let norms = sikkatu_norms::package(p.meta.norm_package.as_str());
    let made = norms.and_then(|n| concrete_of(p, place.country, n).ok());
    let usual = || {
        let class = &struct_rules().concrete.class;
        (grade_of(place.country, class), class.clone())
    };
    let (grade, norm_class) = made.unwrap_or_else(usual);
    Material {
        id,
        kind: MaterialKind::Concrete,
        grade,
        norm_class,
        density_kg_m3: Real(struct_rules().concrete.density_kg_m3),
        lambda_w_mk: None,
        origin: None,
    }
}

/// The grade of a class in a country, or the class itself.
fn grade_of(country: &Country, class: &str) -> String {
    let mut rows = country.concrete.iter();
    let row = rows.find(|c| c.class == class);
    row.map_or(class.to_string(), |c| c.grade.clone())
}

/// [`derive`] with the sizes the cycle of design has come to.
pub fn derive_grown(
    p: &Project,
    country: &Country,
    op: u64,
    grown: &Grown,
) -> Result<(Project, Report), Refused> {
    let r = struct_rules();
    let norms = sikkatu_norms::package(p.meta.norm_package.as_str())
        .ok_or_else(|| Refused::NoClass(r.concrete.class.clone()))?;
    let made_of = concrete_of(p, country, norms)?;
    let concrete = norms
        .concrete(&made_of.1)
        .ok_or_else(|| Refused::NoClass(made_of.1.clone()))?;
    let m = Map::new(p).ok_or(Refused::NoPlan)?;
    let lost = homeless(p);
    if !lost.is_empty() {
        let lost = lost.into_iter().map(|(t, why)| (t.id.to_string(), why));
        return Err(Refused::NoPlace(lost.collect()));
    }
    let want = Wanted {
        fixed: Fixed::of(p).0,
        grown: grown.clone(),
    };
    let nodes = Nodes::of(p);
    let axes = |s: &Seg| {
        let [a, b] = s.ends().map(|q| nodes.at(q).ok());
        a.zip(b)
            .map_or_else(String::new, |(a, b)| p.axes_from(&a, &b))
    };
    let mut s = Scheme::new(&m, &want).map_err(|e| Refused::Size(e.named(p, axes)))?;
    let floor_z = m.levels[0].elevation_mm.0;
    let base = floor_z - r.ground_floor.build_up_mm;
    // The loads, the sides of the columns by them, then the columns' own weight.
    let (raft_mm, _) = want.thick(Part::Raft, r.raft.thickness_mm);
    let from = down(&m, &s, norms, raft_mm);
    let cases = norms.load_cases();
    let mut sides: Vec<[i64; 2]> = Vec::new();
    for c in &s.columns {
        let load = from.decks.get(&c.at).copied().unwrap_or_default();
        let rule = side_of(&s, c.at, base, c.top_z, load.design(cases), concrete.rb_mpa);
        let part = Part::Column(c.at.0, c.at.1);
        let (own, fixed) = want.sides(part, [rule; 2]);
        let least = if fixed { r.column.side_min_mm } else { rule };
        let least = ([least; 2], r.sizes.step_mm);
        let room = match own == least.0 {
            true => own,
            false => column_room(&m, c.at, c.storey, own, least),
        };
        if fixed && room != own {
            let of = want.fixed.get(part).map(|s| s.of.clone());
            let e = NoRoom::Column {
                of: of.unwrap_or_default(),
                at: c.at,
                sides_mm: own,
                most_mm: room,
            };
            return Err(Refused::Size(e.named(p, axes)));
        }
        sides.push(room);
    }
    // A column that goes on up under a slope ends the lower the larger it is: where the frame took
    // one for smaller, all is laid out again with the sides these have come to.
    let taller = s.columns.iter().zip(&sides).filter(|(c, own)| {
        let larger = (0..2).any(|k| own[k] > c.sides[k]);
        larger && c.top_z > m.top(c.storey)
    });
    let taller = taller.map(|(c, own)| (Part::Column(c.at.0, c.at.1), Size::Sides(*own)));
    let mut again = grown.clone();
    again.sizes.extend(taller);
    if again != *grown {
        return derive_grown(p, country, op, &again);
    }
    for (c, sides) in s.columns.iter_mut().zip(sides) {
        c.sides = sides;
    }
    s.columns.sort_by_key(|c| (c.at.1, c.at.0));
    let spans: Vec<(Seg, bool)> = m
        .frame
        .spans
        .iter()
        .map(|x| {
            let seg = Seg::between(x.a, x.b);
            let wall = m.walls_on(0, &seg).any(|w| w.external);
            (seg, wall)
        })
        .collect();
    let mut found: Option<(Foundation, Option<Why>)> = None;
    let mut posts: Vec<Post> = Vec::new();
    if !p.geology.boreholes.is_empty() {
        let g = &r.grade_beam;
        // Grade beams of the least width for their weight; the walls on them count more.
        let rough: Vec<(Seg, i64, i64)> = spans
            .iter()
            .map(|(x, _)| {
                let h = up(x.span() / g.span_share, g.step_mm).max(g.h_min_mm);
                let part = Part::Grade {
                    along_x: x.along_x,
                    pos: x.pos,
                };
                let ([b, h], _) = want.sides(part, [g.b_min_mm, h]);
                (*x, b, h)
            })
            .collect();
        // Under a facing they are wider, and as deep as the deepest of them.
        let (faced, out_mm) = faced(p, &s);
        let deep: Vec<(Seg, i64)> = rough.iter().map(|(x, _, h)| (*x, *h)).collect();
        let deep = as_deep(&faced, &deep);
        let rough = rough.into_iter().zip(deep).map(|((x, b, _), h)| {
            let flank = if on_one(&faced, &x) {
                (out_mm - b / 2).max(0)
            } else {
                0
            };
            (x, b + flank, h)
        });
        let rough: Vec<(Seg, i64, i64)> = rough.collect();
        let low = grade(&m, &rough);
        for c in &s.columns {
            let area = i128::from(c.sides[0]) * i128::from(c.sides[1]);
            let own = block(area, c.top_z - base);
            let mut on_cap = from.decks.get(&c.at).copied().unwrap_or_default();
            on_cap.add(&own, 1.0);
            let mut on_raft = on_cap;
            on_cap.add(&low.get(&c.at).copied().unwrap_or_default(), 1.0);
            on_raft.add(&from.raft.get(&c.at).copied().unwrap_or_default(), 1.0);
            posts.push(Post {
                at: c.at,
                sides: c.sides,
                on_cap,
                on_raft,
            });
        }
        let mut all = Load::default();
        for p in &posts {
            all.add(&p.on_cap, 1.0);
        }
        let ratio = all.design(cases) / all.service().max(1e-9);
        let on: Vec<bool> = (0..m.rooms[0].len()).map(|c| m.covers(0, c)).collect();
        let floor = pieces(&m, &on);
        let at_node = |i: &usize| nodes.at(posts[*i].at);
        let ask = Ask {
            posts: &posts,
            spans: &spans,
            floor: &floor,
            floor_z,
            ground_z: p
                .site
                .ground_z_mm
                .as_ref()
                .map_or(floor_z + r.ground_floor.ground_z_mm, |z| z.value.0),
            geology: &p.geology,
            norms,
            catalogue: &country.piles,
            bearing: &Ground { p, norms, ratio },
            wish: p.design_settings.foundation,
            want: &want,
            faced: &faced,
            out_mm,
        };
        let chosen = match grown.kind {
            Some(kind) => ask.of_kind(kind).map(|f| (f, None)),
            None => ask.choose().map(|(f, why)| (f, Some(why))),
        };
        found = Some(match chosen {
            Ok(x) => x,
            Err(NoFoundation::NoCapacity) => return Err(Refused::NoCapacity),
            Err(NoFoundation::TooMany(at)) => {
                return Err(Refused::TooManyPiles(
                    at.iter().map(at_node).collect::<Result<_, _>>()?,
                ))
            }
            Err(NoFoundation::CapsMeet(i, j)) => {
                return Err(Refused::CapsMeet(vec![at_node(&i)?, at_node(&j)?]))
            }
            Err(NoFoundation::PilesMeet(i, j)) => {
                let mut at = vec![at_node(&i)?, at_node(&j)?];
                at.dedup();
                return Err(Refused::PilesMeet(at));
            }
        });
    }
    let made = Made {
        s: &s,
        found: found.as_ref(),
        posts: &posts,
        base,
        concrete: made_of,
        fixed: &want.fixed,
    };
    write(p, &m, &made, &nodes, country, op)
}

/// What there is to write.
struct Made<'a> {
    s: &'a Scheme,
    /// The foundation and what decided it; nothing of one that stays of the kind it was.
    found: Option<&'a (Foundation, Option<Why>)>,
    posts: &'a [Post],
    base: i64,
    /// The concrete of the frame, its grade and its class.
    concrete: (String, String),
    fixed: &'a Fixed,
}

/// The outlines of the pieces of a set of cells, their holes filled.
fn pieces(m: &Map, on: &[bool]) -> Vec<Poly> {
    let mut left = on.to_vec();
    let mut out = Vec::new();
    while let Some(c) = left.iter().position(|&x| x) {
        let piece = m.ras.piece_of(&left, c);
        for (l, p) in left.iter_mut().zip(&piece) {
            *l &= !p;
        }
        out.extend(m.ras.outline(&m.ras.filled(&piece)));
    }
    out
}

/// Takes away the openings for pipes whose slab or cap the new frame does not have (PR 8.2): they
/// would point at nothing. The services were designed for the old frame and are stale with it.
fn drop_openings(q: &mut Project) -> Vec<MopId> {
    let s = &q.structure;
    let there = |h: &HostId| match h {
        HostId::Wall(_) => true,
        HostId::Slab(id) => s.slabs.iter().any(|x| &x.id == id),
        HostId::Footing(id) => s.footings.iter().any(|x| &x.id == id),
    };
    let all = q.mep.openings.iter();
    let gone = all.filter(|o| !there(&o.host)).map(|o| o.id.clone());
    let gone: Vec<MopId> = gone.collect();
    q.mep.openings.retain(|o| !gone.contains(&o.id));
    gone
}

/// The records of the sizes a person has fixed, now that the frame is there: each has the number
/// its part has in it, and one whose part is gone goes. The concrete has the name it is sold by.
fn settings(q: &mut Project, made: &Made, report: &mut Report) {
    let now = parts(q);
    let mut kept: Vec<FixedSize> = Vec::new();
    for s in std::mem::take(&mut q.design_settings.sizes) {
        let word = matches!(SizeOf::parse(&s.of), Some(SizeOf::Word(_)));
        // Where the part of a number stood before.
        let was = made.fixed.numbered(&s.of);
        let here = was.and_then(|part| now.get(&part));
        let of = match here {
            _ if word => s.of.clone(),
            Some(ids) if ids.contains(&s.of) => s.of.clone(),
            Some(ids) => ids[0].clone(),
            None => {
                report.dropped.push(s.of);
                continue;
            }
        };
        let has = |part: &Part| made.fixed.get(*part).is_some_and(|x| x.of == s.of);
        let on = now.iter().filter(|(part, _)| has(part));
        let mut on: Vec<String> = on.flat_map(|(_, ids)| ids).cloned().collect();
        on.sort_by(|a, b| cmp_ids(a, b));
        report.fixed.push(FixedOn { of: of.clone(), on });
        kept.push(FixedSize { of, ..s });
    }
    q.design_settings.sizes = kept;
    if let Some(c) = &mut q.design_settings.concrete {
        (c.grade, c.class) = made.concrete.clone();
    }
}

/// The walls with a facing that stands on the foundation, and how far from their axes the outside
/// face of it is round the columns of `s`; none, and 0, where there is no such facing.
fn faced(p: &Project, s: &Scheme) -> (Vec<Faced>, i64) {
    if p.design_settings.wall_layers.is_none() {
        return (Vec::new(), 0);
    }
    let half = s.columns.iter().flat_map(|c| c.sides).max().unwrap_or(0) / 2;
    let made = sikkatu_model::walls::made_round(p, half);
    let lowest = p.levels.iter().map(|l| l.elevation_mm.0).min();
    let low = |w: &sikkatu_model::Wall| {
        let l = p.levels.iter().find(|l| l.id == w.level);
        l.map(|l| l.elevation_mm.0) == lowest
    };
    let all = sikkatu_model::facade::skins(p).into_iter();
    let all = all.filter(|k| k.layer.stands && low(k.wall));
    let one = |k: sikkatu_model::facade::Skin| {
        let (a, b) = (k.wall.a, k.wall.b);
        let seg = Seg::between((a.0 .0, a.1 .0), (b.0 .0, b.1 .0));
        let (_, out) = sikkatu_model::facade::ways(k.wall)?;
        let sign = if out[usize::from(seg.along_x)] > 0.0 {
            1
        } else {
            -1
        };
        Some(Faced { seg, sign })
    };
    let all: Vec<Faced> = all.filter_map(one).collect();
    let out_mm = if all.is_empty() { 0 } else { made.out_mm() };
    (all, out_mm)
}

/// What covers the walls clears the columns of the frame there is now, and the grade beams get
/// their flanks under a facing that stands by itself (PR 4.9). `old`: the footings there were.
fn cover(q: &mut Project, old: &[Footing], origin: &Origin) {
    if q.design_settings.wall_layers.is_some() {
        let made = sikkatu_model::walls::made(q);
        sikkatu_model::walls::lay(q, &made, origin);
    }
    let all = sikkatu_model::facade::flanks(q);
    for f in &mut q.structure.footings {
        f.flank = all.iter().find(|l| l.0 == f.id).map(|l| l.1);
        let was = old.iter().find(|o| o.id == f.id);
        *f = settle(was, f.clone());
    }
}

/// The parapets of the terraces are poured in one with their slabs, so they are of the concrete
/// `mat` of the frame, whatever it was when the plan was made. What they alone were of before goes.
fn pour_parapets(q: &mut Project, mat: &MatId, origin: &Origin) {
    let round = |w: &&sikkatu_model::Wall| sikkatu_model::terrace::parapet_of(q, w).is_some();
    let (guards, others): (Vec<_>, Vec<_>) = q.arch.walls.iter().partition(round);
    let own = guards.iter().map(|w| w.wall_type.clone());
    let own = own.filter(|t| !others.iter().any(|w| w.wall_type == *t));
    let own: BTreeSet<_> = own.collect();
    let types = q.lib.wall_types.iter_mut();
    let types = types.filter(|t| own.contains(&t.id) && t.material != *mat);
    let mut gone: BTreeSet<MatId> = BTreeSet::new();
    for t in types {
        gone.insert(std::mem::replace(&mut t.material, mat.clone()));
        t.origin = Some(origin.clone());
    }
    let s = &q.structure;
    let frame = (s.columns.iter().map(|x| &x.material))
        .chain(s.beams.iter().map(|x| &x.material))
        .chain(s.slabs.iter().map(|x| &x.material))
        .chain(s.footings.iter().map(|x| &x.material))
        .chain(s.piles.iter().map(|x| &x.material));
    let walls = q.lib.wall_types.iter().flat_map(|t| {
        let outside = t.outside.iter().filter_map(|l| l.material.as_ref());
        std::iter::once(&t.material).chain(outside)
    });
    let held: BTreeSet<&MatId> = frame.chain(walls).collect();
    gone.retain(|m| !held.contains(m));
    q.lib.materials.retain(|m| !gone.contains(&m.id));
}

/// The model with the frame in it.
fn write(
    p: &Project,
    m: &Map,
    made: &Made,
    nodes: &Nodes,
    country: &Country,
    op: u64,
) -> Result<(Project, Report), Refused> {
    let Made {
        s,
        found,
        posts,
        base,
        ..
    } = *made;
    let r = struct_rules();
    let origin = Origin::new(op, "struct.derive");
    let by = || Some(origin.clone());
    let mut q = p.clone();
    let mut ids = Ids(q.meta.next_id.clone());
    let mut report = Report::default();
    let old = p.structure.clone();
    // The library: what the old frame alone used goes.
    let types = p.lib.wall_types.iter();
    let of_walls = types.flat_map(|t| {
        let outside = t.outside.iter().filter_map(|l| l.material.as_ref());
        std::iter::once(&t.material).chain(outside)
    });
    let held: BTreeSet<&MatId> = of_walls.collect();
    let ours = |o: &Option<Origin>| o.as_ref().is_some_and(|o| o.rule == "struct.derive");
    q.lib
        .materials
        .retain(|x| held.contains(&x.id) || !ours(&x.origin));
    q.lib.sections.retain(|x| !ours(&x.origin));
    // Those of them the new frame uses again come back with their ids.
    let (mut gone_mat, mut gone_sec) = (p.lib.materials.clone(), p.lib.sections.clone());
    gone_mat.retain(|x| !q.lib.materials.contains(x));
    gone_sec.retain(|x| !q.lib.sections.contains(x));
    q.lib.materials.append(&mut gone_mat);
    q.lib.sections.append(&mut gone_sec);
    let mut lib = Lib {
        p: &mut q,
        ids: &mut ids,
        origin: origin.clone(),
    };
    let (grade, class) = &made.concrete;
    let mat = lib.material(
        MaterialKind::Concrete,
        grade,
        class,
        r.concrete.density_kg_m3,
    );
    // The first bars of the country, those its builders know best.
    let (bars, bars_class) = match country.rebar.first() {
        Some(b) => (&b.grade, &b.class),
        None => (&r.concrete.rebar_class, &r.concrete.rebar_class),
    };
    let rebar = lib.material(
        MaterialKind::Rebar,
        bars,
        bars_class,
        r.concrete.rebar_density_kg_m3,
    );
    let mut used: (BTreeSet<SecId>, BTreeSet<MatId>) =
        (BTreeSet::new(), BTreeSet::from([mat.clone(), rebar]));
    let name = |n: &Node| format!("{}/{}", n.x, n.y);
    let bottom = found.map_or(base, |f| f.0.top_z);

    let mut keep = Keep::new(&old.columns, |c| name(&c.node));
    let mut columns: Vec<Column> = Vec::new();
    for c in &s.columns {
        let node = nodes.at(c.at)?;
        let was = keep.take(&name(&node));
        let section = lib.section(c.sides[0], c.sides[1]);
        used.0.insert(section.clone());
        let new = Column {
            id: was.map_or_else(|| ColId::new(lib.ids.take("col")), |w| w.id.clone()),
            node,
            bottom_z_mm: Mm(bottom),
            top_z_mm: Mm(c.top_z),
            section,
            material: mat.clone(),
            rotation_deg: 0,
            origin: by(),
        };
        columns.push(settle(was, new));
    }
    keep.done(&mut report, columns.len());

    let key = |b: &Beam| {
        format!(
            "{:?} {} {} {} {}",
            b.kind,
            b.level,
            name(&b.a),
            name(&b.b),
            b.top_z_mm.is_some()
        )
    };
    let mut keep = Keep::new(&old.beams, key);
    let mut beams: Vec<Beam> = Vec::new();
    for b in &s.beams {
        let [a, z] = b.seg.ends();
        let section = lib.section(b.b_mm, b.h_mm);
        used.0.insert(section.clone());
        let mut new = Beam {
            id: BemId::new(1),
            a: nodes.at(a)?,
            b: nodes.at(z)?,
            level: m.levels[b.storey].id.clone(),
            kind: if b.roof {
                BeamKind::Roof
            } else {
                BeamKind::Floor
            },
            top_z_mm: (b.raised || b.low > 0).then_some(Mm(b.top_z)),
            section,
            material: mat.clone(),
            origin: by(),
        };
        let was = keep.take(&key(&new));
        new.id = was.map_or_else(|| BemId::new(lib.ids.take("bem")), |w| w.id.clone());
        beams.push(settle(was, new));
    }
    keep.done(&mut report, beams.len());

    let mut slabs: Vec<Slab> = Vec::new();
    for f in &s.fields {
        let level = if f.roof { f.deck - 1 } else { f.deck };
        slabs.push(Slab {
            id: SlbId::new(1),
            level: m.levels[level].id.clone(),
            kind: if f.roof {
                SlabKind::Roof
            } else {
                SlabKind::Floor
            },
            contour: f.contour.iter().map(|q| Xy::new(q.x, q.y)).collect(),
            thickness_mm: Mm(f.thickness_mm),
            drop_mm: Mm(f.drop),
            span_type: if f.two_way {
                SpanType::TwoWay
            } else {
                SpanType::OneWay
            },
            holes: f
                .wells
                .iter()
                .map(|&i| p.arch.stairs[i].id.clone())
                .collect(),
            material: mat.clone(),
            origin: by(),
        });
    }
    let mut keep = Keep::new(&old.slabs, |x| x.id.to_string());
    let before = slabs_before(&old.slabs, &slabs);
    for (new, was) in slabs.iter_mut().zip(before) {
        let was = was.and_then(|i| keep.take(old.slabs[i].id.as_str()));
        new.id = was.map_or_else(|| SlbId::new(lib.ids.take("slb")), |w| w.id.clone());
        *new = settle(was, new.clone());
    }
    keep.done(&mut report, slabs.len());

    // The foundation. A cap is known by its column, a pile by its column and its place in
    // the group, one between columns by where it stands.
    let cap_of: BTreeMap<&FtgId, String> = old
        .piles
        .iter()
        .filter_map(|x| {
            let c = old
                .columns
                .iter()
                .find(|c| Some(&c.id) == x.column.as_ref())?;
            Some((&x.cap, name(&c.node)))
        })
        .collect();
    let key = |f: &Footing| match (f.kind, &f.a, &f.b) {
        (FootingKind::GradeBeam, Some(a), Some(b)) => format!("beam {} {}", name(a), name(b)),
        (FootingKind::Raft, ..) => "raft".to_string(),
        _ => format!("cap {}", cap_of.get(&f.id).cloned().unwrap_or_default()),
    };
    let mut keep = Keep::new(&old.footings, key);
    let groups: BTreeMap<&PilId, String> = {
        let mut count: BTreeMap<&ColId, usize> = BTreeMap::new();
        let of = |x: &'_ Pile| {
            let column = x.column.as_ref()?;
            old.columns.iter().find(|c| c.id == *column)
        };
        let mut out = BTreeMap::new();
        for x in &old.piles {
            if let Some(c) = of(x) {
                let n = count.entry(&c.id).or_default();
                out.insert(&x.id, format!("{} {n}", name(&c.node)));
                *n += 1;
            }
        }
        out
    };
    let alone = |x: i64, y: i64| format!("at {x} {y}");
    let mut keep_piles = Keep::new(&old.piles, |x| {
        let group = groups.get(&x.id).cloned();
        group.unwrap_or_else(|| alone(x.x_mm.0, x.y_mm.0))
    });
    let mut footings: Vec<Footing> = Vec::new();
    let mut piles: Vec<Pile> = Vec::new();
    if let Some((f, _)) = found {
        let class = &f.pile.spec.concrete;
        let own = f.pile.grade.clone();
        let grade = own.unwrap_or_else(|| grade_of(country, class));
        let pile_mat = lib.material(
            MaterialKind::Concrete,
            &grade,
            class,
            r.concrete.density_kg_m3,
        );
        used.1.insert(pile_mat.clone());
        let side = f.pile.spec.side_mm;
        let pile_sec = lib.section(side, side);
        used.0.insert(pile_sec.clone());
        for (i, plate) in f.plates.iter().enumerate() {
            let raft = f.kind == FoundationKind::Raft;
            let id = match raft {
                true => "raft".to_string(),
                false => format!("cap {}", name(&columns[i].node)),
            };
            let was = keep.take(&id);
            let cap = was.map_or_else(|| FtgId::new(lib.ids.take("ftg")), |w| w.id.clone());
            let mut of = Vec::new();
            let mut count: BTreeMap<usize, usize> = BTreeMap::new();
            for x in &f.piles {
                let here = match raft {
                    true => plate.contains(Pt::new(x.at.0, x.at.1)),
                    false => x.post == Some(i),
                };
                if !here {
                    continue;
                }
                let zone = &f.zones[x.zone];
                let key = match x.post {
                    Some(k) => {
                        let n = count.entry(k).or_default();
                        *n += 1;
                        format!("{} {}", name(&columns[k].node), *n - 1)
                    }
                    None => alone(x.at.0, x.at.1),
                };
                let was = keep_piles.take(&key);
                let id = was.map_or_else(|| PilId::new(lib.ids.take("pil")), |w| w.id.clone());
                let source = Source::Derived {
                    from: vec!["/geology".into(), "/lib/sections".into()],
                };
                let ground = p.geology.boreholes.iter().find(|b| b.id == zone.bh);
                let head = ground.map_or(0, |b| b.ground_z_mm.0) - f.head_z;
                let norms = sikkatu_norms::package(p.meta.norm_package.as_str());
                let sideways = norms
                    .and_then(|n| {
                        n.pile_side(
                            &f.pile.spec,
                            &p.geology,
                            &zone.bh,
                            head.max(0),
                            zone.pile.tip_mm,
                        )
                    })
                    .map_or(0.0, |x| x.head_kn_per_mm);
                let new = Pile {
                    id: id.clone(),
                    x_mm: Mm(x.at.0),
                    y_mm: Mm(x.at.1),
                    head_z_mm: Mm(f.head_z),
                    length_mm: Mm(zone.pile.length_mm),
                    section: pile_sec.clone(),
                    material: pile_mat.clone(),
                    cap: cap.clone(),
                    column: x.post.map(|k| columns[k].id.clone()),
                    borehole: zone.bh.clone(),
                    install_design: zone.pile.allow.install,
                    allow_kn: Some(Real(tenth(zone.pile.allow.kn))),
                    k_v_kn_per_mm: Fact::new(
                        Real(tenth(zone.pile.allow.kn / r.pile.settlement_mm).max(0.1)),
                        source.clone(),
                    ),
                    k_h_kn_per_mm: Fact::new(Real(tenth(sideways).max(0.1)), source),
                    origin: by(),
                };
                of.push(id);
                piles.push(settle(was, new));
            }
            let new = Footing {
                id: cap,
                kind: if raft {
                    FootingKind::Raft
                } else {
                    FootingKind::PileCap
                },
                contour: Some(xy(plate)),
                a: None,
                b: None,
                top_z_mm: Mm(f.top_z),
                thickness_mm: Some(Mm(f.thickness_mm)),
                section: None,
                flank: None,
                piles: of,
                material: mat.clone(),
                origin: by(),
            };
            footings.push(settle(was, new));
        }
        for g in &f.grade {
            let [a, b] = g.seg.ends();
            let section = lib.section(g.b_mm, g.h_mm);
            used.0.insert(section.clone());
            let mut new = Footing {
                id: FtgId::new(1),
                kind: FootingKind::GradeBeam,
                contour: None,
                a: Some(nodes.at(a)?),
                b: Some(nodes.at(b)?),
                top_z_mm: Mm(f.grade_z),
                thickness_mm: None,
                section: Some(section),
                flank: None,
                piles: Vec::new(),
                material: mat.clone(),
                origin: by(),
            };
            let was = keep.take(&key(&new));
            new.id = was.map_or_else(|| FtgId::new(lib.ids.take("ftg")), |w| w.id.clone());
            footings.push(settle(was, new));
        }
        report.shallow_page = shallow_advised(&p.geology);
        report.pile = Some(f.pile.id.clone());
        report.zones = f
            .zones
            .iter()
            .map(|z| ZoneOf {
                borehole: z.bh.clone(),
                length_mm: z.pile.length_mm,
                allow_kn: tenth(z.pile.allow.kn),
                by: z.pile.allow.by,
            })
            .collect();
        for (i, (post, c)) in posts.iter().zip(&columns).enumerate() {
            let load = match f.kind {
                FoundationKind::Raft => post.on_raft,
                FoundationKind::PileCaps => post.on_cap,
            };
            report.under.push(Under {
                column: c.id.clone(),
                load_kn: tenth(load.service()),
                piles: f.piles.iter().filter(|x| x.post == Some(i)).count(),
            });
        }
        // Columns farther from every borehole than the rules allow.
        let far = i128::from(r.pile.borehole_far_mm).pow(2);
        for (post, c) in posts.iter().zip(&columns) {
            let near = p.geology.boreholes.iter().any(|b| {
                let dx = i128::from(b.x_mm.0 - post.at.0);
                let dy = i128::from(b.y_mm.0 - post.at.1);
                dx * dx + dy * dy <= far
            });
            if !near {
                report.far.push(c.id.clone());
            }
        }
    }
    keep.done(&mut report, footings.len());
    keep_piles.done(&mut report, piles.len());

    let hash = |v: Result<sikkatu_model::Sha256Hex, serde_json::Error>| v.expect("plain JSON");
    let foundation_choice = found.and_then(|(f, why)| match why {
        Some(why) => Some(FoundationChoice {
            kind: f.kind,
            rule: why.rule(),
            reason: reason(p, f.kind, why),
        }),
        None => old.foundation_choice.clone(),
    });
    q.structure.foundation_choice = foundation_choice;
    q.structure.columns = columns;
    q.structure.beams = beams;
    q.structure.slabs = slabs;
    q.structure.footings = footings;
    q.structure.piles = piles;
    report.openings = drop_openings(&mut q);
    settings(&mut q, made, &mut report);
    q.structure.derived_from = Some(StructDerivedFrom {
        arch: hash(content_hash(&p.arch)),
        grid: hash(content_hash(&p.grid)),
        levels: hash(content_hash(&p.levels)),
        geology: hash(content_hash(&p.geology)),
        site: Some(hash(site_loads_hash(&q))),
    });
    // What nothing uses any more goes; what the user or another tool wrote stays.
    q.lib
        .sections
        .retain(|x| used.0.contains(&x.id) || !ours(&x.origin));
    q.lib
        .materials
        .retain(|x| used.1.contains(&x.id) || held.contains(&x.id) || !ours(&x.origin));
    q.meta.next_id = ids.0;
    pour_parapets(&mut q, &mat, &origin);
    cover(&mut q, &old.footings, &origin);
    let now = SchemaVersion::parse(SCHEMA_VERSION).expect("valid version");
    if q.meta.schema_version.numbers() < now.numbers() {
        q.meta.schema_version = now;
    }
    q.normalize();
    Ok((q, report))
}
