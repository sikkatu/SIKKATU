// SPDX-License-Identifier: AGPL-3.0-or-later
//! The foundation on driven piles: separate caps with grade beams between them, or a raft.
//!
//! The kind is chosen by the first rule that speaks:
//!
//! 1. the user asked for one (`design_settings.foundation`);
//! 2. the ground under the floor of the lowest storey would not hold a floor laid on it:
//!    in some borehole there is fill, peat, silt, soft clay or loose sand within
//!    `weak_depth_mm` under the bedding, deeper than what is stripped off the site - a
//!    raft, which is the floor itself;
//! 3. the caps nearly run together: they take more than `caps_share` of the outline, stand
//!    closer than `caps_gap_mm`, the piles of two of them would be too close, or a column
//!    needs more piles than a cap has - a raft;
//! 4. the report recommends a raft - a raft;
//! 5. the kind with less concrete, the slab of the floor on the ground counted with the
//!    caps; caps when they are even.
//!
//! Levels. A grade beam lies under the floor of the lowest storey and carries its outside
//! walls; the caps lie under the lowest of the grade beams and under the ground, all on
//! one level; the columns go down to them. A raft lies where the grade beams would.
//!
//! One pile of the catalogue serves the whole house: the one with the least concrete of
//! piles and caps. A single pile stands only under a column that grade beams hold from
//! both directions; a pair stands along the outside wall, or across the only grade beam.
//! A cap goes round its piles and is wider than its column.

use sikkatu_geom::ortho::{Mask, Raster, Rect};
use sikkatu_geom::{Poly, Pt};
use sikkatu_model::{BhId, FoundationKind, Geology};
use sikkatu_norms::country::CatalogPile;
use sikkatu_norms::ground::{Density, Ground, Row};
use sikkatu_norms::NormPackage;

use crate::loads::{block, Load};
use crate::map::Seg;
use crate::piles::{group, Driven, Length, NoPile, Want};
use crate::rules::{down_to, struct_rules, up};
use crate::sizes::{Part, Wanted};

/// A column as the foundation sees it.
#[derive(Clone, Debug)]
pub(crate) struct Post {
    pub at: (i64, i64),
    /// Along X and along Y.
    pub sides: [i64; 2],
    /// What comes down on a cap (with the grade beams) and on a raft (with its share of
    /// it).
    pub on_cap: Load,
    pub on_raft: Load,
}

/// What the foundation is chosen from.
pub(crate) struct Ask<'a> {
    pub posts: &'a [Post],
    /// The spans of the frame: where grade beams go; those with an outside wall of the
    /// lowest storey on them.
    pub spans: &'a [(Seg, bool)],
    /// The floor of the lowest storey, one contour for each piece of it, counterclockwise.
    pub floor: &'a [Poly],
    pub floor_z: i64,
    pub ground_z: i64,
    pub geology: &'a Geology,
    pub norms: &'a dyn NormPackage,
    pub catalogue: &'a [CatalogPile],
    pub bearing: &'a dyn Bearing,
    pub wish: Option<FoundationKind>,
    /// The sizes a person has fixed and those the cycle of design asks for.
    pub want: &'a Wanted,
    /// The walls with a facing that stands on the foundation, and how far from their axes the
    /// outside face of it is.
    pub faced: &'a [Faced],
    pub out_mm: i64,
}

/// A wall with a facing that stands on the foundation: its line, and on which side of it the
/// outside is, towards the larger coordinate, 1, or the smaller, -1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Faced {
    pub seg: Seg,
    pub sign: i64,
}

/// Whether a wall with a facing stands on a part of the line `s`.
pub(crate) fn on_one(all: &[Faced], s: &Seg) -> bool {
    let on = |f: &Seg| f.along_x == s.along_x && f.pos == s.pos && f.lo < s.hi && s.lo < f.hi;
    all.iter().any(|f| on(&f.seg))
}

/// How deep the grade beams `all`, each with its depth, are where the walls `faced` have a facing.
/// Those under it are as deep as the deepest of them: at a corner of the house one holds the end of
/// the other, and bricks crack where what they stand on is of two kinds. So are the beams that go
/// out of the house through the wide part of these, and the rest of the lines of all of them: a
/// line of beams is of one depth.
pub(crate) fn as_deep(faced: &[Faced], all: &[(Seg, i64)]) -> Vec<i64> {
    let out = |s: &Seg| {
        faced.iter().any(|f| {
            let crosses = f.seg.along_x != s.along_x && f.seg.lo <= s.pos && s.pos <= f.seg.hi;
            let far = if f.sign > 0 {
                s.hi - f.seg.pos
            } else {
                f.seg.pos - s.lo
            };
            let touches = s.lo <= f.seg.pos && f.seg.pos <= s.hi;
            crosses && touches && far > 0
        })
    };
    let mut lines: Vec<(bool, i64)> = Vec::new();
    for (s, _) in all.iter().filter(|(s, _)| on_one(faced, s) || out(s)) {
        lines.push((s.along_x, s.pos));
    }
    let of = |s: &Seg| lines.contains(&(s.along_x, s.pos));
    let deepest = all.iter().filter(|(s, _)| of(s)).map(|(_, h)| *h).max();
    let depth = |(s, h): &(Seg, i64)| if of(s) { deepest.unwrap_or(*h) } else { *h };
    all.iter().map(depth).collect()
}

/// What piles carry where: the report and the package, or a table of a test.
pub(crate) trait Bearing {
    /// The lengths of `pile` at the borehole with its head at `head_z`.
    fn lengths(&self, bh: &BhId, pile: &CatalogPile, head_z: i64) -> Vec<Driven>;
}

/// The columns nearest to one borehole and the piles under them.
#[derive(Clone, Debug)]
pub(crate) struct Zone {
    pub bh: BhId,
    pub pile: Driven,
}

