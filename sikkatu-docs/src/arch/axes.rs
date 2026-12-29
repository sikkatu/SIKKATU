// SPDX-License-Identifier: AGPL-3.0-or-later
//! The axes of the house as they are set out: the rectangle one begins with and its diagonals, the
//! axes from the first one on, and over them what stands on them: the foundation, the piles, the
//! columns, the outside faces of the walls.

use sikkatu_geom::{joined, Poly, Shape};
use sikkatu_model::{GridAxis, Project};

use super::blocks::{built, under_ground, Block, Part};
use super::lay::laid;
use super::plan::{north, NORTH_MM};
use super::plot::over_ground;
use super::rows::Rows;
use super::setout::{axes, metres_of, walls, Base};
use super::soft::Soft;
use super::storey::{around_boxes, column_box, Box4};
use super::{storeys, words, Name, Page};
use crate::paper::{far, style, wide, Fill, Ink, Paper, Taken, P2};
use crate::rafters::table::{notes, notes_high, Table};

/// What is free above the drawing and on its right; the axes go on so far there.
const EDGE_MM: f64 = 5.0;
const NOTES_MM: f64 = 90.0;

struct View<'p> {
    p: &'p Project,
    base: Base<'p>,
    /// The outlines of the foundation from above, and of the walls on it.
    foundation: Vec<Vec<P2>>,
    walls: Vec<Vec<P2>>,
    piles: Vec<Block>,
    reach: Box4,
    rows: Rows,
}

fn rings(s: &Shape) -> Vec<Vec<P2>> {
    let ring = |r: &Poly| {
        r.points()
            .iter()
            .map(|q| [q.x as f64, q.y as f64])
            .collect()
    };
    std::iter::once(&s.outer)
        .chain(&s.holes)
        .map(ring)
        .collect()
}

/// The sheet of the axes; none of a house without them. `plot`: the sheet with the plot, if any.
pub(super) fn page(
    p: &Project,
    number: usize,
    plot: Option<&str>,
    name: Name,
) -> Result<Option<Page>, String> {
    let Some(v) = View::new(p) else {
        return Ok(None);
    };
    let size = |k: f64| -> P2 {
        let [x0, y0, x1, y1] = v.reach;
        let (deep, edge) = (v.rows.deep(k), EDGE_MM.max(v.rows.beyond(k) + 1.0));
        [(x1 - x0) / k + deep + edge, (y1 - y0) / k + deep + edge]
    };
    let w = words();
    let [a, b] = v.base.sides();
    let across = ((a * a + b * b) as f64).sqrt().round() as i64;
    let says = [
        ("axes", v.base.name()),
        ("a", a.to_string()),
        ("b", b.to_string()),
        ("d", across.to_string()),
        ("mm", over_ground(p)),
        ("sheet", plot.unwrap_or_default().to_string()),
    ];
    let keys = ["base", "sums", "points", "zero", "origin"];
    let keys = keys.iter().filter(|k| **k != "origin" || plot.is_some());
    let told: Vec<String> = keys.map(|k| w.note(k, &says)).collect();
    let table = v.table();
    let mut beside = vec![
        [table.wide(), table.high()],
        [NOTES_MM, notes_high(&told, NOTES_MM)],
    ];
    let deg = p.site.north_angle_deg.as_ref().map(|a| a.value.0);
    beside.extend(deg.map(|_| NORTH_MM));
    let laid = laid("plan", &size, &beside).ok_or("the house is larger than any paper")?;
    let k = laid.scale;
    let (deep, edge) = (v.rows.deep(k), EDGE_MM.max(v.rows.beyond(k) + 1.0));
    let corner = laid.corner([v.reach[0] - deep * k, v.reach[3] + edge * k]);
    let mut paper = Paper::new(k)?;
    v.draw(&mut paper, name);
    table.draw(&mut paper, laid.on(corner, laid.beside[0]));
    notes(
        &mut paper,
        &w.head("notes"),
        &told,
        laid.on(corner, laid.beside[1]),
        NOTES_MM,
    );
    if let Some((deg, at)) = deg.zip(laid.beside.last()) {
        north(deg, &mut paper, laid.on(corner, *at));
    }
    Ok(Some(Page {
        number: format!("A-{number}"),
        name: "axes".into(),
        title: w.title("axes", &[]),
        paper,
        format: laid.format,
        corner,
    }))
}

