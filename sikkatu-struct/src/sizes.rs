// SPDX-License-Identifier: AGPL-3.0-or-later
//! Sizes of the frame beyond those of the rules (PR 5.3): those a person has fixed
//! (`design_settings.sizes`), and those the cycle of design has grown because the bars a part
//! needs do not fit in it.
//!
//! A fixed size is taken as it is, whatever the rules say; the number of a part goes before a
//! word for all of a kind. A grown one is the least there may be: where the rules ask for more,
//! it is more, and where a door, a window or the stair is in the way, it is less. One size
//! serves all that is built alike: the beams of a line of a floor, the slabs of a deck, all the
//! caps.
//!
//! A number is known by where its part stands in the frame there was: a column by its node, a
//! beam by its line. So the size holds when the plan changes and the part stays, the record
//! then gets the number the part has now, and when the part is gone the record goes with it.

use std::collections::BTreeMap;

use serde::Serialize;
use sikkatu_model::units::poly;
use sikkatu_model::{
    BeamKind, FixedSize, FootingKind, FoundationKind, GrdId, Node, Project, SizeOf, SizeWord,
    SlabKind,
};
use sikkatu_norms::country::Country;
use sikkatu_norms::NormPackage;

use crate::foundation::grown;
use crate::map::{Map, Seg};
use crate::rules::struct_rules;

/// A line of beams of one section on a deck.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct LineOf {
    /// The storey whose floor it bears; one more than the last for the roof over it.
    pub deck: usize,
    /// On columns that go on up to a pitched roof.
    pub raised: bool,
    /// Lower than the floor, under the slab of a terrace on a roof (PR 5.7).
    pub low: bool,
    pub along_x: bool,
    pub pos: i64,
}

/// What has one size.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Part {
    /// The column at a node of the plan.
    Column(i64, i64),
    Beam(LineOf),
    /// The slabs of a deck.
    Deck(usize),
    /// The grade beams of a line.
    Grade {
        along_x: bool,
        pos: i64,
    },
    Caps,
    Raft,
}

impl Part {
    /// The word for all the parts of its kind.
    pub fn word(self) -> SizeWord {
        match self {
            Part::Column(..) => SizeWord::Columns,
            Part::Beam(_) => SizeWord::Beams,
            Part::Deck(_) => SizeWord::Slabs,
            Part::Grade { .. } => SizeWord::GradeBeams,
            Part::Caps => SizeWord::Caps,
            Part::Raft => SizeWord::Raft,
        }
    }
}

/// Its two sides, of a column along X and along Y, of a beam its width and its depth; or how
/// thick it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Size {
    Sides([i64; 2]),
    Thick(i64),
}

impl Size {
    /// The size of a record of the model.
    pub fn of(s: &FixedSize) -> Option<Size> {
        let thick = s.thickness_mm.map(|t| Size::Thick(t.0));
        s.sides().map(Size::Sides).or(thick)
    }

    pub fn sides(self) -> Option<[i64; 2]> {
        match self {
            Size::Sides(s) => Some(s),
            Size::Thick(_) => None,
        }
    }

    pub fn thick(self) -> Option<i64> {
        match self {
            Size::Thick(t) => Some(t),
            Size::Sides(_) => None,
        }
    }
}

/// The least and the largest size a person may fix for a part of a kind, and the cycle of
/// design may grow it to.
pub fn limits(of: SizeWord) -> [Size; 2] {
    let r = struct_rules();
    let q = &r.sizes;
    match of {
        SizeWord::Columns => [r.column.side_min_mm, q.column_max_mm].map(|v| Size::Sides([v; 2])),
        SizeWord::Beams => [[r.beam.b_min_mm, r.beam.h_min_mm], q.beam_max_mm].map(Size::Sides),
        SizeWord::GradeBeams => {
            let least = [r.grade_beam.b_min_mm, r.grade_beam.h_min_mm];
            [least, q.grade_beam_max_mm].map(Size::Sides)
        }
        SizeWord::Slabs => [r.slab.min_mm, q.slab_max_mm].map(Size::Thick),
        SizeWord::Caps => [r.cap.thickness_min_mm, q.cap_max_mm].map(Size::Thick),
        SizeWord::Raft => [q.raft_min_mm, q.raft_max_mm].map(Size::Thick),
    }
}

