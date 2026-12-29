// SPDX-License-Identifier: AGPL-3.0-or-later
//! The joints of the terraces on the roofs of a house, 1:10 (PR 5.7): the parapet, the sill of the
//! door, the drain, the overflow. Each is a section through the first terrace that has it, with the
//! concrete of the house as it is there: along the paper goes the way out of the house or out of the
//! terrace, up it the height over the level of the storey.

use sikkatu_model::lang::num;
use sikkatu_model::terrace::{on_parapet_mm, overflow_mm, terrace_rules};
use sikkatu_model::walls::LayerOf;
use sikkatu_model::{Beam, DrainKind, GrdId, Paving, Project, Slab, WallType};

use super::cuts::metres;
use super::terrace::{inner, layer_rows, lowest, on_line, span, words, Deck, Edge, Joints};
use super::Page;
use crate::paper::{note_reach, sheets, style, wide, Fill, Ink, Note, Paper, Stand, P2};

/// The scale of the joints.
const SCALE: f64 = 10.0;

/// Between two joints beside each other, millimetres of paper.
const APART: f64 = 6.0;
/// From a joint to the title block on its right, and under it.
const BESIDE_TITLE: f64 = 5.0;
const OVER_TITLE: f64 = 2.0;

/// The joints the terraces have on their sheets, as many beside each other as there is room for.
fn spread(all: &[Deck]) -> Vec<Vec<(&'static str, Measured)>> {
    let mut out: Vec<Vec<(&'static str, Measured)>> = Vec::new();
    for key in ["parapet", "sill", "gully", "spout", "overflow"] {
        let Some(m) = measured(all, key) else {
            continue;
        };
        let room = |own: &[(&str, Measured)]| {
            let with: Vec<Measured> = own.iter().map(|o| o.1).chain([m]).collect();
            places(&with).is_some()
        };
        match out.last_mut() {
            Some(own) if room(own) => own.push((key, m)),
            _ => out.push(vec![(key, m)]),
        }
    }
    out
}

/// How far on the sheet the upper left corner of a joint may be, from the left: the joint is inside
/// the frame, and what of it goes lower than the title block begins is beside that.
fn most(m: &Measured) -> f64 {
    let [wide_mm, high_mm] = inner("A3");
    let title = sheets().title_mm;
    let over = high_mm - 2.0 - title[1] - OVER_TITLE;
    let beside = wide_mm + 2.0 - title[0] - BESIDE_TITLE;
    let low = m.parts.iter().filter(|p| p[1] > over);
    low.map(|p| beside - p[0])
        .fold(wide_mm - m.size[0], f64::min)
}

/// Where the joints of a sheet stand, from the left: with as much room between them as there is on
/// the sheet, less where the title block is in the way; none when they are too many.
fn places(own: &[Measured]) -> Option<Vec<f64>> {
    let set = |first: f64, gap: f64| -> Vec<f64> {
        let mut x = first;
        let mut out = Vec::new();
        for m in own {
            out.push(x);
            x += m.size[0] + gap;
        }
        out
    };
    let close = set(0.0, APART);
    let room: Vec<f64> = own.iter().map(most).collect();
    if close.iter().zip(&room).any(|(x, most)| *x > most + 1e-6) {
        return None;
    }
    let free = inner("A3")[0] - own.iter().map(|m| m.size[0]).sum::<f64>();
    let gap = free / own.len().max(1) as f64;
    let even = set(gap / 2.0, gap);
    // So much of the way from the one to the other.
    let part = |i: usize| match even[i] > room[i] {
        true => ((room[i] - close[i]) / (even[i] - close[i])).max(0.0),
        false => 1.0,
    };
    let t = (0..own.len()).map(part).fold(1.0, f64::min);
    if t == 1.0 {
        return Some(even);
    }
    let all = close.iter().zip(&even);
    Some(all.map(|(c, e)| c + (e - c) * t).collect())
}

/// The numbers of the joints after `last`, and the sheets they are on: the first of these is the
/// `sheet`-th of its set.
pub fn numbered(all: &[Deck], last: usize, sheet: usize) -> Joints {
    let sheets = spread(all).into_iter().enumerate();
    let own = sheets.flat_map(|(s, own)| own.into_iter().map(move |(key, _)| (key, s)));
    own.enumerate()
        .map(|(i, (key, s))| {
            let number = (last + i + 1).to_string();
            (key, (number, super::number(sheet + s)))
        })
        .collect()
}

/// A drawing in its own millimetres: `at` is where its zero is on the paper.
struct Board<'a> {
    p: &'a mut Paper,
    at: P2,
    /// The notes on its left and on its right.
    notes: [Vec<Note>; 2],
}

impl Board<'_> {
    fn on(&self, q: P2) -> P2 {
        [q[0] + self.at[0], q[1] + self.at[1]]
    }

    fn all(&self, ring: &[P2]) -> Vec<P2> {
        ring.iter().map(|q| self.on(*q)).collect()
    }

    /// What the plane goes through.
    fn cut(&mut self, ring: &[P2], fill: Fill, layer: &str) {
        let ring = self.all(ring);
        self.p.fill(&ring, fill);
        self.p.path(&ring, true, layer, Ink::Cut);
    }

    /// The same without its outline: where it goes on beyond the edge of the drawing.
    fn hatch(&mut self, ring: &[P2], fill: Fill) {
        let ring = self.all(ring);
        self.p.fill(&ring, fill);
    }

    fn path(&mut self, ring: &[P2], closed: bool, layer: &str, ink: Ink) {
        let ring = self.all(ring);
        self.p.path(&ring, closed, layer, ink);
    }

    fn line(&mut self, a: P2, b: P2, layer: &str, ink: Ink) {
        let (a, b) = (self.on(a), self.on(b));
        self.p.line(a, b, layer, ink);
    }

    fn broken(&mut self, a: P2, b: P2) {
        let (a, b) = (self.on(a), self.on(b));
        self.p.broken(a, b);
    }

    fn boxed(&mut self, lo: P2, hi: P2, fill: Fill, layer: &str) {
        self.cut(&corners(lo, hi), fill, layer);
    }

    /// A note at a point, `up` millimetres of paper over it, on the left or on the right.
    fn note(&mut self, at: P2, up: f64, right: bool, key: &str, vars: &[(&str, String)]) {
        let [over, under] = words().told(key, vars);
        let at = self.on(at);
        self.notes[usize::from(right)].push(Note {
            at,
            up,
            over,
            under,
        });
    }

    fn chain(&mut self, points: &[P2], way: P2, on: P2) {
        let points = self.all(points);
        let on = self.on(on);
        self.p.chain(&points, way, on);
    }

    fn level(&mut self, at: P2, value: f64, up: bool) {
        let at = self.on(at);
        self.p.level(at, &metres(value), up);
    }

    /// The columns of the notes, that on the left up to `lo`, that on the right from `hi` on.
    fn told(&mut self, [lo, hi]: P2) {
        let [left, right] = std::mem::take(&mut self.notes);
        let (a, b) = (self.at[0] + lo, self.at[0] + hi);
        self.p.notes(&left, a, false);
        self.p.notes(&right, b, true);
    }
}

fn corners(lo: P2, hi: P2) -> [P2; 4] {
    [lo, [hi[0], lo[1]], hi, [lo[0], hi[1]]]
}

/// A strip `thick` over the line from `a` to `b`.
fn strip(a: P2, b: P2, thick: f64) -> [P2; 4] {
    [a, b, [b[0], b[1] + thick], [a[0], a[1] + thick]]
}

