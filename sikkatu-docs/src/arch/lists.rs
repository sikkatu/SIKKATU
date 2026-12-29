// SPDX-License-Identifier: AGPL-3.0-or-later
//! The tables beside a plan: its rooms with their areas, its doors and windows with their marks and
//! sizes, what its walls are made of. The numbers are those of the schedules of the release
//! ([`crate::quantities`]), so a sheet and a schedule never say different things.

use sikkatu_model::facade::type_of;
use sikkatu_model::lang::{num, num2};
use sikkatu_model::walls::LayerOf;
use sikkatu_model::{cmp_ids, Level, LvlId, OpeningKind, Project, Space, WallType};

use super::blocks::landings;
use super::marks::{marks, number};
use super::storey::{fill_of, Storey};
use super::words;
use crate::paper::{lines, style, Fill, Ink, Paper, Stand, P2};
use crate::quantities::house::openings_of;
use crate::rafters::metres;
use crate::rafters::table::Table;

/// How wide the lists beside a plan are, millimetres of paper.
const WIDE_MM: f64 = 84.0;

/// Something that stands beside a plan.
pub(super) enum List {
    Table(Table),
    Walls(String, Vec<Sample>),
    /// A note in its rows.
    Note(Vec<String>),
}

/// A piece of a wall with its layers from the inside out, or of a floor from below, and what it is.
pub(super) struct Sample {
    mark: Option<String>,
    layers: Vec<(f64, Option<Fill>)>,
    text: Vec<String>,
}

impl List {
    pub fn size(&self) -> P2 {
        match self {
            List::Table(t) => [t.wide(), t.high()],
            List::Walls(_, all) => {
                let rows: f64 = all.iter().map(Sample::high).sum();
                [WIDE_MM, HEAD_MM + rows]
            }
            List::Note(rows) => [WIDE_MM, rows.len() as f64 * ROW_MM],
        }
    }

    /// Draws it, its upper left corner at `at`.
    pub fn draw(&self, p: &mut Paper, at: P2) {
        match self {
            List::Table(t) => t.draw(p, at),
            List::Walls(head, all) => {
                let k = p.scale;
                let l = &style().letters_mm;
                p.text(head, [at[0], at[1] - 4.5 * k], l.head, Stand::Left, "TEXT");
                let mut y = at[1] - HEAD_MM * k;
                for s in all {
                    s.draw(p, [at[0], y]);
                    y -= s.high() * k;
                }
            }
            List::Note(rows) => {
                let high = style().letters_mm.usual;
                for (i, row) in rows.iter().enumerate() {
                    let foot = at[1] - (high + i as f64 * ROW_MM) * p.scale;
                    p.text(row, [at[0], foot], high, Stand::Left, "TEXT");
                }
            }
        }
    }
}

/// The name of the list of walls over it.
const HEAD_MM: f64 = 7.0;
/// The picture of a wall: as wide, and as high as it is long.
const PIECE_MM: P2 = [16.0, 8.0];
/// From row to row of its text.
const ROW_MM: f64 = 3.9;
/// The circle of the mark of a floor, and what it takes with its gap.
const MARK_MM: f64 = 3.4;
const MARK_WIDE_MM: f64 = 9.0;

impl Sample {
    pub fn new(mark: Option<String>, layers: Vec<(f64, Option<Fill>)>, text: &str) -> Sample {
        let before = if mark.is_some() { MARK_WIDE_MM } else { 0.0 };
        let room = (WIDE_MM - before - PIECE_MM[0] - 3.0) / style().letters_mm.usual;
        Sample {
            mark,
            layers,
            text: lines(text, room),
        }
    }

    fn high(&self) -> f64 {
        (self.text.len() as f64 * ROW_MM + 2.0).max(PIECE_MM[1] + 2.5)
    }

    fn draw(&self, p: &mut Paper, mut at: P2) {
        let k = p.scale;
        let l = &style().letters_mm;
        if let Some(mark) = &self.mark {
            let c = [at[0] + MARK_MM * k, at[1] - PIECE_MM[1] / 2.0 * k];
            p.circle(c, MARK_MM * k, "TEXT", Ink::Thin);
            p.text(
                mark,
                [c[0], c[1] - l.usual * k / 2.0],
                l.usual,
                Stand::Middle,
                "TEXT",
            );
            at[0] += MARK_WIDE_MM * k;
        }
        let all: f64 = self.layers.iter().map(|l| l.0).sum();
        // As thick as on the plan, or as there is room.
        let part = 1.0f64.min(PIECE_MM[1] * k / all.max(1.0));
        let mut y = at[1];
        for (mm, fill) in self.layers.iter().rev() {
            let low = y - mm * part;
            let ring = [
                [at[0], low],
                [at[0] + PIECE_MM[0] * k, low],
                [at[0] + PIECE_MM[0] * k, y],
                [at[0], y],
            ];
            if let Some(fill) = fill {
                p.fill(&ring, *fill);
            }
            p.path(&ring, true, "WALL", Ink::Seen);
            y = low;
        }
        let left = at[0] + (PIECE_MM[0] + 3.0) * k;
        for (i, t) in self.text.iter().enumerate() {
            let foot = at[1] - (l.usual + i as f64 * ROW_MM) * k;
            p.text(t, [left, foot], l.usual, Stand::Left, "TEXT");
        }
    }
}

