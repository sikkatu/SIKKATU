// SPDX-License-Identifier: AGPL-3.0-or-later
//! Every bar of a house (PR 5.3), [`sikkatu_model::rebar`]: from the bars that were chosen to
//! those that are cut, bent and laid.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};

use sikkatu_geom::Poly;
use sikkatu_model::rebar::*;
use sikkatu_model::units::poly;
use sikkatu_model::{landing, Real, Sha256Hex, Stair};

use crate::baskets::{self, Pit};
use crate::beam::{Line, Tied};
use crate::caps::{Cap, CapHeld};
use crate::column::Post;
use crate::courses::{self, Course, Frame};
use crate::cutting::{plan, Item, Pattern};
use crate::flanks::{self, Flanks};
use crate::flights::{self, Floors};
use crate::ground::{self, Floor};
use crate::house::{Beam, Chosen, House};
use crate::mats::{self, Mat, Rib};
use crate::net::{Netted, Plate};
use crate::parapets;
use crate::plan::Axis;
use crate::posts;
use crate::practice::{kg_m, practice};
use crate::rod::{cross, dot, minus, radius, size, times, way, P3};
use crate::slabs::{Flight, FlightHeld, Slabs};
use crate::space::Body;
use crate::stands::{self, Stand};
use crate::twins::{self, Place};
use crate::yard::{Lay, Yard, ORDERS};

/// A house with all that was chosen for it.
pub struct Site<'s, 'a> {
    pub house: &'s House<'a>,
    pub chosen: &'s Chosen,
    pub slabs: &'s Slabs<'a>,
    pub caps: &'s [Cap<'a>],
    pub held: &'s [CapHeld],
    pub flanks: &'s Flanks<'a>,
    /// What holds the landings of stairs where no wall does.
    pub landings: &'s [posts::Held<'a>],
    /// The parapets of its terraces.
    pub guards: &'s [parapets::Guard<'a>],
    /// The marks of the lines of beams.
    pub marks: Vec<(bool, u32)>,
}

/// The bars of a house where they lie.
pub struct Placed<'y, 'a> {
    pub yard: Yard<'y>,
    /// How many of them have no good places.
    pub wrong: usize,
    /// The parapets as their nets came to stand.
    pub guards: Vec<parapets::Guard<'a>>,
}