/// A pile of the plan: where it stands, the column over it, the zone it is of.
#[derive(Clone, Debug)]
pub(crate) struct PileAt {
    pub at: (i64, i64),
    pub post: Option<usize>,
    pub zone: usize,
}

/// A grade beam: its line, width and depth.
#[derive(Clone, Debug)]
pub(crate) struct GradeBeam {
    pub seg: Seg,
    pub b_mm: i64,
    pub h_mm: i64,
}

#[derive(Clone, Debug)]
pub(crate) struct Foundation {
    pub kind: FoundationKind,
    /// The top of the caps or of the raft, where the columns begin.
    pub top_z: i64,
    pub thickness_mm: i64,
    pub grade_z: i64,
    pub grade: Vec<GradeBeam>,
    /// The caps, one for each column in order, or the pieces of the raft.
    pub plates: Vec<Poly>,
    pub pile: CatalogPile,
    pub head_z: i64,
    pub zones: Vec<Zone>,
    pub piles: Vec<PileAt>,
    pub concrete_m3: f64,
    /// Two columns whose caps run into each other or whose piles stand closer than the
    /// package allows.
    pub meet: Option<(usize, usize)>,
}

/// Weak ground under the floor: the borehole and the depths under its ground.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WeakGround {
    pub bh: BhId,
    pub top_mm: i64,
    pub bottom_mm: i64,
}

/// What decided.
#[derive(Clone, Debug, PartialEq)]
pub enum Why {
    /// The user asked for it; the ground that speaks against it, if any does, and the
    /// concrete of the caps and of the raft when both can be made.
    Asked {
        weak: Option<WeakGround>,
        both: Option<(f64, f64)>,
    },
    Weak(WeakGround),
    /// The share of the outline under the caps, the least gap between two of them.
    Crowded {
        share: f64,
        gap_mm: Option<i64>,
    },
    /// A column needs more piles than a cap has.
    ManyPiles,
    /// The page of the report.
    Report {
        page: u32,
    },
    Concrete {
        caps_m3: f64,
        raft_m3: f64,
    },
}

impl Why {
    pub fn rule(&self) -> u8 {
        match self {
            Why::Asked { .. } => 1,
            Why::Weak(_) => 2,
            Why::Crowded { .. } | Why::ManyPiles => 3,
            Why::Report { .. } => 4,
            Why::Concrete { .. } => 5,
        }
    }
}

/// Why there is no foundation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum NoFoundation {
    NoCapacity,
    /// These columns need more than `count_max` piles.
    TooMany(Vec<usize>),
    /// The caps of two columns, asked for by the user, would run into each other, or
    /// their piles stand too close.
    CapsMeet(usize, usize),
    /// The piles of two columns under a raft would stand too close.
    PilesMeet(usize, usize),
}

/// The distance between two rectangles, negative when they overlap.
fn gap(a: &Rect, b: &Rect) -> i64 {
    let x = (a.x0 - b.x1).max(b.x0 - a.x1);
    let y = (a.y0 - b.y1).max(b.y0 - a.y1);
    match (x > 0, y > 0) {
        (true, true) => ((x * x + y * y) as f64).sqrt() as i64,
        _ => x.max(y),
    }
}

/// `p` grown by `d` on every side.
pub(crate) fn grown(p: &Poly, d: i64) -> Option<Poly> {
    let ras = Raster::new(&[p], &[]);
    let cells: Vec<Poly> = ras
        .mask(p)
        .iter()
        .enumerate()
        .filter(|(_, on)| **on)
        .map(|(k, _)| ras.cell(k).grow(d).poly())
        .collect();
    let refs: Vec<&Poly> = cells.iter().collect();
    let big = Raster::new(&refs, &[]);
    let mut all: Mask = big.empty();
    for c in &cells {
        all = sikkatu_geom::ortho::or(&all, &big.mask(c));
    }
    big.outline(&big.filled(&all))
}

