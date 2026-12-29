// SPDX-License-Identifier: AGPL-3.0-or-later
//! The doors and windows of a house as they are ordered: every type by its mark, drawn from inside
//! at its height over the floor with the sizes of its opening in the wall and the way it slides, and
//! a table with how many of them each storey needs and on which side the hinges are.

use sikkatu_model::{
    cmp_ids, Jamb, Opening, OpeningKind, OpeningMaterial, OpeningType, Operation, Project,
    RoomKind, SwingSide,
};

use super::lay::pages;
use super::layers::of_room;
use super::marks::marks;
use super::solids::{frame_lines, leaves, panes};
use super::{storeys, words, Name, Page};
use crate::paper::{style, wide, Fill, Ink, Paper, Stand, P2};
use crate::rafters::table::{notes, notes_high, Table};
use crate::row::Room;

/// Beside an opening: its heights on the left, what is free on the right, its width below and its
/// mark above, millimetres of paper.
const LEFT_MM: f64 = 12.0;
const RIGHT_MM: f64 = 4.0;
const BELOW_MM: f64 = 11.0;
const ABOVE_MM: f64 = 8.0;
/// How wide the notes are.
const NOTES_MM: f64 = 150.0;

/// A type of door or window with the openings it fills.
struct Kind<'p> {
    ty: &'p OpeningType,
    mark: String,
    own: Vec<&'p Opening>,
    /// The width of the opening, its sill and its head over the floor.
    mm: [i64; 3],
}

fn kinds(p: &Project) -> Vec<Kind<'_>> {
    let marks = marks(p);
    let mut out: Vec<Kind> = Vec::new();
    for o in &p.arch.openings {
        let Some(ty) = p.lib.opening_types.iter().find(|t| t.id == o.opening_type) else {
            continue;
        };
        let mm = [o.width_mm.0, o.sill_mm.0, o.head_mm.0];
        match out.iter_mut().find(|k| k.ty.id == ty.id && k.mm == mm) {
            Some(k) => k.own.push(o),
            None => {
                let mark = marks.get(ty.id.as_str()).cloned().unwrap_or_default();
                out.push(Kind {
                    ty,
                    mark,
                    own: vec![o],
                    mm,
                });
            }
        }
    }
    out.sort_by(|a, b| {
        let key = |k: &Kind| (k.ty.kind == OpeningKind::Window, k.ty.mark);
        let by_id = cmp_ids(a.ty.id.as_str(), b.ty.id.as_str());
        key(a).cmp(&key(b)).then(by_id).then(a.mm.cmp(&b.mm))
    });
    out
}

/// The sheets of the doors and windows, their numbers from `first`; none of a house without any.
pub(super) fn sheets(p: &Project, first: usize, name: Name) -> Result<Vec<Page>, String> {
    let all = kinds(p);
    if all.is_empty() {
        return Ok(Vec::new());
    }
    let sizes = |k: f64| -> Vec<P2> {
        let one = |q: &Kind| {
            let [w, _, head] = q.mm.map(|v| v as f64 / k);
            let name = wide(&q.mark) * style().letters_mm.head;
            [LEFT_MM + w.max(name) + RIGHT_MM, BELOW_MM + head + ABOVE_MM]
        };
        all.iter().map(one).collect()
    };
    let table = table(p, &all);
    let w = words();
    let floor: f64 = of_room(RoomKind::Hall).iter().map(|l| l.mm).sum();
    let floor = [("mm", (floor.round() as i64).to_string())];
    let told: Vec<String> = ["opening_size", "opening_floor", "opening_hinges"]
        .iter()
        .map(|k| w.note(k, &floor))
        .collect();
    let more = [
        [table.wide(), table.high()],
        [NOTES_MM, notes_high(&told, NOTES_MM)],
    ];
    let (laid, spots) = pages(&sizes, &more, true).ok_or("a window is larger than any paper")?;
    let mut out = Vec::new();
    for (n, mut sheet) in laid.into_iter().enumerate() {
        sheet.centre();
        let k = sheet.scale;
        let mut paper = Paper::new(k)?;
        for (at, i) in sheet.on.iter().enumerate() {
            let low = sheet.corner(at)[0];
            all[*i].draw(
                &mut paper,
                [low[0] + LEFT_MM * k, low[1] + BELOW_MM * k],
                name,
            );
        }
        if spots[0].0 == n {
            table.draw(&mut paper, sheet.corner(spots[0].1)[1]);
        }
        if spots[1].0 == n {
            notes(
                &mut paper,
                &w.head("notes"),
                &told,
                sheet.corner(spots[1].1)[1],
                NOTES_MM,
            );
        }
        out.push(Page {
            number: format!("A-{}", first + n),
            name: format!("doors-windows-{}", n + 1),
            title: w.title("fills", &[]),
            paper,
            format: sheet.format,
            corner: [0.0; 2],
        });
    }
    Ok(out)
}