impl<'a> Site<'_, 'a> {
    /// Whether the slab `id` is that of a terrace on a roof, lower than its floor (PR 5.7).
    fn lower(&self, id: &str) -> bool {
        let slabs = &self.house.p.structure.slabs;
        slabs.iter().any(|s| s.id.as_str() == id && s.drop_mm.0 > 0)
    }

    /// How high the bars along the bottom of the foundation under the column `i` are.
    fn floor(&self, i: usize) -> f64 {
        let ribs = practice().spacer_mm.ribs;
        let bottom = self.house.p.structure.columns[i].bottom_z_mm.0 as f64;
        let cap = self.caps.iter().zip(self.held).find(|c| c.0.post == i);
        if let Some((cap, held)) = cap {
            return bottom - cap.h + cap.inside + 2.0 * ribs * held.basket.d as f64;
        }
        let plates = self.slabs.plates.iter().zip(&self.chosen.nets.plates);
        let raft = plates
            .filter(|(q, _)| q.raft)
            .find(|(q, _)| q.top >= bottom);
        let of = |(q, net): (&Plate, &Netted)| {
            let body = &q.slabs[0].body;
            q.top - body.h + body.under + 2.0 * ribs * net.net.d as f64
        };
        raft.map_or(bottom + practice().spacer_mm.frame, of)
    }

    fn stands<'t>(&'t self, posts: &'t [&'t Post<'a>]) -> Vec<Stand<'t, 'a>> {
        let p = self.house.p;
        let axis = |id| {
            let g = p.grid.iter().find(|g| &g.id == id);
            g.map_or(0.0, |g| g.pos_mm.0 as f64)
        };
        let of = |(i, (post, held)): (usize, (&'t &'t Post<'a>, &'t _))| {
            let c = &p.structure.columns[i];
            // The storeys are as high as the shallowest of the beams leaves them, of the
            // reckoning; here nothing of the deepest is to be in them.
            let here = |b: &&Beam| b.nodes.iter().any(|n| **n == c.node);
            let beams = self.house.beams.iter().filter(here);
            let beams: Vec<[f64; 2]> = beams.map(|b| [b.top as f64 - b.h, b.top as f64]).collect();
            let clear = post.run.free.iter().map(|f| {
                let [low, high] = f.map(|v| c.bottom_z_mm.0 as f64 + v);
                let under = beams.iter().filter(|b| b[0] < low && low < b[1]);
                let over = beams.iter().filter(|b| b[0] < high && high < b[1]);
                [
                    under.fold(low, |a, b| a.max(b[1])),
                    over.fold(high, |a, b| a.min(b[0])),
                ]
            });
            Stand {
                clear: clear.collect(),
                id: &c.id,
                post,
                held,
                at: [axis(&c.node.x), axis(&c.node.y)],
                z: [c.bottom_z_mm.0 as f64, c.top_z_mm.0 as f64],
                floor: self.floor(i),
            }
        };
        posts
            .iter()
            .zip(&self.chosen.columns)
            .enumerate()
            .map(of)
            .collect()
    }

    /// The stairs with their bars.
    fn stairs(&self) -> Vec<(&'a Stair, flights::Bars)> {
        let nets = &self.chosen.nets;
        let shared = self.slabs.plates.iter().zip(&nets.plates);
        let shared = shared.filter(|(q, _)| !q.raft).map(|(_, n)| n.net).next();
        let details = self.house.norms.details();
        let all = self.slabs.flights.iter().zip(&nets.flights);
        let of = |(f, held): (&Flight<'a>, &FlightHeld)| {
            let stair = self.house.p.arch.stairs.iter().find(|s| &s.id == f.id)?;
            let net = shared.unwrap_or(held.along);
            let bars = flights::Bars {
                along: held.along,
                net,
                cover: f.body.under,
                mandrels: [held.along.d, net.d].map(|d| details.mandrel(d as f64, true)),
                bearing: landing::edge(self.house.p, stair).map_or(0, |e| e.bearing_mm()) as f64,
            };
            Some((stair, bars))
        };
        all.filter_map(of).collect()
    }

    /// What a stair stands on: a floor, or the lowest one, on the ground or on a raft.
    fn floors(&self, s: &Stair) -> Floors {
        let height = |id| {
            let level = self.house.p.levels.iter().find(|l| &l.id == id);
            level.map_or(0.0, |l| l.elevation_mm.0 as f64)
        };
        let (z, up) = (height(&s.from), height(&s.to));
        let plates = || self.slabs.plates.iter();
        let own = plates().find(|q| !q.raft && q.top == z);
        let raft = plates().find(|q| q.raft && q.top <= z);
        let of = |q: &Plate| [q.top, q.slabs[0].body.h];
        let ground = self.slabs.ground.map(|g| [z, g.h]);
        let nets = self.slabs.plates.iter().zip(&self.chosen.nets.plates);
        let above = nets.filter(|(q, _)| !q.raft && q.top == up);
        let above = above
            .map(|(q, n)| [true, false].map(|along_x| mats::height(q, n.net.d, true, along_x)));
        Floors {
            above: above
                .into_iter()
                .next()
                .unwrap_or([up - practice().net.ground_over_mm; 2]),
            foot: own
                .map(of)
                .or(ground)
                .or(raft.map(of))
                .unwrap_or([z, practice().net.ground_mm]),
        }
    }

    /// All the bars of the house. Where some are in each other's way it is laid once more, with
    /// places looked for in another order, and then the best of these ways is taken.
    pub fn laid(&self) -> Placed<'_, 'a> {
        let mut best = self.laid_in(0);
        for order in 1..ORDERS.len() {
            if best.wrong == 0 {
                break;
            }
            let next = self.laid_in(order);
            if next.wrong < best.wrong {
                best = next;
            }
        }
        best
    }

    /// All the bars, one after another, in one of the [`ORDERS`].
    fn laid_in(&self, order: usize) -> Placed<'_, 'a> {
        let (house, chosen) = (self.house, self.chosen);
        let tie = &chosen.tie;
        let mut yard = Yard::new(tie, house.norms.details(), order);
        // What the roof stands on is where that needs it: the bars find their way past.
        for c in house.cast {
            let body = Body {
                line: c.line.clone(),
                half: c.d_mm / 2.0,
            };
            let body = yard.space.put(body);
            yard.cast.push(body);
        }
        let posts: Vec<&Post> = house.posts.iter().map(|p| &p.1).collect();
        let columns = house.columns(tie);
        let stands = self.stands(&posts);
        // From the ground up: the baskets of the caps, the columns in them, the beams between
        // the columns and the slabs on the beams.
        let plates = house.plates();
        let pits = self.caps.iter().zip(self.held).map(|(cap, held)| Pit {
            cap,
            basket: held.basket,
            at: stands[cap.post].at,
            top: stands[cap.post].z[0],
            bars: chosen.columns[cap.post].cage.d,
        });
        let pits: Vec<Pit> = pits.collect();
        pits.iter()
            .for_each(|p| baskets::lay(&mut yard, &plates, p));
        let uprights = stands::raise(&mut yard, &columns, &stands);
        let beams = house.beams(tie);
        let lines = house.lines(chosen);
        let mut courses: Vec<Course> = Vec::new();
        for (n, (line, tied)) in lines.iter().zip(&chosen.lines).enumerate() {
            let on: Vec<_> = house.lines[n].iter().map(|i| &house.beams[*i]).collect();
            let first = on[0];
            let mut axes = vec![first.ends[0] as f64];
            axes.extend(on.iter().map(|b| b.ends[1] as f64));
            courses.push(Course {
                ids: on.iter().map(|b| b.id).collect(),
                mark: self.marks[n],
                frame: Frame {
                    along_x: first.along_x,
                    across: first.across as f64,
                },
                top: first.top as f64,
                axes,
                line,
                tied,
                ready: line.ready(),
                net: house.over_net(n, self.slabs, &chosen.nets),
                behind: house.deep_behind(n),
            });
        }
        courses.sort_by_key(|c| !c.frame.along_x);
        courses::lay(&mut yard, &beams, &courses);
        flanks::lay(&mut yard, &beams, &courses, self.flanks);
        let stock = house.shop.stock[house.shop.stock.len() - 1] as f64;
        stands::finish(&mut yard, &columns, &stands, &uprights, stock);
        let (rules, hook) = (yard.rules, yard.hook()[1]);
        let ribs_of = |grade: bool| -> Vec<Rib> {
            let lines = house.lines.iter().zip(lines.iter().zip(&chosen.lines));
            let ribs = lines.flat_map(|(ids, of)| ids.iter().map(move |i| (*i, of)));
            let ribs = ribs.map(|(i, of)| (&house.beams[i], of));
            let rib = |(b, (line, tied)): (&Beam, (&Line, &Tied))| {
                let axis = Axis {
                    along_x: b.along_x,
                    at: b.across as f64,
                    from: b.ends[0] as f64,
                    to: b.ends[1] as f64,
                };
                let corner = tie.corner(rules, tied.top.max(tied.bottom));
                Rib::new(
                    axis,
                    ([b.b, b.h], b.top as f64),
                    line,
                    [tie.d, corner, hook],
                )
            };
            ribs.filter(|(b, _)| b.grade == grade).map(rib).collect()
        };
        let grade = ribs_of(true);
        posts::lay(
            &mut yard,
            house,
            chosen,
            self.slabs,
            (self.landings, &grade),
        );
        let ribs = ribs_of(false);
        for (stair, bars) in self.stairs() {
            flights::lay(&mut yard, house.p, stair, &bars, &self.floors(stair), &ribs);
        }
        posts::edges(&mut yard, self.slabs, chosen, self.landings);
        // The stirrups of the columns at a height: in the way until they are taken away again.
        let around = |yard: &mut Yard, at: &dyn Fn(&Stand) -> f64| -> Vec<u32> {
            let all = stands.iter().filter_map(|s| s.round(yard, &columns, at(s)));
            let all: Vec<Body> = all.collect();
            all.into_iter().map(|b| yard.space.put(b)).collect()
        };
        for (plate, net) in self.slabs.plates.iter().zip(&chosen.nets.plates) {
            // Those at its height, and those whose side the slab of a terrace ends in (PR 5.7).
            let steps = plate.slabs.iter().any(|s| self.lower(s.id));
            let here = |r: &&Rib| {
                let step = steps && r.z[1] > plate.top && r.z[0] < plate.top;
                !plate.raft && (r.z[1] == plate.top || step)
            };
            let beams = ribs.iter().filter(here).copied().collect();
            let mat = Mat {
                part: plate.slabs[0].id.to_string(),
                plate,
                net,
                beams,
                into: plates.whole_length(net.net.d as f64, plate.slabs[0].body.concrete),
                bend: {
                    let d = net.net.d as f64;
                    radius(d, plates.norms.details().mandrel(d, true))
                },
            };
            // The ends of its bars that turn down stand beside the stirrups of the columns, not in
            // the plane of their legs.
            let middle = plate.top - plate.slabs[0].body.h / 2.0;
            let round = around(&mut yard, &|_| middle);
            mats::lay(&mut yard, &plates, &mat);
            round.into_iter().for_each(|k| yard.space.take(k));
        }
        if let Some((net, level)) = chosen.nets.ground.zip(house.lowest()) {
            let rooms = house.p.arch.spaces.iter().filter(|s| s.level == level.id);
            let rooms: Vec<Poly> = rooms.map(|s| poly(&s.contour)).collect();
            let floor = Floor {
                part: level.id.to_string(),
                net,
                top: level.elevation_mm.0 as f64,
                beams: grade.iter().map(|r| (r.axis, r.half)).collect(),
                posts: stands
                    .iter()
                    .map(|s| [0, 1].map(|k| [-0.5, 0.5].map(|v| s.at[k] + v * s.post.sides[k])))
                    .chain(self.landings.iter().flat_map(posts::Held::on_ground))
                    .collect(),
                rooms: &rooms,
            };
            ground::lay(&mut yard, &floor);
        }
        let round = around(&mut yard, &|s| s.head());
        let guards = parapets::lay(&mut yard, &plates, self.guards);
        round.into_iter().for_each(|k| yard.space.take(k));
        // The stirrups find their places between all of these.
        courses::tie(&mut yard, &beams, &courses);
        flanks::tie(&mut yard, &beams, &courses, self.flanks);
        stands
            .iter()
            .for_each(|s| s.stirrups(&mut yard, &columns, stock));
        pits.iter()
            .for_each(|p| baskets::tie(&mut yard, &plates, p));
        Placed {
            wrong: yard.wrong(),
            yard,
            guards,
        }
    }
}