/// The step a part of a kind is grown by.
pub fn step(of: SizeWord) -> i64 {
    let r = struct_rules();
    match of {
        SizeWord::Columns => r.column.step_mm,
        SizeWord::Beams => r.beam.step_mm,
        SizeWord::GradeBeams => r.grade_beam.step_mm,
        SizeWord::Slabs => r.slab.step_mm,
        SizeWord::Caps | SizeWord::Raft => r.cap.step_mm,
    }
}

/// What a fixed size is rounded up to.
pub fn size_step() -> i64 {
    struct_rules().sizes.step_mm
}

/// A size of the model with what it is of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    /// As `design_settings.sizes` has it: `col-4`, `columns`.
    pub of: String,
    pub size: Size,
}

/// The sizes a person has fixed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fixed {
    parts: BTreeMap<Part, Said>,
    words: BTreeMap<SizeWord, Said>,
}

/// The place of a node of the grid.
fn place(p: &Project, n: &Node) -> Option<(i64, i64)> {
    let at = |id: &GrdId| p.grid.iter().find(|g| &g.id == id).map(|g| g.pos_mm.0);
    Some((at(&n.x)?, at(&n.y)?))
}

/// The line between two nodes of the grid.
pub(crate) fn line(p: &Project, a: &Node, b: &Node) -> Option<Seg> {
    Some(Seg::between(place(p, a)?, place(p, b)?))
}

/// What has its size with the part `id` of the frame of `p`.
pub fn part_of(p: &Project, id: &str) -> Option<Part> {
    // How many storeys stand below.
    let storey = |id: &sikkatu_model::LvlId| {
        let own = p.levels.iter().find(|l| &l.id == id)?;
        let z = (own.elevation_mm.0, own.id.as_str());
        let under = p
            .levels
            .iter()
            .filter(|l| (l.elevation_mm.0, l.id.as_str()) < z);
        Some(under.count())
    };
    let s = &p.structure;
    if let Some(c) = s.columns.iter().find(|c| c.id.as_str() == id) {
        let (x, y) = place(p, &c.node)?;
        return Some(Part::Column(x, y));
    }
    if let Some(b) = s.beams.iter().find(|b| b.id.as_str() == id) {
        let seg = line(p, &b.a, &b.b)?;
        return Some(Part::Beam(LineOf {
            deck: storey(&b.level)? + usize::from(b.kind == BeamKind::Roof),
            raised: b.top_z_mm.is_some() && b.kind == BeamKind::Roof,
            low: b.top_z_mm.is_some() && b.kind == BeamKind::Floor,
            along_x: seg.along_x,
            pos: seg.pos,
        }));
    }
    if let Some(x) = s.slabs.iter().find(|x| x.id.as_str() == id) {
        let over = usize::from(x.kind == SlabKind::Roof);
        return Some(Part::Deck(storey(&x.level)? + over));
    }
    let f = s.footings.iter().find(|f| f.id.as_str() == id)?;
    match f.kind {
        FootingKind::Raft => Some(Part::Raft),
        FootingKind::PileCap => Some(Part::Caps),
        FootingKind::GradeBeam => {
            let seg = line(p, f.a.as_ref()?, f.b.as_ref()?)?;
            Some(Part::Grade {
                along_x: seg.along_x,
                pos: seg.pos,
            })
        }
    }
}

/// The parts of the frame of `p` by their ids, in its order.
fn ids(p: &Project) -> impl Iterator<Item = &str> {
    let s = &p.structure;
    let columns = s.columns.iter().map(|c| c.id.as_str());
    let beams = s.beams.iter().map(|b| b.id.as_str());
    let slabs = s.slabs.iter().map(|x| x.id.as_str());
    let footings = s.footings.iter().map(|f| f.id.as_str());
    columns.chain(beams).chain(slabs).chain(footings)
}

/// Every part of the frame of `p` that has a size of its own, with the ids it is built of.
pub fn parts(p: &Project) -> BTreeMap<Part, Vec<String>> {
    let mut out: BTreeMap<Part, Vec<String>> = BTreeMap::new();
    for id in ids(p) {
        if let Some(part) = part_of(p, id) {
            out.entry(part).or_default().push(id.to_string());
        }
    }
    out
}

