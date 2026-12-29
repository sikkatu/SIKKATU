// SPDX-License-Identifier: AGPL-3.0-or-later
//! The plan of the roof: the house from above with its slopes, how steep each of them is and which
//! way it falls, its ridges, hips, valleys and eaves by their names, how far it goes out over the
//! walls. A flat roof falls to its gullies, whose places are told from the axes. The terraces on the
//! storey below are seen beside it.

use sikkatu_model::catalog::roof_rules;
use sikkatu_model::lang::num2;
use sikkatu_model::roof::{edges, measure, slopes_of, upright_mm, EdgeKind, Slope};
use sikkatu_model::solid::Solid;
use sikkatu_model::terrace::{terrace_rules, terraces};
use sikkatu_model::{DrainKind, Project, Roof, RoofKind};

use super::blocks::{ground, seen, tops, Body, Kind, Part};
use super::face::drawn_as;
use super::lay::laid;
use super::levels::framed;
use super::rows::Rows;
use super::setout::{axes, walls};
use super::soft::Soft;
use super::solids::{roofs, Drawn};
use super::{storeys, words, Name, Page};
use crate::paper::{style, wide, Ink, Paper, Stand, Taken, P2};
use crate::rafters::metres;
use crate::rafters::table::Table;
use crate::rafters::terrace::{gully, Basin};
use crate::view::{look, Eye, Seen};

/// What is free above the roof and on its right.
const EDGE_MM: f64 = 4.5;

struct View<'p> {
    p: &'p Project,
    bodies: Vec<Body>,
    seen: Seen,
    reach: [f64; 4],
    /// The outline of the walls under the roof.
    walls: Vec<Vec<P2>>,
    /// Where the axes across x and across y are.
    axes: [Vec<f64>; 2],
    /// The box of the roofs alone, and the gullies of the flat ones.
    over: [f64; 4],
    gullies: Vec<P2>,
}

fn around(points: impl Iterator<Item = P2>) -> [f64; 4] {
    points.fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |r, q| {
        [
            r[0].min(q[0]),
            r[1].min(q[1]),
            r[2].max(q[0]),
            r[3].max(q[1]),
        ]
    })
}

/// The sheet of the roof; none of a house without one.
pub(super) fn page(p: &Project, number: usize, name: Name) -> Result<Option<Page>, String> {
    let Some(v) = View::new(p) else {
        return Ok(None);
    };
    let rows = v.rows();
    // How much room they take below and on the left, and above and on the right.
    let about = |k: f64| (rows.deep(k), EDGE_MM.max(rows.beyond(k) + 1.0));
    let size = |k: f64| -> P2 {
        let ([x0, y0, x1, y1], (deep, edge)) = (v.reach, about(k));
        [(x1 - x0) / k + deep + edge, (y1 - y0) / k + deep + edge]
    };
    let table = v.table();
    let laid = laid("plan", &size, &[[table.wide(), table.high()]]);
    let laid = laid.ok_or("the roof is larger than any paper")?;
    let k = laid.scale;
    let (deep, edge) = about(k);
    let corner = laid.corner([v.reach[0] - deep * k, v.reach[3] + edge * k]);
    let mut paper = Paper::new(k)?;
    v.draw(&mut paper, name);
    if let Some(at) = laid.beside.first() {
        table.draw(&mut paper, laid.on(corner, *at));
    }
    Ok(Some(Page {
        number: format!("A-{number}"),
        name: "roof".into(),
        title: words().title("roof", &[]),
        paper,
        format: laid.format,
        corner,
    }))
}