/// A bar in its own axes, and how these lie in the house.
struct Own {
    line: Vec<P3>,
    at: P3,
    x: P3,
    y: P3,
}

/// Tenths of a millimetre, halves up.
fn tenth(v: f64) -> f64 {
    (v * 10.0 + 0.5 + 1e-4).floor() / 10.0 + 0.0
}

/// Bars whose axes are the same to a millimetre are bent alike.
fn rough(line: &[P3]) -> Vec<[i64; 3]> {
    line.iter()
        .map(|p| p.map(|v| (v + 0.05).round() as i64))
        .collect()
}

/// The same for every bar that is bent alike, wherever it lies: X along its longest part, Y
/// where it is bent to.
fn own_axes(line: &[P3]) -> Own {
    let mut best: Option<(Vec<[i64; 3]>, Own)> = None;
    let back: Vec<P3> = line.iter().rev().copied().collect();
    for line in [line.to_vec(), back] {
        let sides: Vec<f64> = line.windows(2).map(|w| size(minus(w[1], w[0]))).collect();
        let longest = sides.iter().copied().fold(0.0, f64::max);
        for (i, side) in sides.iter().enumerate() {
            if *side < longest - 0.05 {
                continue;
            }
            let x = way(line[i], line[i + 1]);
            // What is bent first after this part, or before it.
            let after = line[i + 1..].windows(2).map(|w| minus(w[1], w[0]));
            let before = line[..=i].windows(2).rev().map(|w| minus(w[0], w[1]));
            let aside = after.chain(before).find_map(|v| {
                let v = minus(v, times(x, dot(v, x)));
                (size(v) > 1.0).then(|| way([0.0; 3], v))
            });
            // A straight one: up, or away from the plan's edge.
            let y = aside.unwrap_or_else(|| {
                let up = if x[2].abs() > 0.5 {
                    [1.0, 0.0, 0.0]
                } else {
                    [0.0, 0.0, 1.0]
                };
                way([0.0; 3], minus(up, times(x, dot(up, x))))
            });
            let z = cross(x, y);
            let local: Vec<P3> = line
                .iter()
                .map(|p| {
                    let v = minus(*p, line[i]);
                    [dot(v, x), dot(v, y), dot(v, z)].map(tenth)
                })
                .collect();
            let key: Vec<[i64; 3]> = local
                .iter()
                .map(|p| p.map(|v| (v * 10.0).round() as i64))
                .collect();
            if best.as_ref().is_none_or(|b| key < b.0) {
                let own = Own {
                    line: local,
                    at: line[i],
                    x,
                    y,
                };
                best = Some((key, own));
            }
        }
    }
    best.map_or(
        Own {
            line: line.to_vec(),
            at: [0.0; 3],
            x: [1.0, 0.0, 0.0],
            y: [0.0, 1.0, 0.0],
        },
        |b| b.1,
    )
}