/// The beam over a line of the house that is `low` or at the floor there: how wide and how deep it
/// is.
fn beam_at(d: &Deck, along_x: bool, at: f64, mid: f64, low: bool) -> Option<[f64; 2]> {
    let p = d.p;
    let pos = |id: &GrdId| {
        let own = p.grid.iter().find(|g| &g.id == id);
        own.map(|g| g.pos_mm.0 as f64)
    };
    let of = |b: &Beam| -> Option<(bool, [f64; 2])> {
        let (a, c) = ([pos(&b.a.x)?, pos(&b.a.y)?], [pos(&b.b.x)?, pos(&b.b.y)?]);
        let k = usize::from(!along_x);
        let line = (a[1 - k] - c[1 - k]).abs() < 0.5 && (a[1 - k] - at).abs() < 0.5;
        let there = a[k].min(c[k]) <= mid && mid <= a[k].max(c[k]);
        let s = p.lib.sections.iter().find(|s| s.id == b.section)?;
        let own = b.level == d.level.id && b.kind == sikkatu_model::BeamKind::Floor;
        let lower = b.top(d.level).0 < d.level.elevation_mm.0;
        (own && line && there).then_some((lower, [s.b_mm.0 as f64, s.h_mm.0 as f64]))
    };
    let all: Vec<(bool, [f64; 2])> = p.structure.beams.iter().filter_map(of).collect();
    let own = all.iter().find(|b| b.0 == low).or_else(|| all.first());
    own.map(|b| b.1)
}

/// How thick the slabs of the rooms of a storey are.
fn upper_slab(p: &Project, d: &Deck) -> f64 {
    let own = |s: &&Slab| s.level == d.space.level && s.drop_mm.0 == 0;
    let own = p.structure.slabs.iter().filter(own);
    own.map(|s| s.thickness_mm.0 as f64)
        .fold(0.0, f64::max)
        .max(100.0)
}

/// What is laid on the slab, from the wall on one side of a drawing to where that is broken off.
struct Laid<'a, 'b> {
    d: &'a Deck<'b>,
    /// The top of the waterproofing at `u`.
    wet: &'a dyn Fn(f64) -> f64,
}

impl Laid<'_, '_> {
    /// The layers under the waterproofing from the first of these places to the last, with it; it
    /// bends at those between.
    fn under(&self, b: &mut Board, at: &[f64]) {
        let low = -self.d.drop;
        let (lo, hi) = (at[0], at[at.len() - 1]);
        let thick = |key: &str| {
            let own = self.d.laid.layers.iter().find(|l| l.key == key);
            own.map_or(0.0, |l| l.mm[0] as f64)
        };
        let (barrier, wool, skin) = (thick("barrier"), thick("insulation"), thick("membrane"));
        if barrier > 0.0 {
            b.hatch(&corners([lo, low], [hi, low + barrier]), Fill::Solid);
        }
        let base = low + barrier + wool;
        if wool > 0.0 {
            b.boxed([lo, low + barrier], [hi, base], Fill::Foam, "CONC");
        }
        let top: Vec<P2> = at.iter().map(|u| [*u, (self.wet)(*u) - skin]).collect();
        let mut ring = vec![[lo, base], [hi, base]];
        ring.extend(top.iter().rev());
        b.cut(&ring, Fill::Mortar, "CONC");
        let over = top.iter().map(|q| [q[0], q[1] + skin]);
        let ring: Vec<P2> = top.iter().copied().chain(over.rev()).collect();
        b.hatch(&ring, Fill::Solid);
    }

    /// The paving over it.
    fn paving(&self, b: &mut Board, from: f64, to: f64) {
        let r = terrace_rules();
        let sign = if to > from { 1.0 } else { -1.0 };
        let (lo, hi) = (from.min(to), from.max(to));
        let top = self.top();
        let data = r.paving[&self.d.sky.paving];
        let mat = if data.mat { r.mat.mm as f64 } else { 0.0 };
        if mat > 0.0 {
            let a = [lo, (self.wet)(lo)];
            let c = [hi, (self.wet)(hi)];
            b.path(&strip(a, c, mat), true, "CONC", Ink::Thin);
            // The nubs of the mat.
            let n = ((hi - lo) / 30.0).floor() as i64;
            for i in 0..=n {
                let u = lo + i as f64 * 30.0;
                let z = (self.wet)(u);
                b.line([u, z], [u + 6.0, z + mat], "CONC", Ink::Thin);
            }
        }
        let over = |u: f64| (self.wet)(u) + mat;
        match self.d.sky.paving {
            Paving::Pedestals => {
                let tile = r.tile_mm as f64;
                const LONG: f64 = 600.0;
                const GAP: f64 = 5.0;
                // From the wall outwards a tile, a gap, a tile; a support under each gap and end.
                let mut feet = vec![from + sign * 60.0];
                let mut u = from;
                while (to - u) * sign > 1.0 {
                    let next = u + sign * LONG;
                    let next = if (to - next) * sign < 0.0 { to } else { next };
                    b.boxed(
                        [u.min(next), top - tile],
                        [u.max(next), top],
                        Fill::Mortar,
                        "CONC",
                    );
                    if (to - next) * sign > 1.0 {
                        feet.push(next + sign * GAP / 2.0);
                    }
                    u = next + sign * GAP;
                }
                for u in feet {
                    let (z, high) = (over(u), top - tile);
                    b.path(
                        &corners([u - 60.0, z], [u + 60.0, z + 5.0]),
                        true,
                        "STEEL",
                        Ink::Seen,
                    );
                    b.path(
                        &corners([u - 28.0, z + 5.0], [u + 28.0, high - 5.0]),
                        true,
                        "STEEL",
                        Ink::Seen,
                    );
                    b.path(
                        &corners([u - 50.0, high - 5.0], [u + 50.0, high]),
                        true,
                        "STEEL",
                        Ink::Seen,
                    );
                }
            }
            Paving::Decking => {
                const BOARD: [f64; 2] = [140.0, 27.0];
                const JOIST: f64 = 40.0;
                let mut u = from;
                while (to - u) * sign > 20.0 {
                    let next = u + sign * BOARD[0];
                    let next = if (to - next) * sign < 0.0 { to } else { next };
                    b.boxed(
                        [u.min(next), top - BOARD[1]],
                        [u.max(next), top],
                        Fill::Wood,
                        "TIMBER",
                    );
                    u = next + sign * 5.0;
                }
                let high = top - BOARD[1];
                b.path(
                    &corners([lo, high - JOIST], [hi, high]),
                    true,
                    "TIMBER",
                    Ink::Seen,
                );
                let mut u = from + sign * 100.0;
                while (to - u) * sign > 60.0 {
                    let (z, high) = (over(u), high - JOIST);
                    b.path(
                        &corners([u - 50.0, z], [u + 50.0, high]),
                        true,
                        "STEEL",
                        Ink::Seen,
                    );
                    u += sign * 500.0;
                }
            }
            Paving::Mortar | Paving::Concrete | Paving::Polyurethane => {
                let whole = data.mm as f64;
                let (a, c) = ([lo, over(lo)], [hi, over(hi)]);
                match self.d.sky.paving {
                    Paving::Mortar => {
                        // Tiles 20 mm thick on the rest of mortar.
                        let bed = whole - 20.0;
                        b.cut(&strip(a, c, bed), Fill::Mortar, "CONC");
                        let up = |q: P2| [q[0], q[1] + bed];
                        b.path(&strip(up(a), up(c), 20.0), true, "CONC", Ink::Cut);
                        let mut u = from + sign * 300.0;
                        while (to - u) * sign > 5.0 {
                            let z = over(u) + bed;
                            b.line([u, z], [u, z + 20.0], "CONC", Ink::Seen);
                            u += sign * 303.0;
                        }
                    }
                    Paving::Concrete => {
                        b.cut(&strip(a, c, whole), Fill::Concrete, "CONC");
                        let mid = |q: P2| [q[0], q[1] + whole / 2.0];
                        b.line(mid(a), mid(c), "STEEL", Ink::Cut);
                    }
                    _ => {
                        b.hatch(&strip(a, c, whole), Fill::Solid);
                        b.path(&strip(a, c, whole), true, "CONC", Ink::Thin);
                    }
                }
            }
        }
    }

