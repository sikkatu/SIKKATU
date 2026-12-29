// SPDX-License-Identifier: AGPL-3.0-or-later
//! The house on its plot: the boundary with its corners and the length of its sides, how far from it
//! the outer axes of the house are, the lines nothing may be built beyond. Who has a tape finds a
//! corner of the house from two corners of the plot, who has an instrument by the coordinates.

use sikkatu_model::roof::slopes_of;
use sikkatu_model::{Project, UtmOrigin, Xy};

use super::blocks::ground;
use super::lay::laid;
use super::plan::{north, NORTH_MM};
use super::setout::{metres_of, walls, Base};
use super::soft::Soft;
use super::solids::Drawn;
use super::{storeys, words, Page};
use crate::paper::{over, style, wide, Ink, Paper, Stand, Taken, P2};
use crate::rafters::metres;
use crate::rafters::table::{notes, notes_high, Table};
use crate::row::{boxes, forth, Room};

/// From a side of the plot to the row with its length, and to the word of the road beyond that.
const SIDE_MM: f64 = 7.0;
const ROAD_MM: f64 = 13.0;
/// What stands beside a side without the road.
const BESIDE_MM: f64 = 12.5;
/// The number of a corner: how near to the corner its circle may be, and the radius of that.
const CORNER_MM: f64 = 5.6;
const CIRCLE_MM: f64 = 2.6;
/// The face of a wall is no farther than this from its axis, millimetres.
const WALL_MM: f64 = 700.0;
/// The axes go on so far beyond the corners.
const BEYOND_MM: f64 = 4.0;
const NOTES_MM: f64 = 120.0;

/// A size from a corner between the axes to the boundary.
struct Tie {
    ends: [P2; 2],
    /// A point of its line.
    at: P2,
    /// What is in its way there.
    bad: usize,
    lines: Vec<[f64; 2]>,
}

struct Plot<'p> {
    p: &'p Project,
    /// Its corners in the order they are given.
    ring: Vec<P2>,
    /// The way along every side and the way out of the plot there.
    sides: Vec<[P2; 2]>,
    road: Option<usize>,
    setbacks: Vec<f64>,
    base: Option<Base<'p>>,
    /// The outlines of the walls on the ground.
    walls: Vec<Vec<P2>>,
}

fn whole(q: &Xy) -> P2 {
    [q.0 .0 as f64, q.1 .0 as f64]
}