fn point(p: P3, places: f64) -> Point {
    p.map(|v| Real((v * places).round() / places + 0.0))
}

/// How a bar of so many sides is bent, and what its sides are.
fn shape(lay: &Lay, line: &[P3]) -> (BarShape, Vec<i64>) {
    let d = lay.d as f64;
    let sides: Vec<f64> = line.windows(2).map(|w| size(minus(w[1], w[0]))).collect();
    let ring = matches!(
        lay.role,
        Role::Tie | Role::ColumnTie | Role::BasketRing | Role::FlankRing
    );
    if ring && matches!(line.len(), 7 | 9) {
        let inner = |a: P3, b: P3| (size(minus(b, a)) - d).round() as i64;
        // Its two whole sides are in the middle.
        let k = line.len() / 2;
        let mut two = [inner(line[k - 1], line[k]), inner(line[k], line[k + 1])];
        two.sort_unstable();
        return (BarShape::Ring, two.to_vec());
    }
    let right = line
        .windows(3)
        .all(|w| dot(way(w[0], w[1]), way(w[1], w[2])).abs() < 1e-6);
    let n = sides.len();
    let outer = sides.iter().enumerate().map(|(i, s)| {
        let bends = f64::from(u8::from(i > 0)) + f64::from(u8::from(i + 1 < n));
        (s + if right { bends * d / 2.0 } else { 0.0 }).round() as i64
    });
    let kind = match (n, right) {
        (1, _) => BarShape::Straight,
        (2, true) => BarShape::Leg,
        (3, true) if dot(way(line[0], line[1]), way(line[2], line[3])) < 0.0 => BarShape::TwoLegs,
        _ => BarShape::Bent,
    };
    (kind, outer.collect())
}