    /// The top of the paving over the level of the storey, where the drawing is.
    fn top(&self) -> f64 {
        let r = terrace_rules();
        let data = r.paving[&self.d.sky.paving];
        match data.level {
            true => (r.floor_mm - r.sill_mm) as f64,
            false => {
                let mat = if data.mat { r.mat.mm as f64 } else { 0.0 };
                (self.wet)(0.0) + mat + data.mm as f64
            }
        }
    }

    fn paved(&self, u: f64) -> f64 {
        let r = terrace_rules();
        let data = r.paving[&self.d.sky.paving];
        match data.level {
            true => self.top(),
            false => self.top() + (self.wet)(u) - (self.wet)(0.0),
        }
    }
}

/// The layers told over one another on a flag: a line down through all of them at `u`, the names on
/// shelves over its upper end, the first the uppermost.
fn flag(b: &mut Board, d: &Deck, at: P2, foot: f64, right: bool) {
    let high = style().letters_mm.usual;
    let step = b.p.mm(high * 1.55);
    let rows: Vec<String> = (layer_rows(d).into_iter())
        .map(|[name, mm]| format!("{name}, {mm}"))
        .collect();
    let long =
        b.p.mm(rows.iter().map(|t| wide(t)).fold(0.0, f64::max) * high + 1.4);
    let top = at[1] + step * rows.len() as f64;
    b.line([at[0], foot], [at[0], top], "TEXT", Ink::Thin);
    let to = if right { at[0] + long } else { at[0] - long };
    for (i, t) in rows.iter().enumerate() {
        let z = top - step * i as f64;
        b.line([at[0], z], [to, z], "TEXT", Ink::Thin);
        let q = b.on([at[0].min(to) + b.p.mm(0.7), z - step + b.p.mm(0.9)]);
        b.p.text(t, q, high, Stand::Left, "TEXT");
    }
    let q = b.on([at[0], foot]);
    b.p.dot(q);
}

/// The room a flag takes over the place it begins at, millimetres of the drawing.
fn flag_high(d: &Deck) -> f64 {
    (d.laid.layers.len() + 1) as f64 * style().letters_mm.usual * 1.55 * SCALE
}

/// The bearing concrete at an edge of a terrace: the slab from the break at `from` to the axis, the
/// beam and what is over it.
struct Bearing {
    b: f64,
    h: f64,
}

/// The wall under the parapet of an edge, with all that covers it, down to where it is broken off.
fn wall_below(b: &mut Board, d: &Deck, e: &Edge, top: f64, low: f64) {
    let p = d.p;
    let below = p
        .levels
        .iter()
        .filter(|l| l.elevation_mm < d.level.elevation_mm);
    let Some(level) = below.max_by_key(|l| l.elevation_mm) else {
        return;
    };
    let k = usize::from(!e.along_x);
    let mid = (e.lo + e.hi) / 2.0;
    let own = p
        .arch
        .walls
        .iter()
        .filter(|w| w.level == level.id && w.external);
    let mut own = own.filter(|w| {
        let (a, c) = (
            [w.a.0 .0 as f64, w.a.1 .0 as f64],
            [w.b.0 .0 as f64, w.b.1 .0 as f64],
        );
        let line = (a[1 - k] - e.at).abs() < 0.5 && (c[1 - k] - e.at).abs() < 0.5;
        line && a[k].min(c[k]) <= mid && mid <= a[k].max(c[k])
    });
    let ty = own
        .next()
        .and_then(|w| p.lib.wall_types.iter().find(|t| t.id == w.wall_type));
    let Some(ty) = ty else { return };
    covers(b, ty, [low, top], 0.0);
    let [inside, outside] = ty.faces();
    let ring = corners([-inside, low], [outside, top]);
    b.hatch(&ring, Fill::Brick);
    b.line([-inside, low], [-inside, top], "CONC", Ink::Cut);
    b.line([outside, low], [outside, top], "CONC", Ink::Cut);
    b.line([-inside, top], [outside, top], "CONC", Ink::Seen);
    b.broken([-inside, low], [e.far, low]);
}

/// What covers the outside of a wall made as `made`, from `low` to `top` and beyond `least`; its
/// outer face.
fn covers(b: &mut Board, made: &WallType, [low, top]: P2, least: f64) -> f64 {
    let mut out = made.faces()[1];
    for (l, [from, to]) in made.outside_at() {
        let from = from.max(least);
        out = to;
        if l.material.is_none() {
            continue;
        }
        let fill = match l.of {
            LayerOf::Insulation => Fill::Foam,
            _ => Fill::Brick,
        };
        let ring = corners([from, low], [to, top]);
        b.hatch(&ring, fill);
        b.line([from, low], [from, top], "CONC", Ink::Seen);
        b.line([to, low], [to, top], "CONC", Ink::Cut);
        b.line([from, top], [to, top], "CONC", Ink::Seen);
    }
    out
}

/// The cap over the top of a parapet from the face on the terrace at `lo` to the outer one at `hi`:
/// lower towards the terrace, past both faces, with drips.
fn cap(b: &mut Board, lo: f64, hi: f64, top: f64) {
    let r = &terrace_rules().cap;
    let over = r.over_mm as f64;
    let fall = r.fall_pct / 100.0;
    let (a, c) = (lo - over, hi + over);
    let z = |u: f64| top + 12.0 + (u - a) * fall;
    // The bed it is fixed on.
    b.cut(
        &[[lo, top], [hi, top], [hi, z(hi)], [lo, z(lo)]],
        Fill::Mortar,
        "CONC",
    );
    let drip = 40.0;
    let sheet = [
        [a - 12.0, z(a) - drip - 12.0],
        [a, z(a) - drip],
        [a, z(a)],
        [c, z(c)],
        [c, z(c) - drip],
        [c + 12.0, z(c) - drip - 12.0],
    ];
    b.path(&sheet, false, "STEEL", Ink::Frame);
}