impl Ask<'_> {
    /// The borehole nearest to a point.
    fn nearest(&self, q: (i64, i64)) -> Option<&BhId> {
        let far = |b: &sikkatu_model::Borehole| {
            let (dx, dy) = (i128::from(b.x_mm.0 - q.0), i128::from(b.y_mm.0 - q.1));
            dx * dx + dy * dy
        };
        self.geology
            .boreholes
            .iter()
            .min_by_key(|b| (far(b), b.id.as_str().to_string()))
            .map(|b| &b.id)
    }

    /// Whether the floor lies left, right, below and above of a column.
    fn round(&self, q: (i64, i64)) -> [bool; 4] {
        let on = |dx: i64, dy: i64| {
            let p = Pt::new(q.0 + dx, q.1 + dy);
            self.floor.iter().any(|f| f.contains(p))
        };
        let (sw, se, nw, ne) = (on(-1, -1), on(1, -1), on(-1, 1), on(1, 1));
        [sw || nw, se || ne, sw || se, nw || ne]
    }

    /// The spans of the frame that end at a column, or pass it, along x and along y: the
    /// longest of each.
    fn spans_at(&self, q: (i64, i64)) -> [i64; 2] {
        [true, false].map(|along_x| {
            self.spans
                .iter()
                .filter(|(s, _)| s.along_x == along_x && s.hit(q).is_some())
                .map(|(s, _)| s.span())
                .max()
                .unwrap_or(0)
        })
    }

    /// Which way the pair of a group lies at a column (`true` along x) and on which side
    /// the third pile stands.
    fn turn(&self, q: (i64, i64)) -> (bool, i64) {
        let [left, right, below, above] = self.round(q);
        let [x, y] = self.spans_at(q);
        let along_x = match (left && right, below && above) {
            // One grade beam alone: the pair stands across it.
            _ if y == 0 => false,
            _ if x == 0 => true,
            (true, false) => true,
            (false, true) => false,
            // A corner, or inside: along the longer span.
            _ => x >= y,
        };
        let inside = if along_x {
            above || !below
        } else {
            right || !left
        };
        (along_x, if inside { 1 } else { -1 })
    }

    /// `n` piles `spacing` apart under a column.
    fn placed(&self, q: (i64, i64), n: usize, spacing: i64) -> Vec<(i64, i64)> {
        let (along_x, side) = self.turn(q);
        group(n, spacing)
            .into_iter()
            .map(|(u, v)| {
                if along_x {
                    (q.0 + u, q.1 + v * side)
                } else {
                    (q.0 + v * side, q.1 + u)
                }
            })
            .collect()
    }

    /// One length for each zone and the number of piles under each column, for heads at
    /// `head_z` and loads `kn` with caps of `cap_kn`.
    #[allow(clippy::type_complexity)]
    fn numbers(
        &self,
        pile: &CatalogPile,
        head_z: i64,
        load: &dyn Fn(&Post) -> f64,
        cap_kn: &dyn Fn(&Post) -> Vec<f64>,
        least: &dyn Fn(&Post) -> usize,
    ) -> Result<(Vec<Zone>, Vec<(usize, usize)>), NoFoundation> {
        let max = struct_rules().pile.count_max;
        let mut zones: Vec<Zone> = Vec::new();
        let mut under = vec![(0usize, 0usize); self.posts.len()];
        let mut of: std::collections::BTreeMap<&str, Vec<usize>> = Default::default();
        for (i, p) in self.posts.iter().enumerate() {
            let bh = self.nearest(p.at).ok_or(NoFoundation::NoCapacity)?;
            of.entry(bh.as_str()).or_default().push(i);
        }
        let mut many = Vec::new();
        let mut none = false;
        for posts in of.values() {
            let bh = self
                .nearest(self.posts[posts[0]].at)
                .ok_or(NoFoundation::NoCapacity)?;
            let driven = self.bearing.lengths(bh, pile, head_z);
            let lengths: Vec<Length> = driven
                .iter()
                .map(|d| Length {
                    length_mm: d.length_mm,
                    allow_kn: d.allow.kn,
                })
                .collect();
            let wants: Vec<Want> = posts
                .iter()
                .map(|&i| Want {
                    kn: (load(&self.posts[i]) * struct_rules().loads.margin)
                        .max(self.found_under(&self.posts[i])),
                    cap_kn: cap_kn(&self.posts[i]),
                    least: least(&self.posts[i]),
                })
                .collect();
            match crate::piles::pick(&lengths, &wants, max) {
                Ok((k, counts)) => {
                    for (&i, n) in posts.iter().zip(counts) {
                        under[i] = (zones.len(), n);
                    }
                    zones.push(Zone {
                        bh: bh.clone(),
                        pile: driven[k].clone(),
                    });
                }
                Err(NoPile::TooMany(at)) => many.extend(at.into_iter().map(|k| posts[k])),
                Err(NoPile::NoCapacity) => none = true,
            }
        }
        many.sort_unstable();
        match (none, many.is_empty()) {
            (true, _) => Err(NoFoundation::NoCapacity),
            (_, false) => Err(NoFoundation::TooMany(many)),
            _ => Ok((zones, under)),
        }
    }

    /// What the analysis has found to come to the piles under a column, where that was more
    /// than they carry.
    fn found_under(&self, p: &Post) -> f64 {
        self.want.grown.under.get(&p.at).copied().unwrap_or(0.0)
    }

    fn grade_beams(&self) -> Vec<GradeBeam> {
        let r = &struct_rules().grade_beam;
        // No wider for its depth than two legs of a stirrup hold.
        let widest = down_to(struct_rules().sizes.grade_beam_max_mm[0], r.step_mm);
        let wide = |h: i64| {
            let b = up((h as f64 / r.depth_to_width).ceil() as i64, r.step_mm);
            b.min(widest).max(r.b_min_mm)
        };
        let all: Vec<(Seg, [i64; 2], bool)> = self
            .spans
            .iter()
            .map(|(s, _)| {
                // One depth along a line, by its longest span.
                let span = self
                    .spans
                    .iter()
                    .filter(|(o, _)| o.along_x == s.along_x && o.pos == s.pos)
                    .map(|(o, _)| o.span())
                    .max()
                    .unwrap_or(0);
                let h_mm = up(span.div_euclid(r.span_share), r.step_mm).max(r.h_min_mm);
                let part = Part::Grade {
                    along_x: s.along_x,
                    pos: s.pos,
                };
                let (sides, fixed) = self.want.sides(part, [r.b_min_mm, h_mm]);
                (*s, sides, fixed)
            })
            .collect();
        let depths: Vec<(Seg, i64)> = all.iter().map(|(s, [_, h], _)| (*s, *h)).collect();
        let depths = as_deep(self.faced, &depths);
        let of = |((seg, [b_mm, own], fixed), deep): ((Seg, [i64; 2], bool), i64)| {
            let h_mm = if fixed { own } else { deep };
            GradeBeam {
                seg,
                b_mm: if fixed { b_mm } else { b_mm.max(wide(h_mm)) },
                h_mm,
            }
        };
        all.into_iter().zip(depths).map(of).collect()
    }

    /// Two columns whose plates overlap or whose piles stand closer than `least`.
    fn meeting(&self, plates: &[Rect], piles: &[PileAt], least: f64) -> Option<(usize, usize)> {
        for (i, a) in plates.iter().enumerate() {
            if let Some(j) = plates[..i].iter().position(|b| a.overlap(b) > 0) {
                return Some((j, i));
            }
        }
        // A pile between columns counts with the nearest of them.
        let owner = |p: &PileAt| {
            let far = |q: (i64, i64)| (q.0 - p.at.0).pow(2) + (q.1 - p.at.1).pow(2);
            let near = || (0..self.posts.len()).min_by_key(|&k| far(self.posts[k].at));
            p.post.or_else(near).unwrap_or(0)
        };
        for (i, a) in piles.iter().enumerate() {
            for b in piles[..i]
                .iter()
                .filter(|b| b.post != a.post || a.post.is_none())
            {
                let (dx, dy) = ((a.at.0 - b.at.0) as f64, (a.at.1 - b.at.1) as f64);
                if (dx * dx + dy * dy).sqrt() + 1.0 < least {
                    return Some((owner(b), owner(a)));
                }
            }
        }
        None
    }

    /// The least distance of the axes of two piles of `side`.
    fn apart(&self, side: i64) -> f64 {
        self.norms.pile_layout().spacing_sides * side as f64
    }

    /// The side of a column along a beam.
    fn side_of(&self, q: (i64, i64), along_x: bool) -> i64 {
        let post = self.posts.iter().find(|p| p.at == q);
        post.map_or(0, |p| p.sides[usize::from(!along_x)])
    }

    /// Caps on piles of `pile`.
    fn caps(&self, pile: &CatalogPile) -> Result<Foundation, NoFoundation> {
        let r = struct_rules();
        let side = pile.spec.side_mm;
        let grade = self.grade_beams();
        let grade_z = self.floor_z - r.ground_floor.build_up_mm;
        let deepest = grade.iter().map(|g| g.h_mm).max().unwrap_or(0);
        let top_z = (grade_z - deepest).min(self.ground_z - r.cap.under_ground_mm);
        let spacing = up(self.apart(side).ceil() as i64, r.cap.step_mm);
        let rule =
            up(spacing / 2 + r.cap.over_half_spacing_mm, r.cap.step_mm).max(r.cap.thickness_min_mm);
        let (thickness_mm, _) = self.want.thick(Part::Caps, rule);
        let head_z = top_z - thickness_mm + r.pile.into_cap_mm;
        let edge = {
            let over =
                ((side as f64 * r.cap.overhang_sides).ceil() as i64).max(r.cap.overhang_min_mm);
            up(side + 2 * over, r.cap.step_mm) / 2
        };
        // Round every pile, and round the column: its bars pass inside those of the cap, and
        // its formwork stands on it. Over one pile it goes as far beyond the column on all its
        // sides: in its corners the bars of the column stand between the ends of its rings.
        let plate = |post: &Post, at: (i64, i64), piles: &[(i64, i64)]| {
            let alone = if piles.len() == 1 { edge } else { 0 };
            let ledge = post.sides.map(|s| alone - s / 2);
            let ledge = ledge[0].max(ledge[1]).max(r.cap.ledge_mm);
            let own = post.sides.map(|s| up(s + 2 * ledge, r.cap.step_mm) / 2);
            let xs = || piles.iter().map(|q| q.0);
            let ys = || piles.iter().map(|q| q.1);
            Rect::new(
                (xs().min().unwrap_or(at.0) - edge).min(at.0 - own[0]),
                (ys().min().unwrap_or(at.1) - edge).min(at.1 - own[1]),
                (xs().max().unwrap_or(at.0) + edge).max(at.0 + own[0]),
                (ys().max().unwrap_or(at.1) + edge).max(at.1 + own[1]),
            )
        };
        let cap_kn = |p: &Post| -> Vec<f64> {
            (1..=r.pile.count_max)
                .map(|n| plate(p, (0, 0), &group(n, spacing)))
                .map(|q| block(q.area(), thickness_mm).service())
                .collect()
        };
        let least = |p: &Post| {
            let [x, y] = self.spans_at(p.at);
            if x > 0 && y > 0 {
                1
            } else {
                2
            }
        };
        let (zones, under) =
            self.numbers(pile, head_z, &|p| p.on_cap.service(), &cap_kn, &least)?;
        let mut piles = Vec::new();
        let mut rects = Vec::new();
        for (i, (p, &(zone, n))) in self.posts.iter().zip(&under).enumerate() {
            let at = self.placed(p.at, n, spacing);
            rects.push(plate(p, p.at, &at));
            piles.extend(at.into_iter().map(|at| PileAt {
                at,
                post: Some(i),
                zone,
            }));
        }
        let caps: f64 = rects.iter().map(|q| volume(q.area(), thickness_mm)).sum();
        let beams: f64 = grade
            .iter()
            .map(|g| {
                let ends = g.seg.ends().map(|q| self.side_of(q, g.seg.along_x) / 2);
                let clear = (g.seg.span() - ends[0] - ends[1]).max(0);
                let flank = self.flank_mm(&g.seg, g.b_mm);
                let area = clear * g.b_mm + g.seg.span() * flank;
                volume(i128::from(area), g.h_mm)
            })
            .sum();
        Ok(Foundation {
            kind: FoundationKind::PileCaps,
            top_z,
            thickness_mm,
            grade_z,
            grade,
            plates: rects.iter().map(Rect::poly).collect(),
            pile: pile.clone(),
            head_z,
            zones,
            meet: self.meeting(&rects, &piles, self.apart(side)),
            piles,
            concrete_m3: caps + beams + volume(self.floor_area(), r.ground_floor.slab_mm),
        })
    }

    /// How much wider a grade beam `b_mm` wide is under a facing; 0 without one.
    fn flank_mm(&self, s: &Seg, b_mm: i64) -> i64 {
        match on_one(self.faced, s) {
            true => (self.out_mm - b_mm / 2).max(0),
            false => 0,
        }
    }

    fn floor_area(&self) -> i128 {
        self.floor.iter().map(Poly::area).sum()
    }

    /// A raft on piles of `pile`: groups under the columns, and single ones along the
    /// outside walls where two would stand too far apart.
    fn raft(&self, pile: &CatalogPile) -> Result<Foundation, NoFoundation> {
        let r = struct_rules();
        let side = pile.spec.side_mm;
        let top_z = self.floor_z - r.ground_floor.build_up_mm;
        let (thickness_mm, _) = self.want.thick(Part::Raft, r.raft.thickness_mm);
        let head_z = top_z - thickness_mm + r.pile.into_cap_mm;
        let spacing = up(self.apart(side).ceil() as i64, r.cap.step_mm);
        let (zones, under) = self.numbers(
            pile,
            head_z,
            &|p| p.on_raft.service(),
            &|_| Vec::new(),
            &|_| 1,
        )?;
        let mut piles: Vec<PileAt> = Vec::new();
        for (i, (p, &(zone, n))) in self.posts.iter().zip(&under).enumerate() {
            piles.extend(self.placed(p.at, n, spacing).into_iter().map(|at| PileAt {
                at,
                post: Some(i),
                zone,
            }));
        }
        // Along the outside walls.
        let apart = self.want.grown.pile_span_mm.unwrap_or(r.raft.pile_span_mm);
        let mut between = Vec::new();
        for (s, wall) in self.spans.iter().filter(|(_, wall)| *wall) {
            debug_assert!(*wall);
            let mut on: Vec<i64> = piles
                .iter()
                .filter_map(|p| s.hit(p.at))
                .chain([s.lo, s.hi])
                .collect();
            on.sort_unstable();
            on.dedup();
            for w in on.windows(2) {
                let parts = up(w[1] - w[0], apart) / apart;
                for k in 1..parts {
                    let at = s.at(w[0] + (w[1] - w[0]) * k / parts);
                    let zone = self
                        .nearest(at)
                        .and_then(|bh| zones.iter().position(|z| z.bh == *bh))
                        .unwrap_or(0);
                    between.push(PileAt {
                        at,
                        post: None,
                        zone,
                    });
                }
            }
        }
        piles.extend(between);
        // The edge goes round every pile.
        let over = ((side as f64 * r.cap.overhang_sides).ceil() as i64).max(r.cap.overhang_min_mm);
        let widest = self.posts.iter().flat_map(|p| p.sides).max().unwrap_or(0);
        let beyond = sikkatu_model::catalog::wall_data().raft_beyond_mm;
        let reach = if self.faced.is_empty() {
            0
        } else {
            self.out_mm + beyond
        };
        let mut out = (r.raft.overhang_mm + widest / 2).max(up(reach, r.cap.step_mm));
        for p in &piles {
            let beyond = self
                .floor
                .iter()
                .map(|f| outside(f, p.at))
                .min()
                .unwrap_or(0);
            if beyond > 0 {
                out = out.max(up(beyond + side / 2 + over, r.cap.step_mm));
            }
        }
        let out = out + self.want.grown.raft_out_mm;
        let plates: Vec<Poly> = self.floor.iter().filter_map(|f| grown(f, out)).collect();
        let area: i128 = plates.iter().map(Poly::area).sum();
        Ok(Foundation {
            kind: FoundationKind::Raft,
            top_z,
            thickness_mm,
            grade_z: top_z,
            grade: Vec::new(),
            plates,
            pile: pile.clone(),
            head_z,
            zones,
            meet: self.meeting(&[], &piles, self.apart(side)),
            piles,
            concrete_m3: volume(area, thickness_mm),
        })
    }

    /// The best of `make` over the catalogue: the least concrete with its piles, one
    /// whose piles keep their distance before one where they do not.
    fn best(
        &self,
        make: impl Fn(&CatalogPile) -> Result<Foundation, NoFoundation>,
    ) -> Result<Foundation, NoFoundation> {
        let mut best: Option<((bool, f64), Foundation)> = None;
        let mut why: Option<NoFoundation> = None;
        for pile in self.catalogue {
            match make(pile) {
                Ok(f) => {
                    let section = i128::from(pile.spec.side_mm) * i128::from(pile.spec.side_mm);
                    let long: i64 = f.piles.iter().map(|p| f.zones[p.zone].pile.length_mm).sum();
                    let key = (f.meet.is_some(), f.concrete_m3 + volume(section, long));
                    let better = |b: &(bool, f64)| {
                        (key.0, b.0) == (false, true) || key.0 == b.0 && key.1 < b.1 - 1e-9
                    };
                    if best.as_ref().is_none_or(|b| better(&b.0)) {
                        best = Some((key, f));
                    }
                }
                // That a stronger pile would do says more than that none holds.
                Err(e) => match (&why, &e) {
                    (None | Some(NoFoundation::NoCapacity), _) => why = Some(e),
                    (Some(NoFoundation::TooMany(a)), NoFoundation::TooMany(b))
                        if b.len() < a.len() =>
                    {
                        why = Some(e);
                    }
                    _ => {}
                },
            }
        }
        match best {
            Some((_, f)) => Ok(f),
            None => Err(why.unwrap_or(NoFoundation::NoCapacity)),
        }
    }

    /// Ground that would not hold a floor laid on it.
    fn weak(&self) -> Option<WeakGround> {
        let r = &struct_rules().choice;
        let g = &struct_rules().ground_floor;
        let bed = self.floor_z - g.build_up_mm - g.slab_mm - g.bedding_mm;
        self.geology.boreholes.iter().find_map(|b| {
            let from = (b.ground_z_mm.0 - bed).max(0);
            let to = b.ground_z_mm.0 - (bed - r.weak_depth_mm);
            self.norms
                .strata(self.geology, &b.id)?
                .into_iter()
                .find(|s| {
                    let soft = match &s.ground {
                        Ground::Weak => true,
                        Ground::Unknown => false,
                        Ground::Firm { rows, .. } => rows.iter().any(|x| match x {
                            Row::Clay { il, .. } => *il > r.weak_il,
                            Row::Sand { density, .. } => *density == Density::Loose,
                        }),
                    };
                    soft && s.bottom_mm > r.strip_mm && s.top_mm < to && from < s.bottom_mm
                })
                .map(|s| WeakGround {
                    bh: b.id.clone(),
                    top_mm: s.top_mm,
                    bottom_mm: s.bottom_mm,
                })
        })
    }

    /// The share of the outline under the caps, the least gap between two of them.
    fn crowd(&self, f: &Foundation) -> (f64, Option<i64>) {
        let rects: Vec<Rect> = f.plates.iter().filter_map(Rect::of_poly).collect();
        let area: i128 = rects.iter().map(Rect::area).sum();
        let least = rects
            .iter()
            .enumerate()
            .flat_map(|(i, a)| rects[..i].iter().map(move |b| gap(a, b)))
            .min();
        (area as f64 / self.floor_area().max(1) as f64, least)
    }

    /// The best raft, its piles as far apart as they have to be.
    fn a_raft(&self) -> Result<Foundation, NoFoundation> {
        let f = self.best(|p| self.raft(p))?;
        match f.meet {
            Some((i, j)) => Err(NoFoundation::PilesMeet(i, j)),
            None => Ok(f),
        }
    }

    /// The best foundation of a kind that was chosen before.
    pub fn of_kind(&self, kind: FoundationKind) -> Result<Foundation, NoFoundation> {
        if kind == FoundationKind::Raft {
            return self.a_raft();
        }
        let f = self.best(|p| self.caps(p))?;
        match f.meet {
            Some((i, j)) => Err(NoFoundation::CapsMeet(i, j)),
            None => Ok(f),
        }
    }

    /// The foundation and what decided it.
    pub fn choose(&self) -> Result<(Foundation, Why), NoFoundation> {
        let r = &struct_rules().choice;
        let weak = self.weak();
        let caps = self.best(|p| self.caps(p));
        let raft = || self.a_raft();
        match self.wish {
            Some(FoundationKind::Raft) => {
                let f = raft()?;
                let caps = caps.ok().filter(|c| c.meet.is_none());
                let both = caps.map(|c| (c.concrete_m3, f.concrete_m3));
                return Ok((f, Why::Asked { weak: None, both }));
            }
            Some(FoundationKind::PileCaps) => {
                let f = caps?;
                if let Some((i, j)) = f.meet {
                    return Err(NoFoundation::CapsMeet(i, j));
                }
                let both = raft().ok().map(|r| (f.concrete_m3, r.concrete_m3));
                return Ok((f, Why::Asked { weak, both }));
            }
            None => {}
        }
        if let Some(w) = weak {
            return Ok((raft()?, Why::Weak(w)));
        }
        let caps = match caps {
            Ok(f) => f,
            Err(NoFoundation::TooMany(at)) => {
                return match raft() {
                    Ok(f) => Ok((f, Why::ManyPiles)),
                    Err(_) => Err(NoFoundation::TooMany(at)),
                };
            }
            Err(e) => return Err(e),
        };
        let (share, gap_mm) = self.crowd(&caps);
        let close = gap_mm.is_some_and(|g| g < r.caps_gap_mm);
        if share > r.caps_share || close || caps.meet.is_some() {
            return Ok((raft()?, Why::Crowded { share, gap_mm }));
        }
        if let Some(page) = advised(self.geology, &r.raft_words) {
            return Ok((raft()?, Why::Report { page }));
        }
        let raft_m3 = match raft() {
            Ok(f) if f.concrete_m3 < caps.concrete_m3 - 1e-9 => {
                let why = Why::Concrete {
                    caps_m3: caps.concrete_m3,
                    raft_m3: f.concrete_m3,
                };
                return Ok((f, why));
            }
            Ok(f) => f.concrete_m3,
            Err(_) => f64::INFINITY,
        };
        let why = Why::Concrete {
            caps_m3: caps.concrete_m3,
            raft_m3,
        };
        Ok((caps, why))
    }
}