/// The lengths of all the bars with how much of that is more at their starts, and how those of
/// each thickness are cut.
struct Lengths {
    of: Vec<(i64, f64)>,
    cut: Vec<((bool, i64), Vec<Pattern>)>,
}

/// By part, which of the parts that are built alike it is: the same number for all of them.
pub type Alike = BTreeMap<String, u64>;

/// The places of straight bars that are the same in parts built alike.
fn places<'y>(yard: &'y Yard, alike: &Alike) -> Vec<Place> {
    let mut had: BTreeMap<(&'y str, Role), u64> = BTreeMap::new();
    let mut known: BTreeMap<(u64, Role, u64), u64> = BTreeMap::new();
    let of = |l: &'y Lay| {
        let n = had.entry((&l.part, l.role)).or_default();
        *n += 1;
        let next = known.len() as u64;
        let part = alike.get(&l.part)?;
        Some(*known.entry((*part, l.role, *n)).or_insert(next))
    };
    yard.lays.iter().map(of).collect()
}

/// Chooses the lengths of the bars that are laid, all of a thickness at once.
fn lengths(yard: &Yard, stock: &[i64], alike: &Alike) -> Lengths {
    let own = &practice().cut;
    let mut groups: BTreeMap<(bool, i64), Vec<usize>> = BTreeMap::new();
    for (i, l) in yard.lays.iter().enumerate() {
        groups.entry((l.ties, l.d)).or_default().push(i);
    }
    let mut out = Lengths {
        of: vec![(0, 0.0); yard.lays.len()],
        cut: Vec::new(),
    };
    let places = places(yard, alike);
    for (key, of) in groups {
        let lays: Vec<&Lay> = of.iter().map(|i| &yard.lays[*i]).collect();
        let places: Vec<Place> = of.iter().map(|i| places[*i]).collect();
        let groups = twins::groups(&lays, &places);
        let items = groups.iter().map(|g| Item {
            n: g.of.iter().map(|(i, _)| lays[*i].places.len() as u32).sum(),
            from: g.lengths[0],
            to: g.lengths[1],
            step: if key.0 { own.fine_mm } else { own.round_mm },
        });
        let items: Vec<Item> = items.collect();
        // What is bent alike at a length has one number.
        let kinds: RefCell<BTreeMap<Vec<[i64; 3]>, u64>> = RefCell::default();
        let known: RefCell<HashMap<(usize, i64), u64>> = RefCell::default();
        let shape = |i: usize, length: i64| -> u64 {
            let lay = lays[groups[i].of[0].0];
            if lay.line.len() == 2 {
                return 0;
            }
            if let Some(k) = known.borrow().get(&(i, length)) {
                return *k;
            }
            let long = length as f64;
            let start = groups[i].starts(&lays, long)[0].1;
            let key = rough(&own_axes(&lay.cut_to(long, start)).line);
            let mut kinds = kinds.borrow_mut();
            let next = kinds.len() as u64 + 1;
            let k = *kinds.entry(key).or_insert(next);
            known.borrow_mut().insert((i, length), k);
            k
        };
        let plan = plan(stock, kg_m(key.1 as f64), &items, shape);
        for (g, l) in groups.iter().zip(&plan.lengths) {
            for (i, start) in g.starts(&lays, *l as f64) {
                out.of[of[i]] = (*l, start);
            }
        }
        out.cut.push((key, plan.patterns));
    }
    out
}