/// The waterproofing up the face of the parapet at `u` over the paving, over a wedge in the corner,
/// with the bar and the flashing at its top; `to` tells which way the terrace is, `hole` from where
/// to where there is an opening. Over insulation as thick as `wool` it goes up that, and over its top
/// to the concrete.
fn upstand(
    b: &mut Board,
    (u, to, wool): (f64, f64, f64),
    (wet, paved): (f64, f64),
    hole: Option<P2>,
) -> f64 {
    let r = terrace_rules();
    let cant = r.cant_mm as f64;
    let skin = r.membrane.mm as f64;
    let top = paved + r.upstand.mm as f64;
    let base = u + to * wool;
    let step = wool_top(paved);
    // The wedge stands on the screed, its slope takes the waterproofing up.
    let low = wet - skin;
    let wedge = [[base, low], [base + to * cant, low], [base, low + cant]];
    b.cut(&wedge, Fill::Mortar, "CONC");
    let half = skin * 0.71;
    // Up to an opening, and on from the upper edge of it; its two faces.
    let up = |from: [f64; 2], end: f64| -> Vec<P2> {
        let mut inner = vec![[base, from[0]]];
        let mut outer = vec![[base + to * skin, from[1]]];
        if wool > 0.0 && end > step {
            inner.extend([[base, step], [u, step + WOOL_FALL]]);
            outer.push([base + to * skin, step + skin]);
            outer.push([u + to * skin, step + WOOL_FALL + skin]);
            inner.push([u, end]);
            outer.push([u + to * skin, end]);
        } else {
            inner.push([base, end]);
            outer.push([base + to * skin, end]);
        }
        inner.into_iter().chain(outer.into_iter().rev()).collect()
    };
    let foot = [low + cant, low + cant + half];
    let first = hole.map_or(top, |h| h[0].max(foot[1]));
    let mut ring = vec![
        [base + to * (cant + half), wet],
        [base + to * (cant + 40.0), wet],
        [base + to * (cant + 40.0), low],
        [base + to * cant, low],
    ];
    ring.extend(up(foot, first));
    let mut all = vec![ring];
    all.extend(hole.map(|h| up([h[1]; 2], top)));
    for ring in all {
        b.hatch(&ring, Fill::Solid);
        b.path(&ring, true, "CONC", Ink::Thin);
    }
    // The bar with its screw and the flashing over it.
    let bar = corners(
        [(u + to * skin).min(u + to * (skin + 6.0)), top - 45.0],
        [(u + to * skin).max(u + to * (skin + 6.0)), top - 15.0],
    );
    b.path(&bar, true, "STEEL", Ink::Cut);
    b.line(
        [u - to * 45.0, top - 30.0],
        [u + to * (skin + 12.0), top - 30.0],
        "BOLT",
        Ink::Seen,
    );
    let flashing = [
        [u - to * 12.0, top + 25.0],
        [u + to * 3.0, top + 25.0],
        [u + to * 3.0, top + 12.0],
        [u + to * 32.0, top - 8.0],
        [u + to * 32.0, top - 60.0],
        [u + to * 40.0, top - 68.0],
    ];
    b.path(&flashing, false, "STEEL", Ink::Cut);
    top
}

/// How much the top of the insulation on a parapet falls to the terrace.
const WOOL_FALL: f64 = 10.0;

/// Where that ends: under the bar that holds the waterproofing to the concrete.
fn wool_top(paved: f64) -> f64 {
    paved + terrace_rules().upstand.mm as f64 - 120.0
}

/// The section through a parapet, with what is at its middle: nothing, a spout, or the overflow.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Through {
    Nothing,
    Spout,
    Overflow,
}

/// What of a parapet its section shows: how far into the terrace, how far down and up.
fn parapet(b: &mut Board, d: &Deck, e: &Edge, along: f64, what: Through) {
    let r = terrace_rules();
    let bearing = bearing(d, e, along);
    let (low, slab) = (-d.drop, d.slab);
    let [inside, outside] = e.made.faces();
    let whole = what == Through::Nothing;
    let reach = if whole { 720.0 } else { 520.0 };
    let from = -reach;
    let paper = |u: f64| e.on(along, e.near - (u + inside));
    let wet_at = |u: f64| {
        let q = paper(u.min(-inside - 1.0));
        d.wet(q)
    };
    let laid = Laid { d, wet: &wet_at };
    let face = -inside;
    let paved = laid.paved(face);
    let top = match what {
        Through::Nothing => e.wall.height_mm.0 as f64,
        _ => paved + 390.0,
    };
    let foot = low - bearing.h - if whole { 180.0 } else { 0.0 };
    // The slab, the beam and the parapet are one body.
    let half = bearing.b / 2.0;
    let hole = match what {
        Through::Nothing => None,
        Through::Spout => {
            let z = wet_at(face);
            Some([
                z - r.membrane.mm as f64,
                z - r.membrane.mm as f64 + r.drains.bore_mm as f64,
            ])
        }
        Through::Overflow => {
            let z = d.wet(lowest(d)) + overflow_mm(d.space, d.sky) as f64;
            Some([z, z + r.overflow.high_mm as f64])
        }
    };
    let mut ring = vec![
        [from, low],
        [face, low],
        [face, top],
        [outside, top],
        [outside, low],
        [half.max(outside), low],
        [half.max(outside), low - bearing.h],
        [-half, low - bearing.h],
        [-half, low - slab],
        [from, low - slab],
    ];
    if half <= outside {
        ring.retain(|q| !(q[0] == half.max(outside) && q[1] == low));
    }
    match hole {
        None => b.hatch(&ring, Fill::Concrete),
        Some([a, c]) => {
            let mut lower = ring.clone();
            for q in &mut lower {
                if q[1] == top {
                    q[1] = a;
                }
            }
            b.hatch(&lower, Fill::Concrete);
            b.hatch(&corners([face, c], [outside, top]), Fill::Concrete);
        }
    }
    // Its outline, open where it is broken off.
    let n = ring.len();
    for i in 0..n {
        let (a, c) = (ring[i], ring[(i + 1) % n]);
        let broken = (a[0] == from && c[0] == from) || (!whole && a[1] == top && c[1] == top);
        if broken {
            continue;
        }
        match hole {
            Some([lo, hi]) if a[0] == c[0] && a[1].max(c[1]) == top && a[1].min(c[1]) == low => {
                b.line([a[0], low], [a[0], lo], "CONC", Ink::Cut);
                b.line([a[0], hi], [a[0], top], "CONC", Ink::Cut);
            }
            _ => b.line(a, c, "CONC", Ink::Cut),
        }
    }
    b.broken([from, low - slab], [from, laid.paved(from)]);
    let beam = low - bearing.h;
    covers(b, e.made, [beam, low], half);
    let out = covers(b, e.made, [low, top], 0.0);
    if whole {
        wall_below(b, d, e, low - bearing.h, foot);
        cap(b, face, out, top);
    } else {
        b.broken([face, top], [out, top]);
        if out > outside + 1.0 {
            b.broken([half.max(outside), foot], [out, foot]);
        }
    }
    // What lies on the slab, up to the face; the edge of the paving a joint away.
    let skin = r.membrane.mm as f64;
    let gap = r.joints.wide_mm as f64;
    let wool = on_parapet_mm(d.sky) as f64;
    let base = face - wool;
    if wool > 0.0 {
        let end = wool_top(paved);
        let over = |z: f64| vec![[base, z], [face, z], [face, end + WOOL_FALL], [base, end]];
        match hole {
            None => b.cut(&over(low), Fill::Foam, "CONC"),
            Some([a, c]) => {
                b.cut(&corners([base, low], [face, a]), Fill::Foam, "CONC");
                b.cut(&over(c), Fill::Foam, "CONC");
            }
        }
    }
    laid.under(b, &[from, base]);
    let up = upstand(b, (face, -1.0, wool), (wet_at(base), paved), hole);
    // What is laid on the waterproofing itself begins beyond the wedge.
    let wedge = match r.paving[&d.sky.paving].level {
        true => 0.0,
        false => r.cant_mm as f64,
    };
    laid.paving(b, base - skin - gap - wedge, from);
    match what {
        Through::Nothing => {
            parapet_told(b, d, e, (from, face, out, up, paved, top, half, bearing.h))
        }
        Through::Spout => spout(
            b,
            d,
            (from, base, outside, out),
            hole.unwrap_or_default(),
            (low, half, bearing.h, foot),
        ),
        Through::Overflow => overflow(
            b,
            d,
            (from, base, outside, out),
            hole.unwrap_or_default(),
            (low, half, bearing.h, foot),
        ),
    }
}

fn bearing(d: &Deck, e: &Edge, along: f64) -> Bearing {
    let own = beam_at(d, e.along_x, e.at, along, true);
    let [b, h] = own.unwrap_or([200.0, 300.0]);
    Bearing { b, h }
}