impl Kind<'_> {
    /// Draws it with the left end of the floor under it at `low`.
    fn draw(&self, paper: &mut Paper, low: P2, name: Name) {
        let k = paper.scale;
        let [w, sill, head] = self.mm.map(|v| v as f64);
        let on = |q: P2| [low[0] + q[0], low[1] + q[1]];
        let (u, z) = ([0.0, w], [sill, head]);
        let lines = frame_lines(self.own[0], Some(self.ty), u, z);
        let (layer, window) = match self.ty.kind {
            OpeningKind::Door => ("DOOR", false),
            OpeningKind::Window => ("WINDOW", true),
        };
        if window || self.ty.glazed() {
            paper.fill_all(&panes(&lines, &on), Fill::Glass);
        }
        let ids: Vec<String> = self.own.iter().map(|o| name(o.id.as_str())).collect();
        paper.shows(ids);
        for [a, b] in &lines {
            paper.line(on(*a), on(*b), layer, Ink::Thin);
        }
        let ring = [[0.0, sill], [w, sill], [w, head], [0.0, head]].map(on);
        paper.path(&ring, true, "WALL", Ink::Seen);
        paper.shows(Vec::new());
        self.ways(paper, low);
        // The floor it stands on or over.
        if sill > 0.0 {
            paper.line(
                on([-3.0 * k, 0.0]),
                on([w + 3.0 * k, 0.0]),
                "FLOOR",
                Ink::Seen,
            );
        }
        let row = |points: &[P2], way: P2, at: P2, under: bool, paper: &mut Paper| {
            let points: Vec<P2> = points.iter().map(|q| on(*q)).collect();
            paper.row(
                &points,
                way,
                on(at),
                Room {
                    open: [true; 2],
                    under,
                    ..Room::default()
                },
            );
        };
        let heights: Vec<P2> = [0.0, sill, head].map(|z| [-1.5 * k, z]).to_vec();
        let heights = if sill > 0.0 {
            &heights[..]
        } else {
            &heights[1..]
        };
        row(heights, [0.0, 1.0], [-7.0 * k, 0.0], false, paper);
        let below = -1.5 * k;
        row(
            &[[0.0, below], [w, below]],
            [1.0, 0.0],
            [0.0, -7.0 * k],
            true,
            paper,
        );
        let l = &style().letters_mm;
        let foot = on([w / 2.0, head + 2.5 * k]);
        paper.text(&self.mark, foot, l.head, Stand::Middle, "TEXT");
    }

    /// Which way its sashes slide.
    fn ways(&self, paper: &mut Paper, low: P2) {
        let op = self.ty.operation_or_default();
        if !matches!(op, Operation::Sliding | Operation::LiftSlide) {
            return;
        }
        let k = paper.scale;
        let [w, sill, head] = self.mm.map(|v| v as f64);
        let n = leaves(self.ty.kind, op, self.mm[0]);
        let one = w / n as f64;
        let y = low[1] + (sill + head) / 2.0;
        // Two sashes slide over each other; of four the two in the middle go apart.
        let moves: Vec<(usize, f64)> = match n {
            4 => vec![(1, -1.0), (2, 1.0)],
            1 => vec![(0, 1.0)],
            _ => (0..n)
                .map(|i| (i, if i % 2 == 0 { 1.0 } else { -1.0 }))
                .collect(),
        };
        for (i, side) in moves {
            let mid = low[0] + one * (i as f64 + 0.5);
            let half = (one / 2.0 - 120.0).min(4.0 * k).max(1.5 * k);
            paper.arrow([mid - side * half, y], [mid + side * half, y]);
        }
    }
}