/// The size a part of the frame of `p` has.
pub fn size_of(p: &Project, id: &str) -> Option<Size> {
    let s = &p.structure;
    let sides = |of: &sikkatu_model::SecId| {
        let q = p.lib.sections.iter().find(|q| &q.id == of)?;
        Some(Size::Sides([q.b_mm.0, q.h_mm.0]))
    };
    if let Some(c) = s.columns.iter().find(|c| c.id.as_str() == id) {
        return sides(&c.section);
    }
    if let Some(b) = s.beams.iter().find(|b| b.id.as_str() == id) {
        return sides(&b.section);
    }
    if let Some(x) = s.slabs.iter().find(|x| x.id.as_str() == id) {
        return Some(Size::Thick(x.thickness_mm.0));
    }
    let f = s.footings.iter().find(|f| f.id.as_str() == id)?;
    let thick = f.thickness_mm.map(|t| Size::Thick(t.0));
    thick.or_else(|| sides(f.section.as_ref()?))
}

/// By how many steps of `step` mm the edge of the raft of `p` may go farther out on all of its
/// sides, `most` of them at the most: no farther than the boundary of the plot.
pub fn raft_room(p: &Project, step: i64, most: u32) -> u32 {
    let Some(plot) = p.site.boundary.as_ref().map(|b| poly(&b.value)) else {
        return most;
    };
    let rafts = p
        .structure
        .footings
        .iter()
        .filter(|f| f.kind == FootingKind::Raft);
    let rafts: Vec<_> = rafts
        .filter_map(|f| f.contour.as_deref())
        .map(poly)
        .collect();
    let inside = |n: &u32| {
        rafts.iter().all(|r| {
            let wide = grown(r, step * i64::from(*n));
            wide.is_some_and(|w| sikkatu_geom::difference(&w, &plot).is_ok_and(|d| d.area() == 0))
        })
    };
    (0..=most).rev().find(inside).unwrap_or(0)
}

impl Fixed {
    /// The fixed sizes of the model, those of its parts by where these stand in its frame, and
    /// those whose part that frame does not have.
    pub fn of(p: &Project) -> (Fixed, Vec<String>) {
        let (mut out, mut lost) = (Fixed::default(), Vec::new());
        for s in &p.design_settings.sizes {
            let Some(size) = Size::of(s) else {
                continue;
            };
            let said = Said {
                of: s.of.clone(),
                size,
            };
            match SizeOf::parse(&s.of) {
                Some(SizeOf::Word(w)) => {
                    out.words.insert(w, said);
                }
                Some(SizeOf::Part(id, _)) => match part_of(p, id) {
                    Some(part) => {
                        out.parts.insert(part, said);
                    }
                    None => lost.push(s.of.clone()),
                },
                None => {}
            }
        }
        (out, lost)
    }

    /// The size a person has fixed for a part: by its number, or else by a word.
    pub fn get(&self, part: Part) -> Option<&Said> {
        self.parts
            .get(&part)
            .or_else(|| self.words.get(&part.word()))
    }

    /// The part whose number a record of the model has.
    pub(crate) fn numbered(&self, of: &str) -> Option<Part> {
        let mut all = self.parts.iter();
        all.find(|(_, s)| s.of == of).map(|(part, _)| *part)
    }

    /// Without the size a record of the model has.
    pub fn without(&self, of: &str) -> Fixed {
        let mut out = self.clone();
        out.parts.retain(|_, s| s.of != of);
        out.words.retain(|_, s| s.of != of);
        out
    }

    /// The records, those of parts first.
    pub fn all(&self) -> impl Iterator<Item = &Said> {
        self.parts.values().chain(self.words.values())
    }
}

/// What the cycle of design asks for beyond the rules.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Grown {
    /// The foundation stays of the kind it was first chosen of.
    pub kind: Option<FoundationKind>,
    /// The least sizes.
    pub sizes: BTreeMap<Part, Size>,
    /// What the piles under the column at a node have to carry together, kN of use: more than
    /// the loads that were reckoned on the way down.
    pub under: BTreeMap<(i64, i64), f64>,
    /// The largest distance of the piles along the outside walls on a raft, mm.
    pub pile_span_mm: Option<i64>,
    /// How much farther out the edge of a raft goes than the rules say, mm (PR 4.9).
    pub raft_out_mm: i64,
}