type Faces = (f64, f64, f64, f64, f64, f64, f64, f64);

fn parapet_told(b: &mut Board, d: &Deck, e: &Edge, of: Faces) {
    let (from, face, out, up, paved, top, half, deep) = of;
    let r = terrace_rules();
    let low = -d.drop;
    let skin = r.membrane.mm as f64;
    let outside = e.made.faces()[1];
    b.note(
        [out + 30.0, top + 14.0],
        -6.0,
        true,
        "cap",
        &[("pct", num(r.cap.fall_pct))],
    );
    b.note(
        [(face + outside) / 2.0, paved + 800.0],
        2.0,
        true,
        "parapet",
        &[],
    );
    b.note([face - skin - 3.0, up - 30.0], 22.0, false, "bar", &[]);
    let gap = r.joints.wide_mm;
    let wool = on_parapet_mm(d.sky);
    let base = face - wool as f64;
    if wool > 0 {
        let at = [base + wool as f64 / 2.0, paved + 130.0];
        b.note(at, 10.0, false, "parapet_wool", &[("mm", wool.to_string())]);
    }
    let at = [base - skin - gap as f64 / 2.0, paved - 8.0];
    b.note(at, 14.0, false, "edge", &[("mm", gap.to_string())]);
    let cant = r.cant_mm.to_string();
    let wet = d.wet(e.on((e.lo + e.hi) / 2.0, e.near));
    // Under the slab, and under the mark of its level.
    let down = (low - d.slab - 160.0 - (wet + 8.0)) / SCALE;
    b.note(
        [base - 14.0, wet + 8.0],
        down,
        false,
        "cant",
        &[("mm", cant)],
    );
    if out > outside + 1.0 {
        b.note([out - 30.0, paved + 420.0], -4.0, true, "facing", &[]);
    }
    b.note([half * 0.4, low - deep * 0.75], -8.0, true, "beam", &[]);
    // The sizes: on the right the heights, below the breadths.
    let right = out + r.cap.over_mm as f64 + 60.0;
    let on = [right, 0.0];
    b.chain(&[[out, paved], [out, top]], [0.0, 1.0], on);
    b.chain(
        &[
            [half.max(outside), low - deep],
            [half.max(outside), low],
            [out, paved],
        ],
        [0.0, 1.0],
        on,
    );
    let left = base - 150.0;
    let foot = base - skin - gap as f64;
    b.chain(&[[foot, paved], [face - skin, up]], [0.0, 1.0], [left, 0.0]);
    let z = low - deep - 270.0;
    b.chain(
        &[[-half, low - deep], [half, low - deep]],
        [1.0, 0.0],
        [0.0, z],
    );
    let z = top + 130.0;
    let over = r.cap.over_mm as f64;
    let caps = [
        [face - over, top],
        [face, top],
        [out, top],
        [out + over, top],
    ];
    b.chain(&caps, [1.0, 0.0], [0.0, z]);
    let zero = d.level.elevation_mm.0 as f64;
    b.level([from + 260.0, paved], zero + paved, true);
    b.level([face - 330.0, top], zero + top, true);
    b.level([from + 190.0, low - d.slab], zero + low - d.slab, false);
    axis(b, d, e, low - deep - 180.0);
}

/// The axis of the house the section goes across, with its mark under it.
fn axis(b: &mut Board, d: &Deck, e: &Edge, low: f64) {
    let Some(label) = d.axis(e.along_x, e.at) else {
        return;
    };
    let at = b.on([0.0, low - 190.0]);
    let over = b.on([0.0, 40.0]);
    let foot = [at[0], at[1] + b.p.mm(crate::paper::BUBBLE_END)];
    b.p.axis(foot, over);
    b.p.bubbles(&[(at, label)], [0.0, -1.0]);
}

/// A sleeve with its flange through a parapet, and what is outside.
fn spout(
    b: &mut Board,
    d: &Deck,
    (from, face, outside, out): (f64, f64, f64, f64),
    [z, up]: P2,
    (low, half, deep, foot): (f64, f64, f64, f64),
) {
    let r = terrace_rules();
    let bore = r.drains.bore_mm;
    let end = out + 120.0;
    let fall = 6.0;
    // The sleeve, a little lower outside.
    for v in [z, up] {
        b.line([face - 10.0, v], [end, v - fall], "STEEL", Ink::Frame);
    }
    b.line([face - 10.0, z - 60.0], [face - 10.0, z], "STEEL", Ink::Cut);
    b.line(
        [face - 10.0, up],
        [face - 10.0, up + 60.0],
        "STEEL",
        Ink::Cut,
    );
    // The hopper and the pipe down the wall.
    let (a, c) = (out + 20.0, out + 260.0);
    let mid = out + 80.0;
    let half_pipe = bore as f64 / 2.0;
    let hopper = [
        [a, up + 40.0],
        [a, z - 130.0],
        [mid - half_pipe, z - 210.0],
        [mid - half_pipe, foot],
    ];
    b.path(&hopper, false, "STEEL", Ink::Cut);
    let hopper = [
        [c, up + 40.0],
        [c, z - 130.0],
        [mid + half_pipe, z - 210.0],
        [mid + half_pipe, foot],
    ];
    b.path(&hopper, false, "STEEL", Ink::Cut);
    b.broken([mid - half_pipe, foot], [mid + half_pipe, foot]);
    b.note(
        [(face + outside) / 2.0, up],
        12.0,
        true,
        "sleeve",
        &[("bore", bore.to_string())],
    );
    b.note(
        [c, z - 60.0],
        -4.0,
        true,
        "hopper",
        &[("bore", bore.to_string())],
    );
    b.note([half * 0.4, low - deep * 0.6], -8.0, true, "beam", &[]);
    b.chain(
        &[[from + 130.0, z], [from + 130.0, up]],
        [0.0, 1.0],
        [c + 90.0, 0.0],
    );
    let zero = d.level.elevation_mm.0 as f64;
    b.level(
        [from + 90.0, d.paved(d_center(d))],
        zero + d.paved(d_center(d)),
        true,
    );
}

/// A place in the middle of a terrace.
fn d_center(d: &Deck) -> P2 {
    let all: Vec<P2> = (d.space.contour.iter())
        .map(|q| [q.0 .0 as f64, q.1 .0 as f64])
        .collect();
    let n = all.len().max(1) as f64;
    all.iter()
        .fold([0.0; 2], |s, q| [s[0] + q[0] / n, s[1] + q[1] / n])
}