impl<'p> View<'p> {
    fn new(p: &'p Project) -> Option<View<'p>> {
        let base = Base::of(p)?;
        let own = built(p).into_iter().filter(|b| b.part == Part::Foundation);
        let own: Vec<Shape> = own.flat_map(|b| b.form.tops()).map(|t| t.1).collect();
        let foundation = joined(&own, &[]).unwrap_or_default().shapes;
        let foundation: Vec<Vec<P2>> = foundation.iter().flat_map(rings).collect();
        let walls = storeys(p).first().map(|l| walls(p, l)).unwrap_or_default();
        let [x, y] =
            axes(p).map(|all| -> Vec<f64> { all.iter().map(|g| g.pos_mm.0 as f64).collect() });
        let columns = p.structure.columns.iter().filter_map(|c| column_box(p, c));
        let points = foundation.iter().chain(&walls).flatten();
        let mut boxes: Vec<Box4> = points.map(|q| [q[0], q[1], q[0], q[1]]).collect();
        boxes.extend(columns);
        boxes.extend(x.iter().flat_map(|x| y.iter().map(|y| [*x, *y, *x, *y])));
        let reach = around_boxes(boxes.iter())?;
        // The faces of the walls stand beside the first and the last axis.
        let faces = |c: usize| {
            let all = walls.iter().flatten().map(|q| q[c]);
            let ends = all.fold([f64::MAX, f64::MIN], |[a, b], v| [a.min(v), b.max(v)]);
            if ends[0] < ends[1] {
                ends.to_vec()
            } else {
                Vec::new()
            }
        };
        let of = |c: usize, own: &[f64]| {
            let ends = own.first().into_iter().chain(own.last()).copied().collect();
            vec![own.iter().copied().chain(faces(c)).collect(), ends]
        };
        let rows = Rows::new(p, reach, [of(0, &x), of(1, &y)]);
        let piles = under_ground(p, f64::MIN);
        Some(View {
            p,
            base,
            foundation,
            walls,
            piles,
            reach,
            rows,
        })
    }

    fn draw(&self, paper: &mut Paper, name: Name) {
        let k = paper.scale;
        let mut taken = Taken::default();
        let mut path = |ring: &[P2], layer: &str, ink: Ink, paper: &mut Paper| {
            paper.path(ring, true, layer, ink);
            for (i, a) in ring.iter().enumerate() {
                taken.line(*a, ring[(i + 1) % ring.len()]);
            }
        };
        for ring in &self.foundation {
            path(ring, "FTG", Ink::Thin, paper);
        }
        for b in &self.piles {
            paper.shows(vec![name(&b.id)]);
            for (_, s) in b.form.tops() {
                for ring in rings(&s) {
                    path(&ring, "PILE", Ink::Thin, paper);
                }
            }
        }
        paper.shows(Vec::new());
        for ring in &self.walls {
            path(ring, "WALL", Ink::Seen, paper);
        }
        for c in &self.p.structure.columns {
            let Some([x0, y0, x1, y1]) = column_box(self.p, c) else {
                continue;
            };
            let ring = [[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
            paper.shows(vec![name(c.id.as_str())]);
            paper.fill(&ring, Fill::Solid);
            path(&ring, "COL", Ink::Seen, paper);
        }
        paper.shows(Vec::new());
        for (c, all) in axes(self.p).iter().enumerate() {
            for g in all {
                let mut q = [
                    [self.reach[0], self.reach[1]],
                    [self.reach[2], self.reach[3]],
                ];
                q.iter_mut().for_each(|q| q[c] = g.pos_mm.0 as f64);
                taken.line(q[0], q[1]);
            }
        }
        // What one begins with.
        let at = self.base.at();
        paper.path(&at, true, "SETOUT", Ink::Seen);
        for q in at {
            let r = 0.9 * k;
            paper.circle(q, r, "SETOUT", Ink::Seen);
            taken.take([q[0] - r, q[1] - r], [q[0] + r, q[1] + r]);
        }
        let two = [[at[0], at[2]], [at[3], at[1]]];
        two.iter().for_each(|[a, b]| taken.line(*a, *b));
        let mut words = Soft::default();
        for ends in two {
            if let Some((at, way, size)) = self.across(ends, paper, &mut taken) {
                words.word_along((at, way), size[0], size[1]);
            }
        }
        // The axes make way for the numbers of the two.
        let ends = [self.reach[3], self.reach[2]].map(|v| v + (EDGE_MM - 1.0) * k);
        self.rows.draw(paper, words, |c| ends[c]);
    }

    /// The length of a diagonal along it, where nothing else is in its way: where the number begins,
    /// its way, how long and high it is.
    fn across(
        &self,
        [a, b]: [P2; 2],
        paper: &mut Paper,
        taken: &mut Taken,
    ) -> Option<(P2, P2, P2)> {
        let k = paper.scale;
        let long = far(a, b);
        if long < 1.0 {
            return None;
        }
        let way = [(b[0] - a[0]) / long, (b[1] - a[1]) / long];
        let up = [-way[1], way[0]];
        let high = style().dim_mm() * k;
        let own = wide(&format!("{}", long.round() as i64)) * high;
        let parts: Vec<f64> = (0..36).map(|i| 0.15 + f64::from(i) * 0.02).collect();
        let place = |t: &f64| {
            let [x0, y0, x1, y1] = paper.number_at([a, b], way, a, *t);
            let mid = [(x0 + x1) / 2.0, (y0 + y1) / 2.0];
            (
                [0, 1].map(|c| mid[c] - way[c] * own / 2.0 - up[c] * high / 2.0),
                way,
            )
        };
        let places: Vec<(P2, P2)> = parts.iter().map(place).collect();
        let best = taken.first(&places, own, high);
        let t = places
            .iter()
            .position(|q| Some(*q) == best)
            .map_or(0.3, |i| parts[i]);
        paper.dim_at([a, b], way, a, t);
        best.map(|(at, way)| (at, way, [own, high]))
    }

    /// Where every axis is, and how far from the first one of its row.
    fn table(&self) -> Table {
        let w = words();
        let heads = [
            (w.column("axis"), 14.0, false),
            (w.column("place"), 34.0, false),
            (w.column("from_first"), 32.0, true),
        ];
        let mut t = Table::new(w.head("axes"), &heads);
        for (all, letter) in axes(self.p).iter().zip(["X", "Y"]) {
            let first = all.first().map_or(0, |g| g.pos_mm.0);
            let row = |g: &&GridAxis| {
                let at = g.pos_mm.0;
                let place = format!("{letter} = {}", metres_of(at as f64));
                vec![g.label.clone(), place, (at - first).to_string()]
            };
            t.rows.extend(all.iter().map(row));
        }
        t.fitted()
    }
}