/// The page where the report advises what `words` name: a sentence of its recommendations
/// with one of them and none of `not_words`. A raft is advised only by its own words: what
/// lies under it is not a footing.
pub(crate) fn advised(g: &Geology, words: &[String]) -> Option<u32> {
    let r = &struct_rules().choice;
    g.recommendations.iter().find_map(|x| {
        let says = x
            .text
            .split(['.', ';', '\n', '\u{3002}', '\u{ff1b}'])
            .any(|s| {
                let s = s.to_lowercase();
                let has = |w: &[String]| w.iter().any(|w| s.contains(w.as_str()));
                has(words) && !has(&r.not_words)
            });
        says.then_some(x.page)
    })
}

/// The page where the report advises a foundation without piles, which the program does not
/// design.
pub(crate) fn shallow_advised(g: &Geology) -> Option<u32> {
    let r = &struct_rules().choice;
    match advised(g, &r.raft_words) {
        Some(_) => None,
        None => advised(g, &r.shallow_words),
    }
}

/// A volume in cubic metres.
fn volume(area_mm2: i128, height_mm: i64) -> f64 {
    (area_mm2 * i128::from(height_mm)) as f64 * 1e-9
}

/// How far a point lies outside a contour, along x or y; 0 inside.
fn outside(p: &Poly, q: (i64, i64)) -> i64 {
    if p.contains(Pt::new(q.0, q.1)) {
        return 0;
    }
    p.sides()
        .map(|(a, b)| {
            let dx = (a.x.min(b.x) - q.0).max(q.0 - a.x.max(b.x)).max(0);
            let dy = (a.y.min(b.y) - q.1).max(q.1 - a.y.max(b.y)).max(0);
            dx.max(dy)
        })
        .min()
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use serde::Deserialize;
    use sikkatu_model::PileInstall;
    use sikkatu_norms::pile::{Allowed, Limit, PileSpec};

    use super::*;

    /// `tests/foundation/fcNN.json`: a grid of columns, one pile and what it carries by its
    /// length, the report, and what comes of it by a separate calculation.
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Case {
        what: String,
        floor_z_mm: i64,
        ground_z_mm: i64,
        column_side_mm: i64,
        columns: Vec<At>,
        pile: One,
        #[serde(rename = "q_allow_kN")]
        q_allow_kn: BTreeMap<String, f64>,
        geology: Geology,
        #[serde(default)]
        foundation: Option<FoundationKind>,
        expected: Expected,
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct At {
        at: (i64, i64),
        #[serde(rename = "cap_kN")]
        cap_kn: f64,
        #[serde(rename = "raft_kN")]
        raft_kn: f64,
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct One {
        side_mm: i64,
        concrete: String,
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Expected {
        kind: FoundationKind,
        rule: u8,
        #[serde(default)]
        weak: Option<Weak>,
        #[serde(default)]
        page: Option<u32>,
        length_mm: i64,
        piles: usize,
        under_columns: Vec<usize>,
        #[serde(default)]
        caps_m3: Option<f64>,
        #[serde(default)]
        caps_share_pct: Option<f64>,
        #[serde(default)]
        caps_gap_mm: Option<i64>,
        #[serde(default)]
        raft_m3: Option<f64>,
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Weak {
        borehole: BhId,
        top_mm: i64,
        bottom_mm: i64,
    }

    /// The table of the case, whatever the borehole and the head.
    struct Table(Vec<(i64, f64)>);

    impl Bearing for Table {
        fn lengths(&self, _: &BhId, _: &CatalogPile, _: i64) -> Vec<Driven> {
            let driven = |&(length_mm, kn): &(i64, f64)| Driven {
                length_mm,
                tip_mm: length_mm,
                allow: Allowed {
                    kn,
                    by: Limit::Soil,
                    install: PileInstall::Driven,
                },
            };
            self.0.iter().map(driven).collect()
        }
    }

    fn cases() -> Vec<(String, Case)> {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../tests/foundation");
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
            .filter(|n| n.starts_with("fc") && n.ends_with(".json"))
            .collect();
        names.sort();
        let read = |n: &String| {
            let text = std::fs::read_to_string(format!("{dir}/{n}")).unwrap();
            serde_json::from_str(&text).unwrap_or_else(|e| panic!("{n}: {e}"))
        };
        names.iter().map(|n| (n.clone(), read(n))).collect()
    }

    /// What the choice is made from: the spans of the grid with its outline as the floor.
    fn with_ask<T>(c: &Case, f: impl FnOnce(&Ask) -> T) -> T {
        let line = |v: fn(&At) -> i64| -> Vec<i64> {
            let all: BTreeSet<i64> = c.columns.iter().map(v).collect();
            all.into_iter().collect()
        };
        let (xs, ys) = (line(|p| p.at.0), line(|p| p.at.1));
        let ends = |v: &[i64]| [v[0], v[v.len() - 1]];
        let mut spans: Vec<(Seg, bool)> = Vec::new();
        for (along_x, along, across) in [(true, &xs, &ys), (false, &ys, &xs)] {
            for &pos in across {
                for w in along.windows(2) {
                    let (lo, hi) = (w[0], w[1]);
                    let seg = Seg {
                        along_x,
                        pos,
                        lo,
                        hi,
                    };
                    spans.push((seg, ends(across).contains(&pos)));
                }
            }
        }
        let posts: Vec<Post> = c
            .columns
            .iter()
            .map(|p| Post {
                at: p.at,
                sides: [c.column_side_mm; 2],
                on_cap: Load::of(0, p.cap_kn),
                on_raft: Load::of(0, p.raft_kn),
            })
            .collect();
        let [x0, x1] = ends(&xs);
        let [y0, y1] = ends(&ys);
        let pile = CatalogPile {
            id: "pile".into(),
            grade: None,
            spec: PileSpec {
                side_mm: c.pile.side_mm,
                concrete: c.pile.concrete.clone(),
                rebar: None,
                prestress_mpa: None,
                maker_kn: None,
            },
            from_mm: 1000,
            to_mm: 24000,
            step_mm: 1000,
            jointed_to_mm: 24000,
        };
        let table = c.q_allow_kn.iter().map(|(l, q)| (l.parse().unwrap(), *q));
        f(&Ask {
            posts: &posts,
            spans: &spans,
            floor: &[Rect::new(x0, y0, x1, y1).poly()],
            floor_z: c.floor_z_mm,
            ground_z: c.ground_z_mm,
            geology: &c.geology,
            norms: sikkatu_norms::package("sp-ru").unwrap(),
            catalogue: &[pile],
            bearing: &Table(table.collect()),
            wish: c.foundation,
            want: &Wanted::default(),
            faced: &[],
            out_mm: 0,
        })
    }

    /// The five rules of the choice and both sides of their borders.
    #[test]
    fn foundation_choice() {
        let mut rules: BTreeSet<u8> = BTreeSet::new();
        let near = |got: f64, want: f64| (got - want).abs() <= 0.01 * want;
        for (name, c) in cases() {
            let e = &c.expected;
            with_ask(&c, |ask| {
                let (f, why) = ask.choose().unwrap_or_else(|x| panic!("{name}: {x:?}"));
                assert_eq!((f.kind, why.rule()), (e.kind, e.rule), "{name}: {why:?}");
                let weak = match &why {
                    Why::Weak(w) => Some(w),
                    Why::Asked { weak, both } => {
                        let both = both.expect("both can be made");
                        let want = (e.caps_m3.unwrap(), e.raft_m3.unwrap());
                        assert!(near(both.0, want.0) && near(both.1, want.1), "{name}");
                        weak.as_ref()
                    }
                    _ => None,
                };
                let weak = weak.map(|w| (w.bh.as_str(), w.top_mm, w.bottom_mm));
                let want = e.weak.as_ref();
                let want = want.map(|w| (w.borehole.as_str(), w.top_mm, w.bottom_mm));
                assert_eq!(weak, want, "{name}");
                let page = match why {
                    Why::Report { page } => Some(page),
                    _ => None,
                };
                assert_eq!(page, e.page, "{name}");
                assert_eq!(f.piles.len(), e.piles, "{name}: {}", c.what);
                for z in &f.zones {
                    assert_eq!(z.pile.length_mm, e.length_mm, "{name}");
                }
                let under: Vec<usize> = (0..c.columns.len())
                    .map(|i| f.piles.iter().filter(|p| p.post == Some(i)).count())
                    .collect();
                assert_eq!(under, e.under_columns, "{name}");
                // The concrete of both kinds within 1 %, the caps by their share and gap.
                let caps = ask.caps(&ask.catalogue[0]);
                assert_eq!(caps.is_ok(), e.caps_m3.is_some(), "{name}");
                if let (Ok(f), Some(want)) = (&caps, e.caps_m3) {
                    assert!(near(f.concrete_m3, want), "{name}: {} m3", f.concrete_m3);
                    let (share, gap) = ask.crowd(f);
                    let pct = (share * 10000.0).round() / 100.0;
                    assert_eq!(
                        (Some(pct), gap),
                        (e.caps_share_pct, e.caps_gap_mm),
                        "{name}"
                    );
                }
                if let (Ok(f), Some(want)) = (ask.raft(&ask.catalogue[0]), e.raft_m3) {
                    assert!(near(f.concrete_m3, want), "{name}: {} m3", f.concrete_m3);
                }
            });
            rules.insert(e.rule);
        }
        assert_eq!(rules, BTreeSet::from([1, 2, 3, 4, 5]));
        assert!(cases().len() >= 17);
    }

    /// Two columns 1110 mm apart: piles of 400 mm need 1200 between their axes. Thinner
    /// ones of the catalogue are taken, though they cost more concrete; without them there
    /// is no foundation, and the two columns are named.
    #[test]
    fn piles_keep_their_distance() {
        let mut all = cases();
        let at = all.iter().position(|c| c.0 == "fc03-gap-300.json").unwrap();
        let mut c = all.remove(at).1;
        for p in &mut c.columns {
            p.at.0 += if p.at.0 > 0 { 360 } else { 0 };
        }
        c.pile.side_mm = 400;
        let refused = |c: &Case| with_ask(c, |a| a.choose().map(|x| x.1).unwrap_err());
        assert_eq!(refused(&c), NoFoundation::PilesMeet(0, 1));
        c.foundation = Some(FoundationKind::Raft);
        assert_eq!(refused(&c), NoFoundation::PilesMeet(0, 1));
        c.foundation = Some(FoundationKind::PileCaps);
        assert_eq!(refused(&c), NoFoundation::CapsMeet(0, 1));
        with_ask(&c, |a| {
            let mut two = [a.catalogue[0].clone(), a.catalogue[0].clone()];
            two[1].id = "thin".into();
            two[1].spec.side_mm = 350;
            let a = Ask {
                catalogue: &two,
                ..*a
            };
            assert_eq!(a.choose().unwrap().0.pile.id, "thin");
        });
    }

    /// What the report says of a raft and of a foundation without piles.
    #[test]
    fn the_report_is_read_by_its_sentences() {
        let raft = &struct_rules().choice.raft_words;
        let said = |text: &str| {
            let mut g = Geology::default();
            g.recommendations.push(sikkatu_model::Recommendation {
                text: text.into(),
                page: 7,
            });
            (advised(&g, raft), shallow_advised(&g))
        };
        let (yes, no) = (Some(7), None);
        for (text, want) in [
            ("Piled raft is recommended.", (yes, no)),
            ("A raft foundation is not recommended. Use driven piles.", (no, no)),
            ("It is recommended to primarily use spread foundations.", (no, yes)),
            ("If spread footings are used, check the settlement.", (no, no)),
            // The recommendations of reports in the other languages.
            ("\u{0E04}\u{0E27}\u{0E23}\u{0E43}\u{0E0A}\u{0E49}\u{0E10}\u{0E32}\u{0E19}\u{0E23}\u{0E32}\u{0E01}\u{0E41}\u{0E1C}\u{0E48}\u{0E1B}\u{0E39}\u{0E1E}\u{0E23}\u{0E21}", (yes, no)),
            ("\u{0E04}\u{0E27}\u{0E23}\u{0E43}\u{0E0A}\u{0E49}\u{0E10}\u{0E32}\u{0E19}\u{0E23}\u{0E32}\u{0E01}\u{0E41}\u{0E1C}\u{0E48}", (no, yes)),
            ("\u{5EFA}\u{8BAE}\u{91C7}\u{7528}\u{6869}\u{7B4F}\u{57FA}\u{7840}", (yes, no)),
            ("\u{4E0D}\u{5B9C}\u{91C7}\u{7528}\u{7B4F}\u{5F62}\u{57FA}\u{7840}", (no, no)),
            ("Se recomienda una losa de cimentaci\u{F3}n.", (yes, no)),
            ("Se recomiendan zapatas aisladas.", (no, yes)),
        ] {
            assert_eq!(said(text), want, "{text}");
        }
    }
}