/// The overflow: an opening with a sleeve, its foot over the waterproofing at the lowest drain, and
/// the water when all the drains are stopped.
fn overflow(
    b: &mut Board,
    d: &Deck,
    (from, face, outside, out): (f64, f64, f64, f64),
    [z, up]: P2,
    (low, half, deep, _): (f64, f64, f64, f64),
) {
    let r = terrace_rules();
    let end = out + 100.0;
    for v in [z, up] {
        b.line([face - 10.0, v], [end, v - 6.0], "STEEL", Ink::Frame);
    }
    b.line([end, z - 6.0], [end + 8.0, z - 24.0], "STEEL", Ink::Cut);
    b.line([face - 10.0, z - 60.0], [face - 10.0, z], "STEEL", Ink::Cut);
    b.line(
        [face - 10.0, up],
        [face - 10.0, up + 60.0],
        "STEEL",
        Ink::Cut,
    );
    // The water.
    let head = z + r.overflow.head_mm as f64;
    b.line(
        [from + 40.0, head],
        [face - 12.0, head],
        "HIDDEN",
        Ink::Seen,
    );
    let vars = [
        ("w", r.overflow.wide_mm.to_string()),
        ("h", r.overflow.high_mm.to_string()),
    ];
    b.note([(face + outside) / 2.0, up], 12.0, true, "hole", &vars);
    let vars = [("mm", r.overflow.head_mm.to_string())];
    b.note([from + 120.0, head], 18.0, false, "water", &vars);
    b.note([half * 0.4, low - deep * 0.6], -8.0, true, "beam", &[]);
    let foot = z - d.wet(lowest(d));
    let vars = [("mm", (foot.round() as i64).to_string())];
    b.note([outside - 15.0, z], -16.0, true, "foot", &vars);
    b.chain(
        &[[end, z - 6.0], [end, up - 6.0]],
        [0.0, 1.0],
        [end + 230.0, 0.0],
    );
    let zero = d.level.elevation_mm.0 as f64;
    b.level([end + 50.0, z - 6.0], zero + z, false);
    // The opening with its flange as one sees it from the terrace.
    let [wide_o, high_o] = [r.overflow.wide_mm, r.overflow.high_mm].map(|v| v as f64);
    let (u, v) = (from + 170.0, low - deep - 330.0);
    b.path(
        &corners([u - 60.0, v - 60.0], [u + wide_o + 60.0, v + high_o + 60.0]),
        true,
        "STEEL",
        Ink::Seen,
    );
    b.path(
        &corners([u, v], [u + wide_o, v + high_o]),
        true,
        "STEEL",
        Ink::Cut,
    );
    b.chain(&[[u, v], [u + wide_o, v]], [1.0, 0.0], [0.0, v - 130.0]);
    b.chain(
        &[[u + wide_o, v], [u + wide_o, v + high_o]],
        [0.0, 1.0],
        [u + wide_o + 130.0, 0.0],
    );
    let at = b.on([u + wide_o / 2.0, v + high_o + 90.0]);
    let high = style().letters_mm.usual;
    b.p.text(&words().head("hole"), at, high, Stand::Middle, "TEXT");
}

/// The sill of the door: the floor of the room, the beam at the step, the frame over its support, the
/// channel before it and what lies on the terrace.
fn sill(b: &mut Board, d: &Deck, e: &Edge, along: f64) {
    let r = terrace_rules();
    let p = d.p;
    let own = beam_at(d, e.along_x, e.at, along, false);
    let low = -d.drop;
    let [wide_b, deep] = own.unwrap_or([250.0, d.drop + d.slab + 50.0]);
    let half = wide_b / 2.0;
    let slab = upper_slab(p, d);
    let (from, to) = (-e.far - 280.0, e.near.max(half) + SILL_OUT);
    let ring = [
        [from, 0.0],
        [half, 0.0],
        [half, low],
        [to, low],
        [to, low - d.slab],
        [half, low - d.slab],
        [half, -deep],
        [-half, -deep],
        [-half, -slab],
        [from, -slab],
    ];
    b.hatch(&ring, Fill::Concrete);
    for i in 0..ring.len() {
        let (a, c) = (ring[i], ring[(i + 1) % ring.len()]);
        if a[0] != c[0] || (a[0] != from && a[0] != to) {
            b.line(a, c, "CONC", Ink::Cut);
        }
    }
    let floor = r.floor_mm as f64;
    b.broken([from, -slab], [from, floor]);
    // The insulation on the side of the beam, where there is a winter.
    let wool = d.sky.insulation_mm.0 > 0;
    let board = if wool { 50.0 } else { 0.0 };
    let skin = r.membrane.mm as f64;
    let edge = half + board;
    let wet_at = |u: f64| d.wet(e.on(along, u.max(e.near) + 1.0));
    let laid = Laid { d, wet: &wet_at };
    if wool {
        b.boxed([half, low], [edge, 0.0], Fill::Foam, "CONC");
    }
    laid.under(b, &[edge, to]);
    // The frame a third of the wall from outside, on its support.
    let core = e.made.faces()[1];
    let outer = core.min(edge + 10.0) - 25.0;
    let frame = [outer - 80.0, outer];
    b.boxed(
        [frame[0] - 10.0, 0.0],
        [edge, floor - 8.0],
        Fill::Foam,
        "CONC",
    );
    b.boxed(
        [frame[0], floor - 8.0],
        [frame[1], floor + 30.0],
        Fill::Steel,
        "STEEL",
    );
    b.boxed(
        [frame[0] + 6.0, floor + 34.0],
        [frame[1] - 6.0, floor + 120.0],
        Fill::Steel,
        "STEEL",
    );
    let high = floor + 420.0;
    let mid = (frame[0] + frame[1]) / 2.0;
    for u in [mid - 14.0, mid + 14.0] {
        b.line([u, floor + 120.0], [u, high], "CONC", Ink::Seen);
    }
    b.broken([mid - 40.0, high], [mid + 40.0, high]);
    // The side of the opening behind.
    for u in [-e.far, e.near] {
        b.line([u, floor], [u, high], "CONC", Ink::Thin);
    }
    // The floor of the room.
    b.boxed(
        [from, 0.0],
        [frame[0] - 10.0, floor - 12.0],
        Fill::Mortar,
        "CONC",
    );
    b.path(
        &corners([from, floor - 12.0], [frame[0], floor]),
        true,
        "CONC",
        Ink::Cut,
    );
    // The waterproofing up the side of the beam and under the sill.
    let cant = r.cant_mm as f64;
    let wet = wet_at(edge);
    let base = wet - skin;
    b.cut(
        &[[edge, base], [edge + cant, base], [edge, base + cant]],
        Fill::Mortar,
        "CONC",
    );
    let up = floor - 8.0;
    let half_skin = skin * 0.71;
    let ring = [
        [edge + cant + 40.0, wet],
        [edge + cant + 40.0, base],
        [edge + cant, base],
        [edge, base + cant],
        [edge, up],
        [frame[1] - 40.0, up],
        [frame[1] - 40.0, up + skin],
        [edge + skin, up + skin],
        [edge + skin, base + cant + half_skin],
        [edge + cant + half_skin, wet],
    ];
    b.hatch(&ring, Fill::Solid);
    // Its flashing with a drip.
    let paved = laid.paved(edge);
    let sheet = [
        [frame[1], floor + 24.0],
        [frame[1] + 6.0, floor + 12.0],
        [edge + skin + 35.0, floor + 4.0],
        [edge + skin + 35.0, paved + 14.0],
        [edge + skin + 43.0, paved + 8.0],
    ];
    b.path(&sheet, false, "STEEL", Ink::Frame);
    // The channel with its grating on small feet.
    let grate = r.door.grate_mm as f64;
    let a = edge + skin + r.joints.wide_mm as f64;
    let c = a + grate;
    let depth = 50.0f64.min(paved - wet - 4.0).max(20.0);
    let trough = [
        [a, paved],
        [a, paved - depth],
        [c, paved - depth],
        [c, paved],
    ];
    b.path(&trough, false, "STEEL", Ink::Frame);
    b.line([a, paved], [c, paved], "STEEL", Ink::Cut);
    b.line([a, paved - 14.0], [c, paved - 14.0], "STEEL", Ink::Seen);
    let n = (grate / 15.0).floor() as usize;
    for i in 1..n {
        let u = a + grate * i as f64 / n as f64;
        b.line([u, paved - 14.0], [u, paved], "STEEL", Ink::Seen);
    }
    for u in [a + 20.0, c - 20.0] {
        let z = wet_at(u);
        if paved - depth - z > 3.0 {
            b.path(
                &corners([u - 8.0, z], [u + 8.0, paved - depth]),
                true,
                "STEEL",
                Ink::Seen,
            );
        }
    }
    laid.paving(b, c + 5.0, to);
    b.broken([to, low - d.slab], [to, laid.paved(to)]);
    // The notes and the sizes.
    b.note([frame[0] + 10.0, floor + 60.0], 30.0, false, "frame", &[]);
    b.note([frame[0] + 6.0, up + 4.0], 24.0, false, "under_sill", &[]);
    let vars = [("mm", r.floor_mm.to_string())];
    b.note([from + 60.0, floor - 20.0], 12.0, false, "floor", &vars);
    b.note([-half + 30.0, -deep * 0.8], -6.0, false, "step", &[]);
    if wool {
        let vars = [("mm", (board as i64).to_string())];
        b.note(
            [half + board / 2.0, low + 60.0],
            -14.0,
            false,
            "edge_wool",
            &vars,
        );
    }
    b.note(
        [edge + skin + 20.0, floor + 6.0],
        26.0,
        true,
        "flashing",
        &[],
    );
    let vars = [("mm", r.door.grate_mm.to_string())];
    b.note([(a + c) / 2.0, paved - 4.0], 22.0, true, "grate", &vars);
    let right = to + 130.0;
    let own = [[to, low - d.slab], [to, low], [to, laid.paved(to)]];
    b.chain(&own, [0.0, 1.0], [right, 0.0]);
    b.chain(
        &[[frame[0], floor], [c + 60.0, paved]],
        [0.0, 1.0],
        [c + 120.0, 0.0],
    );
    let z = -deep - 60.0;
    b.chain(
        &[[-half, -deep], [half, -deep], [a, paved], [c, paved]],
        [1.0, 0.0],
        [0.0, z],
    );
    let zero = d.level.elevation_mm.0 as f64;
    b.level(
        [to - 260.0, laid.paved(to - 260.0)],
        zero + laid.paved(to - 260.0),
        true,
    );
    axis(b, d, e, -deep - 60.0);
}