/// All that a frame is asked for beyond the rules.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wanted {
    pub fixed: Fixed,
    pub grown: Grown,
}

impl Wanted {
    /// The sides of a part the rules give `rule`, and whether a person has fixed them.
    pub fn sides(&self, part: Part, rule: [i64; 2]) -> ([i64; 2], bool) {
        if let Some(s) = self.fixed.get(part).and_then(|s| s.size.sides()) {
            return (s, true);
        }
        let grown = self.grown.sizes.get(&part).and_then(|s| s.sides());
        let grown = grown.unwrap_or(rule);
        ([0, 1].map(|k| rule[k].max(grown[k])), false)
    }

    /// How thick a part is that the rules give `rule`, and whether a person has fixed it.
    pub fn thick(&self, part: Part, rule: i64) -> (i64, bool) {
        if let Some(t) = self.fixed.get(part).and_then(|s| s.size.thick()) {
            return (t, true);
        }
        let grown = self.grown.sizes.get(&part).and_then(|s| s.thick());
        (rule.max(grown.unwrap_or(rule)), false)
    }
}

/// Why a size a person has fixed cannot be had, by the lines of the plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoRoom {
    /// A beam deeper than a door or a window under it leaves, or under the beam it lies on.
    Opening {
        of: String,
        /// Over the opening.
        beam: Seg,
        line: LineOf,
        h_mm: i64,
        most_mm: i64,
    },
    /// A beam lies on one that is less deep, and both are fixed.
    OnLess {
        of: String,
        beam: Seg,
        line: LineOf,
        h_mm: i64,
        on_of: String,
        on: Seg,
        on_line: LineOf,
        on_mm: i64,
    },
    /// A column stands in a door, a window or a stair; one of the sides `most_mm` does not.
    Column {
        of: String,
        at: (i64, i64),
        sides_mm: [i64; 2],
        most_mm: [i64; 2],
    },
}

/// The same for whoever fixed it: with the numbers of the frame there is, or else the axes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "why", rename_all = "snake_case")]
pub enum SizeRefused {
    /// The beam `at` has no room for the depth `h_mm`: `most_mm` fits.
    Opening {
        of: String,
        at: String,
        h_mm: i64,
        most_mm: i64,
    },
    /// The beam `at` lies on the beam `on`, which is less deep, and both are fixed.
    OnLess {
        of: String,
        at: String,
        h_mm: i64,
        on_of: String,
        on: String,
        on_mm: i64,
    },
    /// The column `at` closes a door, a window or a stair: `most_mm` does not.
    Column {
        of: String,
        at: String,
        sides_mm: [i64; 2],
        most_mm: [i64; 2],
    },
}

impl NoRoom {
    /// With the names of the frame of `p`; `axes` gives those of a stretch between two axes.
    pub(crate) fn named(self, p: &Project, axes: impl Fn(&Seg) -> String) -> SizeRefused {
        let s = &p.structure;
        let beam = |seg: &Seg, of: LineOf| {
            let here = s.beams.iter().find(|b| {
                let own = line(p, &b.a, &b.b);
                let on = part_of(p, b.id.as_str()) == Some(Part::Beam(of));
                on && own.is_some_and(|o| o.shared(seg).is_some())
            });
            here.map_or_else(|| axes(seg), |b| b.id.to_string())
        };
        match self {
            NoRoom::Opening {
                of,
                beam: seg,
                line,
                h_mm,
                most_mm,
            } => SizeRefused::Opening {
                at: beam(&seg, line),
                of,
                h_mm,
                most_mm,
            },
            NoRoom::OnLess {
                of,
                beam: seg,
                line,
                h_mm,
                on_of,
                on,
                on_line,
                on_mm,
            } => SizeRefused::OnLess {
                at: beam(&seg, line),
                on: beam(&on, on_line),
                of,
                h_mm,
                on_of,
                on_mm,
            },
            NoRoom::Column {
                of,
                at,
                sides_mm,
                most_mm,
            } => {
                let here = s.columns.iter().find(|c| place(p, &c.node) == Some(at));
                let on = Seg::between(at, at);
                SizeRefused::Column {
                    at: here.map_or_else(|| axes(&on), |c| c.id.to_string()),
                    of,
                    sides_mm,
                    most_mm,
                }
            }
        }
    }
}