fn dot(a: P2, b: P2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

fn on(from: P2, way: P2, by: f64) -> P2 {
    [from[0] + way[0] * by, from[1] + way[1] * by]
}

/// The sheet of the house on its plot; none where no plot is given.
pub(super) fn page(p: &Project, number: usize) -> Result<Option<Page>, String> {
    let Some(plot) = Plot::new(p) else {
        return Ok(None);
    };
    let w = words();
    let mm = over_ground(p);
    let mut told = vec![w.note("marks", &[]), w.note("ties", &[])];
    let corners = plot.corners();
    if corners.is_some() {
        told.push(w.note("tape", &[]));
    }
    told.push(w.note("zero", &[("mm", mm)]));
    let tables: Vec<Table> = [Some(plot.table()), corners]
        .into_iter()
        .flatten()
        .collect();
    let mut beside: Vec<P2> = tables.iter().map(|t| [t.wide(), t.high()]).collect();
    beside.push([NOTES_MM, notes_high(&told, NOTES_MM)]);
    let deg = p.site.north_angle_deg.as_ref().map(|a| a.value.0);
    beside.extend(deg.map(|_| NORTH_MM));
    let size = |k: f64| {
        let [x0, y0, x1, y1] = plot.reach(k);
        [(x1 - x0) / k, (y1 - y0) / k]
    };
    let laid = laid("plot", &size, &beside).ok_or("the plot is larger than any paper")?;
    let k = laid.scale;
    let [x0, _, _, y1] = plot.reach(k);
    let corner = laid.corner([x0, y1]);
    let mut paper = Paper::new(k)?;
    plot.draw(&mut paper);
    for (t, at) in tables.iter().zip(&laid.beside) {
        t.draw(&mut paper, laid.on(corner, *at));
    }
    if let Some(at) = laid.beside.get(tables.len()) {
        notes(
            &mut paper,
            &w.head("notes"),
            &told,
            laid.on(corner, *at),
            NOTES_MM,
        );
    }
    if let Some((deg, at)) = deg.zip(laid.beside.last()) {
        north(deg, &mut paper, laid.on(corner, *at));
    }
    Ok(Some(Page {
        number: format!("A-{number}"),
        name: "plot".into(),
        title: w.title("plot", &[]),
        paper,
        format: laid.format,
        corner,
    }))
}

/// How high the zero of the house is over the ground beside it.
pub(super) fn over_ground(p: &Project) -> String {
    let zero = storeys(p).first().map_or(0.0, |l| l.elevation_mm.0 as f64);
    format!("{}", (zero - ground(p)).round() as i64)
}

impl<'p> Plot<'p> {
    fn new(p: &'p Project) -> Option<Plot<'p>> {
        let ring: Vec<P2> = p.site.boundary.as_ref()?.value.iter().map(whole).collect();
        let n = ring.len();
        if n < 3 {
            return None;
        }
        let area: f64 = (0..n)
            .map(|i| {
                let (a, b) = (ring[i], ring[(i + 1) % n]);
                a[0] * b[1] - a[1] * b[0]
            })
            .sum();
        let turn = if area > 0.0 { 1.0 } else { -1.0 };
        let sides = (0..n).map(|i| {
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            let long = crate::paper::far(a, b).max(1.0);
            let way = [(b[0] - a[0]) / long, (b[1] - a[1]) / long];
            [way, [way[1] * turn, -way[0] * turn]]
        });
        let road = p
            .site
            .road_edge
            .as_ref()
            .map(|e| e.value as usize)
            .filter(|i| *i < n);
        let setbacks = p
            .site
            .setbacks
            .iter()
            .flat_map(|s| &s.value)
            .map(|v| v.0 as f64);
        let setbacks: Vec<f64> = setbacks.collect();
        Some(Plot {
            p,
            sides: sides.collect(),
            road,
            setbacks: if setbacks.len() == n {
                setbacks
            } else {
                Vec::new()
            },
            base: Base::of(p),
            walls: storeys(p).first().map(|l| walls(p, l)).unwrap_or_default(),
            ring,
        })
    }

    fn side(&self, i: usize) -> [P2; 2] {
        [self.ring[i], self.ring[(i + 1) % self.ring.len()]]
    }

    /// The middle of the circle with the number of a corner: as near to it as the sizes of its two
    /// sides let it, which come together at a blunt corner.
    fn mark(&self, i: usize, k: f64) -> P2 {
        let n = self.ring.len();
        let [before, own] = [(i + n - 1) % n, i].map(|i| self.sides[i][1]);
        let out = [before[0] + own[0], before[1] + own[1]];
        let long = dot(out, out).sqrt();
        let out = if long < 1e-6 {
            own
        } else {
            out.map(|v| v / long)
        };
        // The way there by one of the sides: out of the plot, and along it beyond the corner.
        let cos = dot(out, own);
        let sin = (1.0 - cos * cos).max(0.0).sqrt();
        let over = style().beyond_mm();
        let clear = |far: &f64| {
            let (u, v) = (far * cos, far * sin);
            let line = [(u - SIDE_MM - over).max(0.0), v];
            let row = [u - SIDE_MM, (v - over).max(0.0)];
            let off = |q: P2| dot(q, q).sqrt() - CIRCLE_MM;
            off(line) >= 1.0 && off(row) >= 0.5
        };
        let mut all = (0..80).map(|n| CORNER_MM + 0.2 * f64::from(n));
        on(self.ring[i], out, all.find(clear).unwrap_or(CORNER_MM) * k)
    }

    /// The box of the plot with all that stands outside it.
    fn reach(&self, k: f64) -> [f64; 4] {
        let high = style().letters_mm.usual;
        let mut out = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        for (i, [_, away]) in self.sides.iter().enumerate() {
            let far = if self.road == Some(i) {
                ROAD_MM + high + 1.0
            } else {
                BESIDE_MM
            };
            for q in self.side(i) {
                let q = on(q, *away, far * k);
                out = [
                    out[0].min(q[0]),
                    out[1].min(q[1]),
                    out[2].max(q[0]),
                    out[3].max(q[1]),
                ];
            }
        }
        for [x, y] in (0..self.ring.len()).map(|i| self.mark(i, k)) {
            let r = (CIRCLE_MM + 0.5) * k;
            out = [
                out[0].min(x - r),
                out[1].min(y - r),
                out[2].max(x + r),
                out[3].max(y + r),
            ];
        }
        out
    }

    fn draw(&self, paper: &mut Paper) {
        let mut taken = Taken::default();
        paper.path(&self.ring, true, "PLOT", Ink::Cut);
        for i in 0..self.ring.len() {
            let [a, b] = self.side(i);
            taken.line(a, b);
        }
        let mut soft = Soft::default();
        self.clear_lines(&mut soft, &mut taken);
        self.house(paper, &mut soft, &mut taken);
        self.lengths(paper, &mut taken);
        if let Some(base) = &self.base {
            self.axes(base, paper, &mut taken);
            self.ties(base, paper, &mut soft, &mut taken);
            self.names(base, paper, &mut soft, &mut taken);
        }
        self.levels(paper, &mut soft, &mut taken);
        self.road(paper);
        soft.draw(paper, [0.0; 2]);
    }

    /// The lines nothing may be built beyond, where the setbacks are given.
    fn clear_lines(&self, soft: &mut Soft, taken: &mut Taken) {
        let n = self.ring.len();
        if self.setbacks.iter().all(|s| *s < 1.0) {
            return;
        }
        let from = |i: usize| on(self.ring[i], self.sides[i][1], -self.setbacks[i]);
        // Where the line along each side meets that along the one before it.
        let mut points = Vec::new();
        for i in 0..n {
            let before = (i + n - 1) % n;
            let ([d, _], [e, _]) = (self.sides[before], self.sides[i]);
            let (a, b) = (from(before), from(i));
            let cross = d[0] * e[1] - d[1] * e[0];
            if cross.abs() < 1e-6 {
                points.push(b);
                continue;
            }
            let t = ((b[0] - a[0]) * e[1] - (b[1] - a[1]) * e[0]) / cross;
            points.push(on(a, d, t));
        }
        for (i, a) in points.iter().enumerate() {
            soft.line([*a, points[(i + 1) % n]], ("HIDDEN", Ink::Thin), &[], taken);
        }
    }

    /// The walls on the ground and how far the roof goes out over them.
    fn house(&self, paper: &mut Paper, soft: &mut Soft, taken: &mut Taken) {
        let mut drawn = Drawn::default();
        for ring in &self.walls {
            paper.path(ring, true, "WALL", Ink::Cut);
            for (i, a) in ring.iter().enumerate() {
                let b = ring[(i + 1) % ring.len()];
                drawn.left(*a, b);
                taken.line(*a, b);
            }
        }
        // Where people sit outside, and what else is on the ground without walls.
        let first = storeys(self.p).first().map(|l| &l.id);
        let open = self.p.arch.spaces.iter();
        for s in open.filter(|s| Some(&s.level) == first) {
            let ring: Vec<P2> = s.contour.iter().map(whole).collect();
            for i in &s.open_sides {
                let i = *i as usize % ring.len();
                let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
                // Two rooms inside may be one as well.
                let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
                if self.walls.iter().any(|w| crate::rafters::holds(w, mid)) {
                    continue;
                }
                for ends in drawn.left(a, b) {
                    soft.line(ends, ("FLOOR", Ink::Thin), &[], taken);
                }
            }
        }
        let roofs = self.p.arch.roofs.iter().flat_map(slopes_of);
        let roofs: Vec<_> = roofs
            .map(|s| {
                s.ring()
                    .iter()
                    .map(|q| super::blocks::pt([q[0], q[1]]))
                    .collect()
            })
            .map(|r| sikkatu_geom::Shape::from(sikkatu_geom::Poly::new(r)))
            .collect();
        for s in sikkatu_geom::joined(&roofs, &[]).unwrap_or_default().shapes {
            let ring: Vec<P2> = s
                .outer
                .points()
                .iter()
                .map(|q| [q.x as f64, q.y as f64])
                .collect();
            for (i, a) in ring.iter().enumerate() {
                for ends in drawn.left(*a, ring[(i + 1) % ring.len()]) {
                    soft.line(ends, ("ROOF", Ink::Thin), &[], taken);
                }
            }
        }
    }

    /// The lengths of the sides, and the numbers of the corners between them.
    fn lengths(&self, paper: &mut Paper, taken: &mut Taken) {
        let k = paper.scale;
        for (i, [way, away]) in self.sides.iter().enumerate() {
            let [a, b] = self.side(i);
            let under = dot(over(*way), *away) < 0.0;
            let room = Room {
                open: [true; 2],
                under,
                ..Room::default()
            };
            for q in paper.row(&[a, b], *way, on(a, *away, SIDE_MM * k), room) {
                taken.take([q[0], q[1]], [q[2], q[3]]);
            }
            let row = [a, b].map(|q| on(q, *away, SIDE_MM * k));
            taken.line(row[0], row[1]);
            taken.line(a, row[0]);
            taken.line(b, row[1]);
        }
        let high = style().letters_mm.usual;
        for i in 0..self.ring.len() {
            let mid = self.mark(i, k);
            paper.circle(mid, CIRCLE_MM * k, "TEXT", Ink::Thin);
            let foot = [mid[0], mid[1] - high / 2.0 * k];
            paper.text(&(i + 1).to_string(), foot, high, Stand::Middle, "TEXT");
            let r = CIRCLE_MM * k;
            taken.take([mid[0] - r, mid[1] - r], [mid[0] + r, mid[1] + r]);
        }
    }

    /// How far from the boundary the corners between the axes are, square to each side: one size
    /// where the axes go along the side, else two of them.
    fn ties(&self, base: &Base, paper: &mut Paper, soft: &mut Soft, taken: &mut Taken) {
        for (i, [way, away]) in self.sides.iter().enumerate() {
            let [a, b] = self.side(i);
            let long = crate::paper::far(a, b);
            // How far along the side and how far from it each corner is.
            let mut near: Vec<(f64, f64, P2)> = base
                .at()
                .iter()
                .map(|c| {
                    let d = [c[0] - a[0], c[1] - a[1]];
                    (dot(d, *way), -dot(d, *away), *c)
                })
                .collect();
            near.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.total_cmp(&b.0)));
            let least = near.first().map_or(0.0, |c| c.1);
            let level = near.iter().filter(|c| c.1 - least < 1.0).count() > 1;
            near.truncate(2);
            near.retain(|c| 0.0 <= c.0 && c.0 <= long && c.1 >= 1.0);
            let mut ties: Vec<Tie> = near
                .into_iter()
                .filter_map(|(_, deep, c)| {
                    self.tie([c, on(c, *away, deep)], [*way, *away], paper, taken)
                })
                .collect();
            if level {
                ties.sort_by_key(|t| t.bad);
                ties.truncate(1);
            }
            for t in ties {
                let room = Room {
                    open: [true; 2],
                    under: false,
                    lines: &t.lines,
                    firm: &t.lines,
                };
                for q in paper.row(&t.ends, *away, t.at, room) {
                    taken.take([q[0], q[1]], [q[2], q[3]]);
                    soft.word(q);
                }
                let long = crate::paper::far(t.ends[0], t.ends[1]);
                taken.line(t.at, on(t.at, *away, long));
                taken.line(t.ends[0], t.at);
            }
        }
    }

    /// The best place of the line of a size from a corner to the boundary: beside the corner, off the
    /// house, off other lines and words. None where the house is in its way.
    fn tie(
        &self,
        ends: [P2; 2],
        [way, away]: [P2; 2],
        paper: &Paper,
        taken: &Taken,
    ) -> Option<Tie> {
        let k = paper.scale;
        let deep = crate::paper::far(ends[0], ends[1]);
        let half = style().dim_mm() / 2.0 + 0.2;
        let stripe = [style().over_mm() - half, style().over_mm() + half].map(|v| v * k);
        let one = |(n, off): (usize, f64)| {
            let at = on(ends[0], way, off * k);
            // A wall is behind the axis it stands on, not farther.
            let through = self.walls.iter().any(|ring| {
                (0..ring.len()).any(|i| {
                    let [p, q] = [ring[i], ring[(i + 1) % ring.len()]].map(|p| {
                        let d = [p[0] - at[0], p[1] - at[1]];
                        [dot(d, way), dot(d, away)]
                    });
                    let across = (p[0] > 0.0) != (q[0] > 0.0);
                    let there = p[1] + (q[1] - p[1]) * p[0] / (p[0] - q[0]);
                    across && WALL_MM < there && there < deep
                })
            });
            if through {
                return None;
            }
            // Beyond the boundary are the rows of its lengths.
            let read = forth(away);
            let end = dot(on(at, away, deep + k), read);
            let there = |soft: bool| {
                let mut lines = taken.across(read, at, stripe, soft);
                lines.push(if dot(read, away) > 0.0 {
                    [end, f64::MAX]
                } else {
                    [f64::MIN, end]
                });
                let room = Room {
                    open: [true; 2],
                    under: false,
                    lines: &lines,
                    firm: &lines,
                };
                (boxes(&ends, away, at, k, room), lines)
            };
            // Its number stands between the corner and the boundary, on a thin line if it must.
            let inside = |b: &[f64; 4]| {
                let off = [(b[0] + b[2]) / 2.0 - at[0], (b[1] + b[3]) / 2.0 - at[1]];
                (0.0..=deep).contains(&dot(off, away))
            };
            let (mut own, mut lines) = there(true);
            if !own.iter().all(inside) {
                (own, lines) = there(false);
            }
            let own = own.iter().map(|b| (taken.under(b).0, taken.through(b)));
            let bad: usize = own.map(|(word, lines)| usize::from(word) * 4 + lines).sum();
            let beside = taken.beside([at, on(at, away, deep)], 0.9 * k);
            Some(Tie {
                ends,
                at,
                bad: (bad + beside) * 10 + n,
                lines,
            })
        };
        let offs = [-6.0, -8.0, -10.0, -4.5, 6.0, 8.0, 10.0, -12.0, 12.0];
        offs.into_iter()
            .enumerate()
            .filter_map(one)
            .min_by_key(|t| t.bad)
    }

    /// The axes one begins with.
    fn axes(&self, base: &Base, paper: &mut Paper, taken: &mut Taken) {
        let k = paper.scale;
        let at = base.at();
        let far = BEYOND_MM * k;
        for i in 0..4 {
            let (a, b) = (at[i], at[(i + 1) % 4]);
            let long = crate::paper::far(a, b).max(1.0);
            let way = [(b[0] - a[0]) / long, (b[1] - a[1]) / long];
            let (a, b) = (on(a, way, -far), on(b, way, far));
            paper.axis(a, b);
            taken.line(a, b);
        }
    }

    /// The names of the corners between them.
    fn names(&self, base: &Base, paper: &mut Paper, soft: &mut Soft, taken: &mut Taken) {
        let k = paper.scale;
        let at = base.at();
        let high = style().letters_mm.usual;
        let mid = [(at[0][0] + at[2][0]) / 2.0, (at[0][1] + at[2][1]) / 2.0];
        for (c, name) in at.iter().zip(base.names()) {
            paper.dot(*c);
            let long = wide(&name) * high * k;
            let tall = high * k;
            // Inside the house first.
            let mut places = Vec::new();
            for far in [1.6, 2.6, 4.0] {
                for [right, up] in [[1.0, 1.0], [1.0, -1.0], [-1.0, 1.0], [-1.0, -1.0]] {
                    let right = if mid[0] > c[0] { right } else { -right };
                    let up = if mid[1] > c[1] { up } else { -up };
                    let x = if right > 0.0 {
                        c[0] + far * k
                    } else {
                        c[0] - far * k - long
                    };
                    let y = if up > 0.0 {
                        c[1] + far * k
                    } else {
                        c[1] - far * k - tall
                    };
                    places.push(([x, y], [1.0, 0.0]));
                }
            }
            if let Some((at, way)) = taken.first(&places, long, tall) {
                paper.text(&name, at, high, Stand::Left, "TEXT");
                soft.word_along((at, way), long, tall);
            }
        }
    }

    /// The zero of the house in it, the height of the ground beside it.
    fn levels(&self, paper: &mut Paper, soft: &mut Soft, taken: &mut Taken) {
        let zero = storeys(self.p)
            .first()
            .map_or(0.0, |l| l.elevation_mm.0 as f64);
        let (lo, hi) = match &self.base {
            Some(b) => (b.at()[0], b.at()[2]),
            None => return,
        };
        let mut inside = Vec::new();
        let mut beside = Vec::new();
        let k = paper.scale;
        for v in [0.5, 0.4, 0.6, 0.3, 0.7, 0.2, 0.8] {
            for u in [0.5, 0.4, 0.6, 0.3, 0.7, 0.2, 0.8] {
                let at = |c: usize, t: f64| lo[c] + (hi[c] - lo[c]) * t;
                inside.push([at(0, u), at(1, v)]);
            }
        }
        // All of its frame is between the walls, in a house on wings too.
        let [w, h] = [9.0 * k, 3.5 * k];
        let within = |q: &P2| {
            let ends = [[-w, -h], [w, -h], [w, h], [-w, h], [0.0, 0.0]];
            let mut ends = ends.iter().map(|e| [q[0] + e[0], q[1] + e[1]]);
            ends.all(|e| self.walls.iter().any(|r| crate::rafters::holds(r, e)))
        };
        let own: Vec<P2> = inside.iter().copied().filter(within).collect();
        if !own.is_empty() {
            inside = own;
        }
        for far in [8.0, 11.0, 14.0, 18.0, 23.0, 6.0] {
            for t in [0.5, 0.3, 0.7, 0.1, 0.9] {
                let at = |c: usize| lo[c] + (hi[c] - lo[c]) * t;
                beside.extend([
                    [at(0), lo[1] - far * k],
                    [at(0), hi[1] + far * k],
                    [hi[0] + far * k, at(1)],
                    [lo[0] - far * k, at(1)],
                ]);
            }
        }
        let outside = |q: &P2| !self.walls.iter().any(|w| crate::rafters::holds(w, *q));
        beside.retain(|q| crate::rafters::holds(&self.ring, *q) && outside(q));
        for (z, places) in [(zero, inside), (ground(self.p), beside)] {
            if let Some(b) = super::levels::framed(&metres(z), &places, paper, taken) {
                soft.word(b);
            }
        }
    }

    /// The word of the road beside its side.
    fn road(&self, paper: &mut Paper) {
        let Some(i) = self.road else {
            return;
        };
        let k = paper.scale;
        let [mut way, away] = self.sides[i];
        let [a, b] = self.side(i);
        if dot(over(way), [-way[1], way[0]]) < 0.0 {
            way = way.map(|v| -v);
        }
        let high = style().letters_mm.usual;
        let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
        // The foot of the letters: they stand over it as one reads them.
        let up = dot([-way[1], way[0]], away) > 0.0;
        let far = if up { ROAD_MM } else { ROAD_MM + high };
        let at = on(mid, away, far * k);
        paper.text_along(&words().told("road", &[]), at, high, way, Stand::Middle);
    }

    fn origin(&self) -> Option<&UtmOrigin> {
        self.p.site.utm_origin.as_ref().map(|o| &o.value)
    }

    /// `x`, `y` and, where the plot is on the map, the coordinates there.
    fn place(&self, q: P2) -> Vec<String> {
        let mut out: Vec<String> = q.iter().map(|v| metres_of(*v)).collect();
        if let Some(o) = self.origin() {
            let at = Xy::new(q[0].round() as i64, q[1].round() as i64);
            let (e, n) = o.on_grid(at);
            out.extend([e, n].map(|v| metres_of(v * 1000.0)));
        }
        out
    }

    fn heads(&self) -> Vec<(String, f64, bool)> {
        let keys: &[&str] = match self.origin() {
            Some(_) => &["x", "y", "east", "north"],
            None => &["x", "y"],
        };
        let wide = |k: &str| if k.len() > 1 { 24.0 } else { 17.0 };
        keys.iter()
            .map(|k| (words().column(k), wide(k), true))
            .collect()
    }

    /// The corners of the plot.
    fn table(&self) -> Table {
        let w = words();
        let mut heads = vec![(w.column("corner"), 12.0, true)];
        heads.extend(self.heads());
        heads.push((w.column("side"), 26.0, true));
        if !self.setbacks.is_empty() {
            heads.push((w.column("setback"), 30.0, true));
        }
        let mut t = Table::new(w.head("plot"), &heads);
        for (i, c) in self.ring.iter().enumerate() {
            let [a, b] = self.side(i);
            let mut row = vec![(i + 1).to_string()];
            row.extend(self.place(*c));
            row.push(metres_of(crate::paper::far(a, b)));
            row.extend(self.setbacks.get(i).map(|s| metres_of(*s)));
            t.rows.push(row);
        }
        t.fitted()
    }

    /// The corners of the house with how far each is from two corners of the plot.
    fn corners(&self) -> Option<Table> {
        let base = self.base.as_ref()?;
        let w = words();
        let mut heads = vec![(w.column("axes"), 14.0, false)];
        heads.extend(self.heads());
        heads.push((w.column("tape"), 46.0, false));
        let mut t = Table::new(w.head("corners"), &heads);
        for (c, name) in base.at().iter().zip(base.names()) {
            let mut row = vec![name];
            row.extend(self.place(*c));
            let far = |i: usize| crate::paper::far(self.ring[i], *c);
            // What belongs together stays on one line.
            let two = self
                .two(*c)
                .map(|i| format!("{}\u{a0}\u{2014}\u{a0}{}", i + 1, metres_of(far(i))));
            row.push(two.join("; "));
            t.rows.push(row);
        }
        Some(t.fitted())
    }

    /// The two corners of the plot a point is found from with a tape: near ones, seen from it at
    /// about a right angle.
    fn two(&self, q: P2) -> [usize; 2] {
        let mut best = (f64::MAX, [0, 1]);
        for i in 0..self.ring.len() {
            for j in i + 1..self.ring.len() {
                let [a, b] = [i, j].map(|i| [self.ring[i][0] - q[0], self.ring[i][1] - q[1]]);
                let cross = (a[0] * b[1] - a[1] * b[0]).abs();
                let [da, db] = [dot(a, a), dot(b, b)];
                // An error of a tape grows with the length, that of the place as the lines meet at
                // a sharper angle.
                let bad = (da + db).sqrt() * (da * db).sqrt() / cross.max(1.0);
                if bad < best.0 - 1e-6 {
                    best = (bad, [i, j]);
                }
            }
        }
        best.1
    }
}