/// How far beyond the wall of the house the terrace is drawn at the sill, and on both sides of a
/// gully.
const SILL_OUT: f64 = 640.0;
const GULLY_OUT: f64 = 620.0;

/// The drain inside the house: the slab with its opening, the body of the drain, its extension up to
/// the waterproofing, the basket under a tile that lifts out.
fn gully(b: &mut Board, d: &Deck, at: P2) {
    let r = terrace_rules();
    let low = -d.drop;
    let slab = d.slab;
    let bore = r.drains.bore_mm as f64;
    let (from, to) = (-GULLY_OUT, GULLY_OUT);
    // Round it the waterproofing goes down a little more than the falls do.
    let deeper = |u: f64| {
        let (within, lower) = (r.gully.within_mm as f64, r.gully.lower_mm as f64);
        lower * (1.0 - u.abs() / within).max(0.0)
    };
    let wet_at = |u: f64| d.wet([at[0] + u, at[1]]) - deeper(u);
    let laid = Laid { d, wet: &wet_at };
    let hole = bore / 2.0 + 35.0;
    for (a, c) in [(from, -hole), (hole, to)] {
        let ring = corners([a, low - slab], [c, low]);
        b.hatch(&ring, Fill::Concrete);
        b.line([a, low], [c, low], "CONC", Ink::Cut);
        b.line([a, low - slab], [c, low - slab], "CONC", Ink::Cut);
        let edge = if a == from { c } else { a };
        b.line([edge, low - slab], [edge, low], "CONC", Ink::Cut);
    }
    // The layers bend where the lowered part ends.
    let within = r.gully.within_mm as f64;
    let body = bore / 2.0 + 12.0;
    laid.under(b, &[from, -within, -body]);
    laid.under(b, &[body, within, to]);
    // The pipe and the two parts of the drain with their flanges.
    let half = bore / 2.0;
    let foot = low - slab - 200.0;
    let wet = wet_at(body);
    for s in [-1.0, 1.0] {
        b.line([s * half, foot], [s * half, wet - 6.0], "STEEL", Ink::Frame);
        b.line(
            [s * half, low + 2.0],
            [s * 150.0, low + 2.0],
            "STEEL",
            Ink::Frame,
        );
        b.line(
            [s * half, wet - 6.0],
            [s * 150.0, wet - 6.0],
            "STEEL",
            Ink::Frame,
        );
        b.line(
            [s * (half + 4.0), wet + 6.0],
            [s * 110.0, wet + 6.0],
            "STEEL",
            Ink::Cut,
        );
        b.line(
            [s * 95.0, wet - 12.0],
            [s * 95.0, wet + 12.0],
            "BOLT",
            Ink::Seen,
        );
    }
    b.broken([-half - 20.0, foot], [half + 20.0, foot]);
    let top = laid.paved(0.0);
    let tile = r.tile_mm as f64;
    let level = r.paving[&d.sky.paving].level;
    let basket = if level { top - tile - 8.0 } else { top - 6.0 };
    let guard = [
        [-half - 15.0, wet + 6.0],
        [-half + 5.0, basket],
        [half - 5.0, basket],
        [half + 15.0, wet + 6.0],
    ];
    b.path(&guard, false, "STEEL", Ink::Seen);
    for i in 1..5 {
        let u = -half + 5.0 + (bore - 10.0) * f64::from(i) / 5.0;
        b.line([u, wet + 8.0], [u, basket], "STEEL", Ink::Thin);
    }
    // The paving: one tile over it, the others beside.
    let lid = if level { 300.0 } else { 100.0 };
    if level {
        b.boxed([-lid, top - tile], [lid, top], Fill::Mortar, "CONC");
        for u in [-lid + 50.0, lid - 50.0] {
            let z = wet_at(u);
            b.path(
                &corners([u - 45.0, z], [u + 45.0, top - tile]),
                true,
                "STEEL",
                Ink::Seen,
            );
        }
    }
    laid.paving(b, -lid - 5.0, from);
    laid.paving(b, lid + 5.0, to);
    for u in [from, to] {
        b.broken([u, low - slab], [u, laid.paved(u)]);
    }
    // The notes stand over the paving, that on the right with a level mark under it.
    let over = |u: f64, z: f64| (laid.paved(u) - z) / SCALE;
    let vars = [("bore", r.drains.bore_mm.to_string())];
    let up = over(310.0, wet) + 14.0;
    b.note([half + 30.0, wet + 6.0], up, true, "gully", &vars);
    if level {
        b.note([-60.0, top - 15.0], 27.0, false, "lid", &[]);
    }
    b.note([-half, foot + 60.0], 0.0, false, "pipe", &vars);
    let vars = [("mm", r.gully.within_mm.to_string())];
    let z = wet_at(-330.0) - 3.0;
    b.note([-330.0, z], over(-330.0, z) + 6.5, false, "extra", &vars);
    let own = [[to, low - slab], [to, low], [to, laid.paved(to)]];
    b.chain(&own, [0.0, 1.0], [to + 130.0, 0.0]);
    b.chain(
        &[[-half, foot], [half, foot]],
        [1.0, 0.0],
        [0.0, foot - 60.0],
    );
    let z = low - slab - 110.0;
    b.chain(&[[half, z], [within, wet_at(within)]], [1.0, 0.0], [0.0, z]);
    let zero = d.level.elevation_mm.0 as f64;
    b.level([310.0, laid.paved(310.0)], zero + laid.paved(310.0), true);
    b.level([-within + 80.0, low - slab], zero + low - slab, false);
}