/// What it is in words.
fn what(k: &Kind) -> String {
    let w = words();
    let op = match k.ty.operation_or_default() {
        Operation::Fixed => "fixed",
        Operation::Hinged => "hinged",
        Operation::Sliding => "sliding",
        Operation::LiftSlide => "lift_slide",
    };
    let kind = match k.ty.kind {
        OpeningKind::Door => "door",
        OpeningKind::Window => "window",
    };
    let of = match k.ty.material_or_default() {
        OpeningMaterial::Aluminium => "aluminium",
        OpeningMaterial::Pvc => "pvc",
        OpeningMaterial::Wood => "wood",
    };
    let mut parts = vec![w.told(&format!("{kind}_{op}"), &[]), w.told(of, &[])];
    let n = leaves(k.ty.kind, k.ty.operation_or_default(), k.mm[0]);
    if n > 1 {
        parts.push(w.told("leaves", &[("n", n.to_string())]));
    }
    parts.join(sikkatu_model::lang::list_sep())
}

/// Whether the hinges of a door are on the left of who pulls it open.
fn hinges_left(o: &Opening) -> bool {
    let s = o.swing_or_default();
    // Who pulls stands where the leaf comes to and looks at the wall.
    matches!(
        (s.side, s.hinge),
        (SwingSide::Left, Jamb::B) | (SwingSide::Right, Jamb::A)
    )
}

fn table(p: &Project, all: &[Kind]) -> Table {
    let w = words();
    let levels = storeys(p);
    let mut heads = vec![
        (w.column("mark"), 16.0, false),
        (w.column("thing"), 62.0, false),
        (w.column("size"), 28.0, false),
        (w.column("sill"), 18.0, true),
    ];
    if levels.len() > 1 {
        let on = |n: usize| w.told("on_storey", &[("n", n.to_string())]);
        heads.extend((1..=levels.len()).map(|n| (on(n), 14.0, true)));
    }
    heads.push((w.column("all"), 14.0, true));
    heads.push((w.column("hinges"), 34.0, false));
    let mut t = Table::new(w.head("fills"), &heads);
    for k in all {
        let [wide, sill, head] = k.mm;
        let mut row = vec![
            k.mark.clone(),
            what(k),
            format!("{wide}\u{d7}{}", head - sill),
            if k.ty.kind == OpeningKind::Door {
                "\u{2014}".into()
            } else {
                sill.to_string()
            },
        ];
        if levels.len() > 1 {
            for l in &levels {
                let here = k.own.iter().filter(|o| {
                    let host = p.arch.walls.iter().find(|w| w.id == o.host);
                    host.is_some_and(|w| w.level == l.id)
                });
                let n = here.count();
                row.push(if n > 0 {
                    n.to_string()
                } else {
                    "\u{2014}".into()
                });
            }
        }
        row.push(k.own.len().to_string());
        let hinged = k.ty.operation_or_default() == Operation::Hinged;
        row.push(match k.ty.kind {
            OpeningKind::Door if hinged => {
                let left = k.own.iter().filter(|o| hinges_left(o)).count();
                let side =
                    |key: &str, n: usize| (n > 0).then(|| w.told(key, &[("n", n.to_string())]));
                let both = [side("left", left), side("right", k.own.len() - left)];
                let both: Vec<String> = both.into_iter().flatten().collect();
                both.join(sikkatu_model::lang::list_sep())
            }
            _ => "\u{2014}".into(),
        });
        t.rows.push(row);
    }
    t.fitted()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sikkatu_model::Swing;

    /// A wall goes to the right, its left side is above. A leaf that comes up is pulled by who
    /// stands above and looks down: the far jamb is on that one's left.
    #[test]
    fn hinges_are_told_as_one_pulls_the_door() {
        let text = include_str!("../../../tests/fixtures/house-a/project.json");
        let p = sikkatu_model::from_json_str(text).unwrap();
        let mut o = p.arch.openings[0].clone();
        for (side, hinge, left) in [
            (SwingSide::Left, Jamb::A, false),
            (SwingSide::Left, Jamb::B, true),
            (SwingSide::Right, Jamb::A, true),
            (SwingSide::Right, Jamb::B, false),
        ] {
            o.swing = Some(Swing { side, hinge });
            assert_eq!(hinges_left(&o), left, "{side:?} {hinge:?}");
        }
    }

    /// Every opening of the house is in the table once.
    #[test]
    fn all_openings_are_counted() {
        let text = include_str!("../../../tests/fixtures/house-b/project.json");
        let p = sikkatu_model::from_json_str(text).unwrap();
        let all = kinds(&p);
        let n: usize = all.iter().map(|k| k.own.len()).sum();
        assert_eq!(n, p.arch.openings.len());
        let t = table(&p, &all);
        let sum: usize = t
            .rows
            .iter()
            .map(|r| r[r.len() - 2].parse::<usize>().unwrap())
            .sum();
        assert_eq!(sum, n);
    }
}