/// The patterns with the numbers of the positions their pieces belong to: `(position, count)`
/// by length.
fn by_positions(
    (ties, d_mm): (bool, i64),
    patterns: Vec<Pattern>,
    mut of: BTreeMap<i64, Vec<(u32, u32)>>,
) -> Vec<Cut> {
    let mut out: Vec<Cut> = Vec::new();
    for p in patterns {
        let mut n = p.n;
        while n > 0 {
            // The pieces of one bar, of the first positions that still need some.
            let mut pieces: Vec<Piece> = Vec::new();
            let mut times = n;
            for (length, count) in &p.pieces {
                let mut left = *count;
                for (pos, need) in of.get(length).into_iter().flatten() {
                    let k = left.min(*need);
                    if k > 0 {
                        pieces.push(Piece { pos: *pos, n: k });
                        times = times.min(need / k);
                        left -= k;
                    }
                }
            }
            for q in &pieces {
                let rows = of.values_mut().flatten().find(|r| r.0 == q.pos);
                if let Some(r) = rows {
                    r.1 -= q.n * times;
                }
            }
            n -= times;
            out.push(Cut {
                d_mm,
                ties,
                stock_mm: p.stock,
                n: times,
                pieces,
                left_mm: p.left(),
            });
        }
    }
    out
}

/// The bars of a house as the file has them, with what they weigh.
pub struct Listed {
    summary: RebarSummary,
    positions: Vec<Position>,
    sets: Vec<BarSet>,
    cuts: Vec<Cut>,
    /// By the parts of the house, kg.
    pub kg: BTreeMap<String, f64>,
    /// By thickness, of the steel of the stirrups or not, m.
    pub metres: BTreeMap<(bool, i64), f64>,
}

impl Listed {
    /// What each part of the house is tied of: its positions with what they are there for, and how
    /// many bars of each.
    pub fn of_parts(&self) -> BTreeMap<&str, Vec<(Role, u32, usize)>> {
        let mut out: BTreeMap<&str, Vec<(Role, u32, usize)>> = BTreeMap::new();
        for s in &self.sets {
            let of = out.entry(s.part()).or_default();
            match of.iter_mut().find(|o| (o.0, o.1) == (s.role, s.pos)) {
                Some(o) => o.2 += s.places_mm.len(),
                None => of.push((s.role, s.pos, s.places_mm.len())),
            }
        }
        out.values_mut().for_each(|v| v.sort_unstable());
        out
    }

    /// The file of the bars of the design whose hash this is.
    pub fn file(self, design: Sha256Hex) -> Rebar {
        Rebar {
            format: REBAR_FORMAT.to_string(),
            version: REBAR_VERSION,
            design,
            summary: self.summary,
            positions: self.positions,
            sets: self.sets,
            cuts: self.cuts,
        }
    }
}