/// What one builds the stairs by that begin on the storey: how many risers and how high, how deep a
/// tread is, how wide a flight, how high the landings are, and the niche in the wall for one.
pub(super) fn stair(p: &Project, level: &Level) -> Option<List> {
    let w = words();
    let heads = [
        (w.column("what"), 62.0, false),
        (w.column("much"), 22.0, true),
    ];
    let mut t = Table::new(w.head("stair"), &heads);
    let z = |id: &LvlId| {
        p.levels
            .iter()
            .find(|l| &l.id == id)
            .map(|l| l.elevation_mm.0)
    };
    for s in p.arch.stairs.iter().filter(|s| s.from == level.id) {
        let Some(high) = z(&s.to).zip(z(&s.from)).map(|(b, a)| (b - a) as f64) else {
            continue;
        };
        let riser = num(high / f64::from(s.risers.max(1)));
        let rows = [
            ("risers", format!("{}\u{a0}\u{d7}\u{a0}{riser}", s.risers)),
            ("tread", s.tread_mm.0.to_string()),
            ("flight", s.width_mm.0.to_string()),
        ];
        let mut rows = rows.to_vec();
        for l in landings(p, s) {
            rows.push(("landing", metres(l.top)));
            if let Some(n) = l.niche {
                let size = n.size.map(|v| v.to_string());
                rows.push(("niche", size.join("\u{a0}\u{d7}\u{a0}")));
                rows.push(("niche_foot", metres(n.foot)));
            }
        }
        let rows = rows.into_iter();
        t.rows
            .extend(rows.map(|(key, much)| vec![w.told(key, &[]), much]));
    }
    (!t.rows.is_empty()).then(|| List::Table(t.fitted()))
}

/// In what order the wall behind a landing is laid that lies on it.
pub(super) fn niche(p: &Project, level: &Level) -> Option<List> {
    let own = p.arch.stairs.iter().filter(|s| s.from == level.id);
    let mut all = own.flat_map(|s| landings(p, s));
    let any = all.any(|l| l.niche.is_some());
    any.then(|| {
        let room = WIDE_MM / style().letters_mm.usual;
        List::Note(lines(&words().note("niche", &[]), room))
    })
}

/// `rooms`: the rooms of the storey by their numbers.
pub(super) fn rooms(p: &Project, level: &Level) -> Option<List> {
    let mut own: Vec<&Space> = p
        .arch
        .spaces
        .iter()
        .filter(|s| s.level == level.id)
        .collect();
    own.sort_by(|a, b| cmp_ids(a.id.as_str(), b.id.as_str()));
    if own.is_empty() {
        return None;
    }
    let w = words();
    let heads = [
        (w.column("number"), 14.0, false),
        (w.column("room"), WIDE_MM - 34.0, false),
        (w.column("area"), 20.0, true),
    ];
    let mut t = Table::new(w.head("rooms"), &heads);
    let row = |s: &&Space| vec![number(p, s), s.name.clone(), num2(s.net_area_m2.0)];
    t.rows = own.iter().map(row).collect();
    let all: f64 = own.iter().map(|s| s.net_area_m2.0).sum();
    t.rows.push(vec![String::new(), w.column("all"), num2(all)]);
    Some(List::Table(t.fitted()))
}

/// `openings`: the doors and windows of the storey by their marks.
pub(super) fn openings(p: &Project, level: &Level) -> Option<List> {
    let marks = marks(p);
    let w = words();
    let heads = [
        (w.column("mark"), 18.0, false),
        (w.column("size"), WIDE_MM - 52.0, false),
        (w.column("sill"), 18.0, true),
        (w.column("count"), 16.0, true),
    ];
    let mut t = Table::new(w.head("openings"), &heads);
    for q in openings_of(p).iter().filter(|q| q.level.id == level.id) {
        let mark = q.ty.and_then(|t| marks.get(t.id.as_str()));
        let [wide, high, sill] = q.mm;
        t.rows.push(vec![
            mark.cloned().unwrap_or_default(),
            format!("{wide}\u{d7}{high}"),
            match q.kind {
                OpeningKind::Door => "\u{2014}".to_string(),
                OpeningKind::Window => sill.to_string(),
            },
            q.n.to_string(),
        ]);
    }
    (!t.rows.is_empty()).then(|| List::Table(t.fitted()))
}

/// `walls`: a piece of every kind of wall that stands on the storey, with its layers.
pub(super) fn walls(p: &Project, s: &Storey) -> Option<List> {
    let mut types: Vec<&WallType> = Vec::new();
    for q in &s.parts {
        if let Some(t) = type_of(p, q.wall) {
            if !types.iter().any(|o| o.id == t.id) {
                types.push(t);
            }
        }
    }
    types.sort_by(|a, b| cmp_ids(a.id.as_str(), b.id.as_str()));
    let grade = |id: &sikkatu_model::MatId| {
        let m = p.lib.materials.iter().find(|m| &m.id == id);
        m.map_or(String::new(), |m| m.grade.clone())
    };
    let one = |t: &&WallType| {
        let mut layers = vec![(t.thickness_mm.0 as f64, Some(fill_of(p, &t.material)))];
        let mm = |v: i64| words().told("mm", &[("mm", v.to_string())]);
        // The name of a wall says how thick it is.
        let mut parts = vec![match t.outside.is_empty() {
            true => grade(&t.material),
            false => format!("{} {}", grade(&t.material), mm(t.thickness_mm.0)),
        }];
        for o in &t.outside {
            let fill = match (&o.material, o.of) {
                (Some(_), LayerOf::Facing) if !o.stands => Some(Fill::Solid),
                (Some(id), _) => Some(fill_of(p, id)),
                (None, _) => None,
            };
            layers.push((o.thickness_mm.0 as f64, fill));
            let what = match &o.material {
                Some(id) => grade(id),
                None => words().told("air", &[]),
            };
            parts.push(format!("{what} {}", mm(o.thickness_mm.0)));
        }
        let text = format!("{}: {}", t.name, parts.join(", "));
        Sample::new(None, layers, &text)
    };
    let all: Vec<Sample> = types.iter().map(one).collect();
    (!all.is_empty()).then(|| List::Walls(words().head("walls"), all))
}