/// The sheets of the joints.
pub fn pages(all: &[Deck], joints: &Joints) -> Result<Vec<Page>, String> {
    let w = words();
    let [l, m, _, _] = sheets().margins_mm;
    let high_mm = inner("A3")[1];
    let mut out = Vec::new();
    for (i, own) in spread(all).into_iter().enumerate() {
        let mut p = Paper::new(SCALE)?;
        let sizes: Vec<Measured> = own.iter().map(|o| o.1).collect();
        // One that is too wide for a sheet begins at its frame.
        let at = places(&sizes).unwrap_or_else(|| vec![0.0; own.len()]);
        for ((key, _), x) in own.iter().zip(at) {
            let at = [l + 2.0 + x, m + high_mm - 2.0];
            joint(all, &mut p, key, &joints[key].0, at);
        }
        let numbers: Vec<&str> = own.iter().map(|o| joints[o.0].0.as_str()).collect();
        let (first, last) = (numbers[0], numbers[numbers.len() - 1]);
        let title = match numbers.len() {
            1 => format!("{}: {first}", w.head("joints")),
            2 => format!("{}: {first}, {last}", w.head("joints")),
            _ => format!("{}: {first}\u{2013}{last}", w.head("joints")),
        };
        out.push(Page {
            name: format!("terrace-joints-{}", i + 1),
            title,
            paper: p,
            format: "A3",
            corner: [0.0; 2],
            aslant: false,
        });
    }
    Ok(out)
}

/// The head of a joint over its highest note, millimetres of paper.
const HEAD: f64 = 14.0;

/// What a joint takes on the paper.
#[derive(Clone, Copy)]
struct Measured {
    /// How wide and high it is with its notes and its head, millimetres of paper.
    size: P2,
    /// How far right and how low its drawing goes, the notes on its left and those on its right.
    parts: [P2; 3],
    /// Where its zero is from its upper left corner, and where its notes begin.
    zero: P2,
    column: P2,
}

/// Draws a joint on paper no one sees to tell how large it is.
fn measured(all: &[Deck], key: &str) -> Option<Measured> {
    let mut scratch = Paper::new(SCALE).ok()?;
    let mut b = Board {
        p: &mut scratch,
        at: [0.0; 2],
        notes: [Vec::new(), Vec::new()],
    };
    let shape = section(all, &mut b, key)?;
    let high = style().letters_mm.usual;
    let long = |n: &[Note]| {
        let rows = n.iter().flat_map(|n| n.over.lines().chain(n.under.lines()));
        let long = rows.map(wide).fold(0.0, f64::max);
        SCALE * if long > 0.0 { long * high + 1.5 } else { 0.0 }
    };
    let ([lo, hi], column) = (shape.box_of, shape.column);
    let left = lo[0].min(column[0] - long(&b.notes[0]));
    let right = hi[0].max(column[1] + long(&b.notes[1]));
    let reach = [0, 1].map(|i| note_reach(&b.notes[i], SCALE).unwrap_or([lo[1]; 2]));
    let top = reach.iter().map(|r| r[0]).fold(hi[1], f64::max);
    let low = reach.iter().map(|r| r[1]).fold(lo[1], f64::min);
    let size = [(right - left) / SCALE, (top - low) / SCALE + HEAD];
    let part = |to: f64, low: f64| [(to - left) / SCALE, (top - low) / SCALE + HEAD];
    let (own, told) = (part(hi[0], lo[1]), reach.map(|r| r[1]));
    Some(Measured {
        size,
        parts: [own, part(column[0], told[0]), part(right, told[1])],
        zero: [-left / SCALE, -top / SCALE - HEAD],
        column,
    })
}

/// Draws a joint with its number and its name, `at` the upper left corner of its room.
fn joint(all: &[Deck], p: &mut Paper, key: &str, number: &str, at: P2) {
    let Some(m) = measured(all, key) else { return };
    let k = p.scale;
    let mut b = Board {
        p,
        at: [(at[0] + m.zero[0]) * k, (at[1] + m.zero[1]) * k],
        notes: [Vec::new(), Vec::new()],
    };
    section(all, &mut b, key);
    b.told(m.column);
    let name = words().head(key);
    let head = [at[0] * k, (at[1] - 8.0) * k];
    p.head(head, number, &[name], &format!("1:{}", k as i64));
}

/// The box of a section with its sizes, without its notes, and where these begin on its left and on
/// its right.
struct Shape {
    box_of: [P2; 2],
    column: P2,
}

/// Draws the section of a joint; none where no terrace has it.
fn section(all: &[Deck], b: &mut Board, key: &str) -> Option<Shape> {
    let of = |lo: P2, hi: P2| Shape {
        box_of: [lo, hi],
        column: [lo[0] - 20.0, hi[0] + 20.0],
    };
    match key {
        "parapet" => {
            let d = all.first()?;
            let e = *d.plain()?;
            let along = (e.lo + e.hi) / 2.0;
            parapet(b, d, &e, along, Through::Nothing);
            let top = e.wall.height_mm.0 as f64;
            let deep = bearing(d, &e, along).h;
            let lo = [-740.0, -d.drop - deep - 440.0];
            let mut s = of(lo, [e.far + 160.0, top + 190.0]);
            // Over the paving, and under the slab, there is room for those on the left.
            s.column[0] = -300.0;
            Some(s)
        }
        "sill" => {
            let d = all.iter().find(|d| !d.doors().is_empty())?;
            let (e, q) = *d.doors().first()?;
            let s = span(e, q);
            let along = (s[0] + s[1]) / 2.0;
            sill(b, d, e, along);
            let own = beam_at(d, e.along_x, e.at, along, false);
            let [half, deep] = own.map_or([125.0, 500.0], |o| [o[0] / 2.0, o[1]]);
            let hi = e.near.max(half) + SILL_OUT;
            let mut s = of([-e.far - 300.0, -deep - 330.0], [hi + 170.0, 520.0]);
            // Over the terrace there is room for those on the right, over the floor of the room and
            // under its slab for those on the left.
            s.column = [-half - 90.0, half + 420.0];
            Some(s)
        }
        "gully" => {
            let d = all
                .iter()
                .find(|d| d.drains(DrainKind::Gully).count() > 0)?;
            let q = d.drains(DrainKind::Gully).next()?;
            gully(b, d, [q.at.0 .0 as f64, q.at.1 .0 as f64]);
            flag(
                b,
                d,
                [GULLY_OUT - 40.0, 360.0],
                -d.drop - d.slab * 0.6,
                false,
            );
            let over = 360.0 + flag_high(d);
            let lo = [-GULLY_OUT - 40.0, -d.drop - d.slab - 330.0];
            let mut s = of(lo, [GULLY_OUT + 180.0, over + 20.0]);
            s.column = [-350.0, 190.0];
            Some(s)
        }
        "spout" | "overflow" => {
            let (kind, what) = match key {
                "spout" => (DrainKind::Spout, Through::Spout),
                _ => (DrainKind::Overflow, Through::Overflow),
            };
            let d = all.iter().find(|d| d.drains(kind).count() > 0)?;
            let q = d.drains(kind).next()?;
            let at = [q.at.0 .0 as f64, q.at.1 .0 as f64];
            let e = *d.parapets.iter().find(|e| on_line(e, at))?;
            let along = at[usize::from(!e.along_x)];
            parapet(b, d, &e, along, what);
            let deep = bearing(d, &e, along).h;
            let (right, more) = match what {
                Through::Spout => (390.0, 90.0),
                _ => (380.0, 500.0),
            };
            let lo = [-560.0, -d.drop - deep - more];
            let mut s = of(lo, [e.far + right, 440.0]);
            s.column[0] = -190.0;
            Some(s)
        }
        _ => None,
    }
}