/// The bars with their lengths, by positions, and how they are cut of the bars `stock` of the
/// shops, mm long.
pub fn listed(yard: &Yard, stock: &[i64], alike: &Alike) -> Listed {
    let lengths = lengths(yard, stock, alike);
    let mut positions: Vec<Position> = Vec::new();
    type Key = (bool, i64, i64, Vec<[i64; 3]>);
    let mut keys: BTreeMap<Key, u32> = BTreeMap::new();
    let mut sets = Vec::new();
    let mut count: BTreeMap<(String, Role), u32> = BTreeMap::new();
    let mut bars = 0u64;
    let mut parts: BTreeMap<String, f64> = BTreeMap::new();
    let mut metres: BTreeMap<(bool, i64), f64> = BTreeMap::new();
    // Part by part, the bars of each by what they are there for.
    let mut first: BTreeMap<&str, usize> = BTreeMap::new();
    for (i, lay) in yard.lays.iter().enumerate() {
        first.entry(&lay.part).or_insert(i);
    }
    let mut all: Vec<(&Lay, &(i64, f64))> = yard.lays.iter().zip(&lengths.of).collect();
    all.sort_by_key(|(lay, _)| (first.get(lay.part.as_str()), lay.role));
    for (lay, (long, start)) in all {
        let m = lay.places.len() as f64 * *long as f64 / 1000.0;
        *metres.entry((lay.ties, lay.d)).or_default() += m;
        *parts.entry(lay.part.clone()).or_default() += m * kg_m(lay.d as f64);
        let line = lay.cut_to(*long as f64, *start);
        let own = own_axes(&line);
        let next = positions.len() as u32 + 1;
        let n = lay.places.len() as u32;
        let key = (lay.ties, lay.d, *long, rough(&own.line));
        let pos = *keys.entry(key).or_insert_with(|| {
            let (shape, sides_mm) = shape(lay, &line);
            positions.push(Position {
                pos: next,
                d_mm: lay.d,
                ties: lay.ties,
                shape,
                sides_mm,
                mandrel_mm: (shape != BarShape::Straight)
                    .then(|| Real(tenth(2.0 * lay.r - lay.d as f64))),
                length_mm: *long,
                n: 0,
                kg: Real(0.0),
                axis_mm: own.line.iter().map(|p| point(*p, 10.0)).collect(),
            });
            next
        });
        positions[pos as usize - 1].n += n;
        let had = count.entry((lay.part.clone(), lay.role)).or_default();
        let id = format!("{}.b{}", lay.part, lay.role.first() + *had);
        *had += n;
        bars += u64::from(n);
        sets.push(BarSet {
            id,
            pos,
            role: lay.role,
            at_mm: point(own.at, 10.0),
            x: point(own.x, 1e6),
            y: point(own.y, 1e6),
            along: point(lay.along, 1e6),
            places_mm: lay.places.iter().map(|v| Real(tenth(*v))).collect(),
        });
    }
    let mut kg = 0.0;
    for p in &mut positions {
        let all = kg_m(p.d_mm as f64) * f64::from(p.n) * p.length_mm as f64 / 1000.0;
        p.kg = Real((all * 10.0).round() / 10.0);
        kg += all;
    }
    let mut cuts = Vec::new();
    let mut buy: BTreeMap<(bool, i64, i64), u32> = BTreeMap::new();
    for (key, patterns) in lengths.cut {
        for p in &patterns {
            *buy.entry((key.0, key.1, p.stock)).or_default() += p.n;
        }
        let mut of: BTreeMap<i64, Vec<(u32, u32)>> = BTreeMap::new();
        for p in positions.iter().filter(|p| (p.ties, p.d_mm) == key) {
            of.entry(p.length_mm).or_default().push((p.pos, p.n));
        }
        cuts.extend(by_positions(key, patterns, of));
    }
    let bought = buy
        .iter()
        .map(|((_, d, long), n)| kg_m(*d as f64) * f64::from(*n) * *long as f64 / 1000.0);
    let bought: f64 = bought.sum();
    let buy = buy.into_iter().map(|((ties, d_mm, length_mm), n)| Buy {
        d_mm,
        ties,
        length_mm,
        n,
    });
    Listed {
        summary: RebarSummary {
            positions: positions.len() as u32,
            bars,
            laps: yard.laps,
            kg: Real(kg.round()),
            bought_kg: Real(bought.round()),
            waste_pct: Real((1000.0 * (1.0 - kg / bought.max(1e-9))).round() / 10.0 + 0.0),
            buy: buy.collect(),
        },
        positions,
        sets,
        cuts,
        kg: parts,
        metres,
    }
}