impl<'p> View<'p> {
    fn new(p: &'p Project) -> Option<View<'p>> {
        if p.arch.roofs.is_empty() {
            return None;
        }
        let mut bodies = Vec::new();
        // A raft that goes out beside the walls is no roof.
        let mut all = seen(p, false);
        all.retain(|b| b.part != Part::Foundation);
        tops(&all, ground(p), &mut bodies);
        roofs(p, &mut bodies);
        // The lines of what covers the slopes would go through every word on them.
        bodies.retain(|b| b.kind != Kind::Cover);
        let solids: Vec<Solid> = bodies.iter().map(|b| b.solid.clone()).collect();
        // From straight above, x to the right.
        let eye = Eye::new([0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
        let seen = look(&solids, &eye, None, f64::MAX);
        let reach = around(seen.strokes.iter().flat_map(|s| [s.a, s.b]));
        let axes = axes(p).map(|all| all.iter().map(|g| g.pos_mm.0 as f64).collect());
        let planes = p.arch.roofs.iter().flat_map(slopes_of).collect::<Vec<_>>();
        let over = around(
            planes
                .iter()
                .flat_map(|s| s.ring().iter().map(|q| [q[0], q[1]])),
        );
        let flat = p.arch.roofs.iter().filter(|r| r.kind == RoofKind::Flat);
        let gullies = flat.flat_map(|r| &r.drains);
        let gullies = gullies
            .map(|d| [d.at.0 .0 as f64, d.at.1 .0 as f64])
            .collect();
        let walls = storeys(p)
            .last()
            .map(|top| walls(p, top))
            .unwrap_or_default();
        Some(View {
            p,
            bodies,
            seen,
            reach,
            walls,
            axes,
            over,
            gullies,
        })
    }

    /// The rows of sizes below the roof and on its left: the gullies from the axes, the axes with
    /// the edges of the roof, all of it.
    fn rows(&self) -> Rows {
        let of = |c: usize| {
            let axes = &self.axes[c];
            let ends = [self.over[c], self.over[c + 2]];
            let mut rows = Vec::new();
            if let (false, [first, .., last]) = (self.gullies.is_empty(), &axes[..]) {
                rows.push(
                    self.gullies
                        .iter()
                        .map(|q| q[c])
                        .chain([*first, *last])
                        .collect(),
                );
            }
            rows.push(axes.iter().copied().chain(ends).collect());
            rows.push(ends.to_vec());
            rows
        };
        Rows::new(self.p, self.reach, [of(0), of(1)])
    }

    fn draw(&self, paper: &mut Paper, name: Name) {
        let mut taken = Taken::default();
        let mut drawn = Drawn::default();
        for s in &self.seen.strokes {
            let b = &self.bodies[s.of];
            let (layer, ink) = drawn_as(b.kind);
            paper.shows(vec![name(&b.id)]);
            for [a, b] in drawn.left(s.a, s.b) {
                paper.line(a, b, layer, ink);
                taken.line(a, b);
            }
        }
        paper.shows(Vec::new());
        let mut soft = Soft::default();
        for ring in &self.walls {
            for (i, a) in ring.iter().enumerate() {
                for ends in drawn.left(*a, ring[(i + 1) % ring.len()]) {
                    soft.line(ends, ("HIDDEN", Ink::Thin), &[], &mut taken);
                }
            }
        }
        // The lines of the rows below and on the left.
        for (c, all) in self.axes.iter().enumerate() {
            for v in all.iter().chain([&self.over[c], &self.over[c + 2]]) {
                let mut q = [[self.reach[0], self.reach[1]]; 2];
                q.iter_mut().for_each(|q| q[c] = *v);
                q[1][1 - c] -= 10.0 * paper.scale;
                taken.line(q[0], q[1]);
            }
        }
        for r in &self.p.arch.roofs {
            let slopes = slopes_of(r);
            match r.kind {
                RoofKind::Flat => self.falls(r, &slopes, paper, (&mut taken, &mut soft)),
                _ => slopes
                    .iter()
                    .for_each(|s| down(s, paper, &mut taken, &mut soft)),
            }
            self.names(r, &slopes, paper, (&mut taken, &mut soft));
            self.heights(r, &slopes, paper, (&mut taken, &mut soft));
        }
        self.gullies(paper, &mut taken, &mut soft);
        for (s, _) in terraces(self.p) {
            let ring = s.contour.iter().map(|c| [c.0 .0 as f64, c.1 .0 as f64]);
            let [x0, y0, x1, y1] = around(ring);
            let high = style().letters_mm.usual;
            let long = wide(&s.name) * high * paper.scale;
            let mut places = Vec::new();
            for v in [0.5, 0.35, 0.65, 0.2, 0.8] {
                for u in [0.5, 0.35, 0.65] {
                    let at = [x0 + (x1 - x0) * u - long / 2.0, y0 + (y1 - y0) * v];
                    places.push((at, [1.0, 0.0]));
                }
            }
            if let Some((at, way)) = taken.first(&places, long, high * paper.scale) {
                paper.text(&s.name, at, high, Stand::Left, "ROOM");
                soft.word_along((at, way), long, high * paper.scale);
            }
        }
        soft.draw(paper, [0.0; 2]);
        let k = paper.scale;
        self.rows()
            .draw(paper, Soft::default(), |c| self.reach[1 - c] - 1.5 * k);
    }

    /// The edges of a roof by their names, each kind once, along the longest of them.
    fn names(
        &self,
        r: &Roof,
        slopes: &[Slope],
        paper: &mut Paper,
        (taken, soft): (&mut Taken, &mut Soft),
    ) {
        let k = paper.scale;
        let high = style().letters_mm.usual;
        let all = edges(slopes);
        for (kind, key) in KINDS {
            if r.kind == RoofKind::Flat && kind != EdgeKind::Eaves {
                continue;
            }
            let mut own: Vec<_> = all.iter().filter(|e| e.kind == kind).collect();
            own.sort_by(|a, b| b.length_mm().total_cmp(&a.length_mm()));
            let text = words().told(key, &[]);
            let long = wide(&text) * high * k;
            let (mut places, mut outside) = (Vec::new(), Vec::new());
            for e in own.iter().take(2) {
                let (a, b) = ([e.a[0], e.a[1]], [e.b[0], e.b[1]]);
                let far = crate::paper::far(a, b);
                if far < long + 4.0 * k {
                    continue;
                }
                let mut way = [(b[0] - a[0]) / far, (b[1] - a[1]) / far];
                if way[0] < -0.01 || way[0].abs() < 0.01 && way[1] < 0.0 {
                    way = way.map(|v| -v);
                }
                let up = [-way[1], way[0]];
                let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
                // Over the line or under it, in its middle or beside that; within the roof, or
                // outside where the walls under it leave no room.
                for t in [0.0, 0.2, -0.2, 0.35, -0.35] {
                    for off in [1.0, -1.0 - high] {
                        let on = |along: f64, up_mm: f64| {
                            [0, 1].map(|c| mid[c] + way[c] * along + up[c] * up_mm * k)
                        };
                        let from = t * far - long / 2.0;
                        let ends = [on(from, off), on(from + long, off + high)];
                        let inside =
                            |q: &P2| slopes.iter().any(|s| crate::rafters::holds(&flat(s), *q));
                        if from > -far / 2.0 && from + long < far / 2.0 {
                            let own = ends.iter().filter(|q| inside(q)).count();
                            match own {
                                2 => places.push((ends[0], way)),
                                0 => outside.push((ends[0], way)),
                                _ => {}
                            }
                        }
                    }
                }
            }
            places.extend(outside);
            if let Some((at, way)) = taken.first(&places, long, high * k) {
                paper.text_along(&text, at, high, way, Stand::Left);
                soft.word_along((at, way), long, high * k);
            }
        }
    }

    /// How high the ridges and the eaves are, or a flat roof is.
    fn heights(
        &self,
        r: &Roof,
        slopes: &[Slope],
        paper: &mut Paper,
        (taken, soft): (&mut Taken, &mut Soft),
    ) {
        let k = paper.scale;
        let thick = r.thickness_or_default().0 as f64;
        let up = |s: &Slope| upright_mm(r).unwrap_or(thick * s.long());
        let mut told: Vec<i64> = Vec::new();
        let mut put = |z: f64, places: Vec<P2>, paper: &mut Paper| {
            let whole = z.round() as i64;
            if told.contains(&whole) {
                return;
            }
            if let Some(b) = framed(&metres(z), &places, paper, taken) {
                told.push(whole);
                soft.word(b);
            }
        };
        if r.kind == RoofKind::Flat {
            for s in slopes {
                let ring = flat(s);
                let [x0, y0, x1, y1] = around(ring.iter().copied());
                let mut places = Vec::new();
                for v in [0.5, 0.4, 0.6, 0.3, 0.7] {
                    for u in [0.5, 0.4, 0.6, 0.3, 0.7] {
                        let q = [x0 + (x1 - x0) * u, y0 + (y1 - y0) * v];
                        if crate::rafters::holds(&ring, q) {
                            places.push(q);
                        }
                    }
                }
                put(s.ring()[0][2] + thick, places, paper);
            }
            return;
        }
        let all = edges(slopes);
        for (kind, over) in [
            (EdgeKind::Ridge, true),
            (EdgeKind::Top, true),
            (EdgeKind::Eaves, false),
        ] {
            for e in all.iter().filter(|e| e.kind == kind) {
                let s = &slopes[e.plane];
                let z = e.a[2] + if over { up(s) } else { 0.0 };
                let along = crate::paper::far([e.a[0], e.a[1]], [e.b[0], e.b[1]]).max(1.0);
                let way = [(e.b[0] - e.a[0]) / along, (e.b[1] - e.a[1]) / along];
                let mut places = Vec::new();
                // Beside the line, clear of it.
                let high = style().letters_mm.usual;
                let (w, h) = (wide(&metres(z)) * high + 1.6, high + 1.6);
                let near = (way[1].abs() * w + way[0].abs() * h) / 2.0 + 1.2;
                for more in [0.0, 1.5, 3.0, 4.5, 6.0, 8.0, 10.0] {
                    for (t, side) in [0.25, 0.75, 0.15, 0.85, 0.35, 0.65, 0.5]
                        .into_iter()
                        .flat_map(|t| [(t, 1.0), (t, -1.0)])
                    {
                        let off = side * (near + more);
                        let q = [0, 1].map(|c| e.a[c] + (e.b[c] - e.a[c]) * t);
                        let q = [q[0] - way[1] * off * k, q[1] + way[0] * off * k];
                        if slopes.iter().any(|s| crate::rafters::holds(&flat(s), q)) {
                            places.push(q);
                        }
                    }
                }
                put(z, places, paper);
            }
        }
    }

    /// The falls of a flat roof to its gullies.
    fn falls(
        &self,
        r: &Roof,
        slopes: &[Slope],
        paper: &mut Paper,
        (taken, soft): (&mut Taken, &mut Soft),
    ) {
        let Some(ring) = slopes.first().map(flat).filter(|_| !r.drains.is_empty()) else {
            return;
        };
        let on = |q: P2| crate::rafters::holds(&ring, q);
        let low = r.drains.iter().filter(|d| d.kind != DrainKind::Overflow);
        let basin = Basin {
            ring: &ring,
            low: low.map(|d| [d.at.0 .0 as f64, d.at.1 .0 as f64]).collect(),
            clear: &on,
        };
        for ends in basin.creases() {
            soft.line(ends, ("ROOF", Ink::Thin), &[], taken);
        }
        let text = words().told("fall", &[("pct", num(terrace_rules().fall_pct))]);
        for (way, cells) in basin.facets() {
            let holds = |q: P2| {
                let near = |c: &P2| (c[0] - q[0]).abs() <= 51.0 && (c[1] - q[1]).abs() <= 51.0;
                cells.iter().any(near)
            };
            if let Some((at, way, size)) = arrow(way, &text, &cells, &holds, paper, taken) {
                soft.word_along((at, way), size[0], size[1]);
            }
        }
    }

    /// The gullies with their marks: those of the terraces have the first numbers.
    fn gullies(&self, paper: &mut Paper, taken: &mut Taken, soft: &mut Soft) {
        let k = paper.scale;
        let high = style().letters_mm.usual;
        let before = terraces(self.p).flat_map(|(_, sky)| &sky.drains);
        let before = before.filter(|d| d.kind == DrainKind::Gully).count();
        for (n, at) in self.gullies.iter().enumerate() {
            gully(paper, *at, taken);
            let text = format!(
                "{}{}",
                crate::rafters::terrace::gully_mark(),
                before + n + 1
            );
            let long = wide(&text) * high * k;
            let (near, tall) = (2.6 * k, high * k);
            let mut places = Vec::new();
            for far in [near, 1.6 * near, 2.2 * near, 3.0 * near] {
                places.extend([
                    [at[0] + far, at[1] - tall / 2.0],
                    [at[0] - far - long, at[1] - tall / 2.0],
                    [at[0] - long / 2.0, at[1] + far],
                    [at[0] - long / 2.0, at[1] - far - tall],
                ]);
            }
            let mut places: Vec<(P2, P2)> = places.into_iter().map(|q| (q, [1.0, 0.0])).collect();
            // The falls make way for it, the edge of the roof does not.
            let open = taken.open(&places, [long, tall], 0.0);
            if !open.is_empty() {
                places = open;
            }
            if let Some((at, way)) = taken.first(&places, long, tall) {
                paper.text(&text, at, high, Stand::Left, "TEXT");
                soft.word_along((at, way), long, tall);
            }
        }
    }

    /// What the roof is covered with and how much of it there is.
    fn table(&self) -> Table {
        let w = words();
        let heads = [
            (w.column("what"), 58.0, false),
            (w.column("much"), 26.0, true),
        ];
        let mut t = Table::new(w.told("roof", &[]), &heads);
        // The roofs together, by what covers them.
        let mut areas: Vec<(String, f64)> = Vec::new();
        let mut long = [0.0; KINDS.len()];
        let mut gullies = 0;
        for r in &self.p.arch.roofs {
            let m = measure(&slopes_of(r));
            let cover = w.told(cover_of(r), &[]);
            match areas.iter_mut().find(|a| a.0 == cover) {
                Some(a) => a.1 += m.area_mm2,
                None => areas.push((cover, m.area_mm2)),
            }
            let own = [
                m.ridge_mm,
                m.hip_mm,
                m.valley_mm,
                m.eaves_mm,
                m.rake_mm,
                m.top_mm,
                m.break_mm,
            ];
            long.iter_mut().zip(own).for_each(|(a, b)| *a += b);
            gullies += r
                .drains
                .iter()
                .filter(|d| d.kind == DrainKind::Gully)
                .count();
        }
        for (cover, mm2) in areas {
            let what = w.told("roof_area", &[("cover", cover)]);
            t.rows.push(vec![capital(&what), num2(mm2 / 1e6)]);
        }
        for ((_, key), mm) in KINDS.iter().zip(long).filter(|(_, mm)| *mm > 5.0) {
            let what = w.told("in_metres", &[("what", w.told(key, &[]))]);
            t.rows.push(vec![capital(&what), num2(mm / 1000.0)]);
        }
        if gullies > 0 {
            t.rows
                .push(vec![w.told("gullies", &[]), gullies.to_string()]);
        }
        t.fitted()
    }
}

/// What a roof is covered with, by its name among the words.
pub(super) fn cover_of(r: &Roof) -> &str {
    match r.kind {
        RoofKind::Flat => "membrane",
        _ => roof_rules().cover(r.gentlest().0),
    }
}

/// The edges of a roof one looks for by their names.
const KINDS: [(EdgeKind, &str); 7] = [
    (EdgeKind::Ridge, "ridge"),
    (EdgeKind::Hip, "hip"),
    (EdgeKind::Valley, "valley"),
    (EdgeKind::Eaves, "eaves"),
    (EdgeKind::Rake, "rake"),
    (EdgeKind::Top, "top"),
    (EdgeKind::Break, "break"),
];

/// With a capital letter at the beginning.
fn capital(text: &str) -> String {
    let mut all = text.chars();
    let first = all.next().map(|c| c.to_uppercase().to_string());
    first.unwrap_or_default() + all.as_str()
}

fn num(v: f64) -> String {
    sikkatu_model::lang::num(v)
}

/// A slope from above.
fn flat(s: &Slope) -> Vec<P2> {
    s.ring().iter().map(|q| [q[0], q[1]]).collect()
}

/// The arrow down a slope with how steep it is.
fn down(s: &Slope, paper: &mut Paper, taken: &mut Taken, soft: &mut Soft) {
    let [x, y] = s.rise;
    let long = (x * x + y * y).sqrt();
    if long < 1e-6 {
        return;
    }
    let way = [-x / long, -y / long];
    let pct = num((long * 100.0).round());
    let deg = num(s.degrees().round());
    let text = words().told("slope", &[("deg", deg), ("pct", pct)]);
    let ring = flat(s);
    let [x0, y0, x1, y1] = around(ring.iter().copied());
    let mid = {
        let n = ring.len() as f64;
        ring.iter()
            .fold([0.0; 2], |m, q| [m[0] + q[0] / n, m[1] + q[1] / n])
    };
    let mut cells: Vec<P2> = Vec::new();
    let step = ((x1 - x0).max(y1 - y0) / 80.0).max(50.0);
    let mut v = y0 + step / 2.0;
    while v < y1 {
        let mut u = x0 + step / 2.0;
        while u < x1 {
            if crate::rafters::holds(&ring, [u, v]) {
                cells.push([u, v]);
            }
            u += step;
        }
        v += step;
    }
    cells.sort_by(|a, b| crate::paper::far(*a, mid).total_cmp(&crate::paper::far(*b, mid)));
    let holds = |q: P2| crate::rafters::holds(&ring, q);
    if let Some((at, way, size)) = arrow(way, &text, &cells, &holds, paper, taken) {
        soft.word_along((at, way), size[0], size[1]);
    }
}

/// An arrow that goes `way` with a text along it, about one of these places, the first with room.
/// Where the two begin, the way they are read, how long and high they are.
fn arrow(
    way: P2,
    text: &str,
    about: &[P2],
    holds: &dyn Fn(P2) -> bool,
    paper: &mut Paper,
    taken: &mut Taken,
) -> Option<(P2, P2, P2)> {
    let k = paper.scale;
    let high = style().letters_mm.usual;
    let long = (wide(text) * high + 3.0) * k;
    // One that is all but upright or level is so: a text along it is not turned over.
    let way = match way.map(|v| v.abs() <= 0.01) {
        [true, _] => [0.0, way[1].signum()],
        [_, true] => [way[0].signum(), 0.0],
        _ => way,
    };
    let forth = way[0] > 0.0 || way[0] == 0.0 && way[1] > 0.0;
    let read = if forth { way } else { way.map(|v| -v) };
    let up = [-read[1], read[0]];
    let tall = 4.6 * k;
    let on = |q: P2, w: P2, by: f64| [q[0] + w[0] * by, q[1] + w[1] * by];
    let places: Vec<(P2, P2)> = about
        .iter()
        .filter_map(|c| {
            let low = on(on(*c, read, -long / 2.0), up, -k);
            let ends = [low, on(low, read, long)];
            let far = ends.map(|q| on(q, up, tall));
            let ok = ends.iter().chain(&far).all(|q| holds(*q));
            ok.then_some((low, read))
        })
        .collect();
    let (low, _) = taken.first(&places, long, tall)?;
    let a = on(low, up, k);
    let b = on(a, read, long);
    paper.arrow(if forth { a } else { b }, if forth { b } else { a });
    let foot = on(on(a, read, long / 2.0), up, k);
    paper.text_along(text, foot, high, read, Stand::Middle);
    Some((low, read, [long, tall]))
}