/// Whether a column of the sides `s` at `at` leaves the doors, the windows and the stairs of the
/// house free on every storey it stands in, up to `storey`.
fn leaves_free(m: &Map, at: (i64, i64), storey: usize, s: [i64; 2]) -> bool {
    let from = |c: i64, side: i64| (c - side / 2, c - side / 2 + side);
    let own = [from(at.0, s[0]), from(at.1, s[1])];
    let opens = |l: usize| {
        m.walls[l].iter().any(|w| {
            let (lo, hi) = own[usize::from(!w.seg.along_x)];
            let mut heads = w.heads.iter();
            w.seg.hit(at).is_some() && heads.any(|(a, b, _)| *a < hi && lo < *b)
        })
    };
    let climbs = |l: usize| {
        let into = |(a, b): (i64, i64), lo: i64, hi: i64| b.min(hi) - a.max(lo);
        let deep =
            |w: &sikkatu_geom::ortho::Rect| into(own[0], w.x0, w.x1).min(into(own[1], w.y0, w.y1));
        let wells = m.wells.get(l + 1).into_iter().flatten();
        wells
            .map(deep)
            .any(|d| d > struct_rules().sizes.into_stair_mm)
    };
    (0..=storey.min(m.levels.len() - 1)).all(|l| !opens(l) && !climbs(l))
}

/// The largest column that is no larger than `s` and leaves the openings free: less along one
/// side where that is enough, never under `least`.
pub(crate) fn column_room(
    m: &Map,
    at: (i64, i64),
    storey: usize,
    s: [i64; 2],
    (least, step): ([i64; 2], i64),
) -> [i64; 2] {
    let less = |k: usize, by: i64| {
        let mut out = s;
        out[k] = (s[k] - by * step).max(least[k]);
        out
    };
    let tries = (s[0] - least[0]).max(s[1] - least[1]).max(0) / step + 1;
    for by in 0..=tries {
        let both = [less(0, by)[0], less(1, by)[1]];
        for t in [less(0, by), less(1, by), both] {
            if leaves_free(m, at, storey, t) {
                return t;
            }
        }
    }
    least
}

/// The concretes a frame can be of, each as the country sells it and as the norms call it; a
/// country without a list of its own has the classes of the package.
pub fn mixes(country: &Country, norms: &dyn NormPackage) -> Vec<(String, String)> {
    if country.concrete.is_empty() {
        let classes = norms.concrete_classes().into_iter();
        return classes.map(|c| (c.to_string(), c.to_string())).collect();
    }
    let rows = country.concrete.iter();
    let rows = rows.filter(|c| norms.concrete(&c.class).is_some());
    rows.map(|c| (c.grade.clone(), c.class.clone())).collect()
}

/// A concrete of [`mixes`] in one name: `fc' 280 ksc (B30)`.
pub fn mix_name((grade, class): &(String, String)) -> String {
    match grade == class {
        true => grade.clone(),
        false => format!("{grade} ({class})"),
    }
}

/// The concrete a person has named, of those of [`mixes`]: by its grade (`fc' 280 ksc`, or `280`
/// alone), by its class (`B30`), or by both as [`mix_name`] writes them.
pub fn mix(country: &Country, norms: &dyn NormPackage, said: &str) -> Option<(String, String)> {
    let plain = |s: &str| -> String {
        let of = s.chars().filter(|c| c.is_alphanumeric());
        // The letter of a class is the same to the eye in Cyrillic.
        let of = of.map(|c| match c {
            '\u{412}' | '\u{432}' => 'b',
            c => c,
        });
        of.flat_map(char::to_lowercase).collect()
    };
    let digits = |s: &str| -> String { s.chars().filter(char::is_ascii_digit).collect() };
    let all = mixes(country, norms);
    let want = plain(said);
    let same = |v: &str| !want.is_empty() && plain(v) == want;
    let number = |v: &str| !want.is_empty() && want == digits(said) && digits(v) == want;
    let by = |f: &dyn Fn(&(String, String)) -> bool| all.iter().find(|g| f(g)).cloned();
    by(&|g| same(&g.0))
        .or_else(|| by(&|g| same(&g.1)))
        .or_else(|| by(&|g| same(&mix_name(g))))
        .or_else(|| by(&|g| number(&g.0)))
}
