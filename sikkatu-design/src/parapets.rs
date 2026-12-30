// SPDX-License-Identifier: AGPL-3.0-or-later
//! The bars of the parapets of terraces on roofs (PR 5.6).
//!
//! A parapet stands on the beam at the edge of its terrace and is of one piece with it: nothing
//! else holds it, so its foot takes all that the wind and those who lean on its top bend it with.
//! The wind is that of the windiest region for every place, or a stronger one the user has named:
//! what keeps the cracks of a thin wall in the sun and the rain narrow is nearly enough for that
//! too, and nobody has to be asked.
//!
//! One net stands in the middle, where it is as good against a wind from either side. Its upright
//! bars go down between the bars of the beam until the concrete holds all they are pulled with;
//! where the beam is too low for that they turn along it. The bars along the parapet lie on their
//! outer side and go round the corners. Beside the openings for the water stand the bars that
//! would have gone through them.
//!
//! A parapet that comes out to the face of a thick wall is thicker than the beam under it is there:
//! what goes past the beam hangs on the rest, and a second net near the outer face keeps it whole.

use sikkatu_model::design::{NetOf, ParapetBars};
use sikkatu_model::rebar::Role;
use sikkatu_model::terrace::{self, drop_mm, parapet_of};
use sikkatu_model::{Project, Real, Wall};

use crate::house::{concrete_of, Chosen, House};
use crate::net::{Body, Judge, Net, Over};
use crate::plate::{Take, BOTTOM};
use crate::practice::{practice, Parapets};
use crate::rod::{radius, P3};
use crate::slabs::Slabs;
use crate::yard::{Row, Yard};

/// The concrete over the bars of what stands in the rain, mm.
const COVER: f64 = 30.0;
/// How much farther from an end than that a bar may be, so that its length comes out round.
const LESS: f64 = 15.0;
/// Between a bar beside an opening and the one that would have gone through that, mm: concrete
/// falls down between bars that stand (SP 63, 10.3.5).
const NEXT: f64 = 50.0;

/// The parapet of a terrace with its bars.
#[derive(Clone, Debug)]
pub struct Guard<'a> {
    pub wall: &'a Wall,
    pub along_x: bool,
    /// From where to where its concrete goes along its axis.
    pub ends: [f64; 2],
    /// Which other one meets it at each of its ends.
    next: [Option<usize>; 2],
    /// Across its axis: the middle of what stands over the beam, how thick that is, and which way
    /// is outside.
    middle: f64,
    over: f64,
    out: f64,
    /// How thick all of it is.
    pub thick: f64,
    /// From the slab to its top.
    pub z: [f64; 2],
    /// Where water goes through it: along it and in height.
    holes: Vec<[[f64; 2]; 2]>,
    /// How low the lowest beam under it is, and its concrete.
    beam: f64,
    body: Body<'a>,
    asks: Take,
    /// Its upright bars, and how far aside of the middle they stand.
    pub net: Net,
    pub aside: f64,
}

/// How far the upright bars go down into the beam, how much farther they may for a round length,
/// and how far they go on along it there.
#[derive(Clone, Copy, Debug)]
struct Down {
    deep: f64,
    more: f64,
    leg: f64,
}

/// From the inside to the middle of the bars `d` thick of the net in the middle of `over` mm of
/// concrete.
fn in_middle<'a>(over: f64, concrete: &'a str, d: i64) -> Body<'a> {
    let deep = over / 2.0 - d as f64 / 2.0;
    Body {
        h: over,
        concrete,
        under: deep,
        over: Over::Concrete(deep),
        least_pct: 0.0,
    }
}

impl Parapets {
    /// The wind on a wall that stands alone, kPa, without factors; `said` is what the user has
    /// named.
    fn wind(&self, said: Option<f64>) -> f64 {
        self.wind_kpa.max(said.unwrap_or(0.0)) * (1.0 + self.gusts) * self.shape
    }

    /// What the foot of a parapet `high` mm over its slab must take, N·mm by the millimetre: the
    /// wind and those who lean on it at once.
    fn asks(&self, high: f64, said: Option<f64>) -> Take {
        // kPa are thousandths of N/mm2, and kN/m are N/mm.
        let wind = self.wind(said) / 1000.0 * high * high / 2.0;
        let people = self.people_kn_m * high * self.second;
        let all = wind + people;
        Take {
            strength: [wind * self.wind_gamma + people * self.people_gamma, 0.0],
            by: [0; 2],
            service: [0.0, all],
            plain: all,
        }
    }
}

/// The two ends of a wall along `k`, the lower first, with its corner points.
fn ends_of(w: &Wall) -> (usize, [[f64; 2]; 2]) {
    let [a, b] = [&w.a, &w.b].map(|q| [q.0 .0 as f64, q.1 .0 as f64]);
    let k = usize::from(a[1] != b[1]);
    (k, if a[k] <= b[k] { [a, b] } else { [b, a] })
}

/// Of a parapet before its bars are chosen.
struct Shell<'a> {
    wall: &'a Wall,
    k: usize,
    points: [[f64; 2]; 2],
    out: f64,
    /// Its inner and its outer face across its axis.
    faces: [f64; 2],
}

/// The parapets of the house that stand on beams, with their bars; one no net is enough for has
/// the strongest there is, and the check of the bars says so.
pub fn held<'a>(house: &House<'a>, c: &Chosen, slabs: &Slabs<'a>) -> Vec<Guard<'a>> {
    let p: &'a Project = house.p;
    let guards = p.arch.walls.iter().filter(|w| parapet_of(p, w).is_some());
    let shells: Vec<Shell<'a>> = guards
        .filter_map(|wall| {
            let ty = p.lib.wall_types.iter().find(|t| t.id == wall.wall_type)?;
            let (k, points) = ends_of(wall);
            // The terrace is on the left of the way from `a` to `b`.
            let on = [wall.b.0 .0 - wall.a.0 .0, wall.b.1 .0 - wall.a.1 .0];
            let way = on[k].signum() as f64;
            let out = if k == 0 { -way } else { way };
            let [inside, outside] = ty.faces();
            let axis = points[0][1 - k];
            Some(Shell {
                wall,
                k,
                points,
                out,
                faces: [axis - out * inside, axis + out * outside],
            })
        })
        .collect();
    let own: Vec<Option<Guard>> = shells
        .iter()
        .map(|s| guard(house, c, slabs, (s, &shells)))
        .collect();
    // Those that meet one without bars end there as at a column.
    let mut at: Vec<Option<usize>> = Vec::new();
    let mut count = 0;
    for g in &own {
        at.push(g.as_ref().map(|_| count));
        count += usize::from(g.is_some());
    }
    let mut out: Vec<Guard> = own.into_iter().flatten().collect();
    for g in &mut out {
        g.next = g.next.map(|n| n.and_then(|i| at[i]));
    }
    out
}

fn guard<'a>(
    house: &House<'a>,
    c: &Chosen,
    slabs: &Slabs<'a>,
    (s, all): (&Shell<'a>, &[Shell<'a>]),
) -> Option<Guard<'a>> {
    let (p, own) = (house.p, &practice().parapet);
    let (w, k) = (s.wall, s.k);
    let space = parapet_of(p, w)?;
    let level = p.levels.iter().find(|l| l.id == w.level)?;
    let floor = level.elevation_mm.0;
    let foot = floor - drop_mm(space, space.open_sky.as_ref()?);
    let z = [foot as f64, (floor + w.height_mm.0) as f64];
    let axis = s.points[0][1 - k];
    let [lo, hi] = [0, 1].map(|e| s.points[e][k]);
    let under = house.beams.iter().filter(|b| {
        let [from, to] = b.ends.map(|v| v as f64);
        let here = b.along_x == (k == 0) && b.across as f64 == axis && b.top == foot;
        here && !b.grade && from < hi && lo < to
    });
    let (beam, half) = under
        .map(|b| (b.h, b.b / 2.0))
        .reduce(|a, b| (a.0.min(b.0), a.1.min(b.1)))?;
    // What stands over the beam, and what goes past it.
    let [inner, outer] = s.faces.map(|v| (v - axis) * s.out);
    let past = outer.min(half);
    let (over, middle) = (past - inner, axis + s.out * (past + inner) / 2.0);
    // At a corner its concrete goes on to the far face of the other one; at the house it begins
    // at the column there, or at the wall.
    let mut next = [None; 2];
    let ends = [0, 1].map(|e| {
        let q = s.points[e];
        let far = if e == 0 { -1.0 } else { 1.0 };
        let meets = |o: &Shell| o.wall.id != w.id && o.wall.level == w.level && o.k != k;
        let other = all.iter().position(|o| meets(o) && o.points.contains(&q));
        next[e] = other;
        match other {
            Some(i) => {
                let [a, b] = all[i].faces;
                far * (a * far).max(b * far)
            }
            None => q[k] - far * from_house(house, q, k, z[0]),
        }
    });
    let ty = p.lib.wall_types.iter().find(|t| t.id == w.wall_type)?;
    let concrete = concrete_of(p, house.norms, &ty.material).ok()?;
    let said = p.design_settings.rafters.as_ref();
    let said = said.and_then(|r| r.wind_kpa).map(|v| v.0);
    let asks = own.asks(z[1] - z[0], said);
    // Of the bars of the floors: no other thickness for this alone.
    let nets = slabs.plates.iter().zip(&c.nets.plates);
    let d = nets.filter(|(q, _)| !q.raft).map(|(_, n)| n.net.d).min()?;
    let judge = house.plates();
    let body = in_middle(over, concrete, d);
    let of = |step: i64| Net { d, step };
    let enough = |step: &&i64| {
        let able = judge.able(&body, of(**step), BOTTOM, true);
        able.is_some_and(|a| a.used(&asks).iter().all(|v| *v <= 1.0))
    };
    let step = own.steps_mm.iter().find(enough).or(own.steps_mm.last())?;
    let net = of(*step);
    let holes = terrace::through(p, w).into_iter().map(|t| {
        let half = t.wide_mm as f64 / 2.0;
        [
            [t.at as f64 - half, t.at as f64 + half],
            t.z.map(|v| (floor + v) as f64),
        ]
    });
    Some(Guard {
        wall: w,
        along_x: k == 0,
        ends,
        next,
        middle,
        over,
        out: s.out,
        thick: outer - inner,
        z,
        holes: holes.collect(),
        beam,
        body,
        asks,
        net,
        aside: 0.0,
    })
}

/// How far from the axis of the house the concrete of a parapet begins that comes to it at `q`:
/// past the column that goes on up there, or past the wall.
fn from_house(house: &House, q: [f64; 2], k: usize, foot: f64) -> f64 {
    const WALL: f64 = 100.0;
    let p = house.p;
    let axis = |id| {
        p.grid
            .iter()
            .find(|g| &g.id == id)
            .map(|g| g.pos_mm.0 as f64)
    };
    let columns = p.structure.columns.iter().zip(house.posts());
    let here = columns.filter(|(c, _)| {
        let at = [axis(&c.node.x), axis(&c.node.y)];
        at == q.map(Some) && c.top_z_mm.0 as f64 > foot + WALL
    });
    here.map(|(_, post)| post.sides[k] / 2.0)
        .fold(WALL, f64::max)
}

impl<'a> Guard<'a> {
    /// How much of the strength of its net is used, and of the moment a crack may open under.
    pub fn used(&self, judge: &Judge) -> [f64; 2] {
        let deep = self.body.under + self.aside.abs();
        let body = Body {
            under: deep,
            over: Over::Concrete(deep),
            ..self.body
        };
        // Pulled on the side it is farther from; its bars are the first ones there.
        let able = judge.able(&body, self.net, BOTTOM, true);
        able.map_or([f64::INFINITY; 2], |a| a.used(&self.asks))
    }

    /// How far its upright bars go down until the concrete holds all they are pulled with.
    fn down(&self, judge: &Judge) -> Down {
        let own = practice();
        let d = self.net.d as f64;
        let r = judge.norms.details();
        let whole = judge.whole_length(d, self.body.concrete);
        let needs = r.anchored(d, whole, self.used(judge)[0].min(1.0));
        // Between the lower bars of the beam, over what holds these.
        const OVER: f64 = 20.0;
        let deep = self.beam - own.spacer_mm.frame - OVER;
        let mut leg = 0.0;
        if needs > deep {
            // The arc is shorter than the two sides it cuts.
            let bend = radius(d, r.mandrel(d, true));
            let cut = (2.0 - std::f64::consts::FRAC_PI_2) * bend;
            leg = (needs - deep + cut).max((own.bars.leg_bars * d).max(bend + 5.0 * d));
        }
        Down {
            deep: needs.min(deep),
            more: (deep - needs).clamp(0.0, own.bars.round_mm / 2.0),
            leg,
        }
    }

    /// The ways its net may stand, the best first: its upright bars straight, as far apart as they
    /// may be and near the middle; and then with their ends turned along the beam.
    fn ways(&self, judge: &Judge) -> Vec<Guard<'a>> {
        const STEP: f64 = 5.0;
        let own = &practice().parapet;
        let far = (0..).map(|i| STEP * f64::from(i));
        let far: Vec<f64> = far.take_while(|v| *v <= own.aside_mm).collect();
        let steps = own.steps_mm.iter().filter(|s| **s <= self.net.step);
        let all = steps.flat_map(|step| {
            let net = Net {
                step: *step,
                ..self.net
            };
            let far = far.iter().flat_map(|v| [*v, -*v]);
            far.map(move |aside| Guard {
                net,
                aside,
                ..self.clone()
            })
        });
        let enough = |g: &Guard| g.aside == 0.0 || g.used(judge).iter().all(|v| *v <= 1.0);
        let (mut out, turned): (Vec<Guard>, Vec<Guard>) =
            all.filter(enough).partition(|g| g.down(judge).leg == 0.0);
        out.extend(turned);
        out
    }

    /// As the design tells it.
    pub fn told(&self, judge: &Judge) -> ParapetBars {
        let round = |v: f64, by: f64| Real((v * by).round() / by);
        let [used, crack] = self.used(judge);
        let down = self.down(judge);
        ParapetBars {
            id: self.wall.id.clone(),
            mark: 0,
            thickness_mm: self.thick.round() as i64,
            high_mm: (self.z[1] - self.z[0]).round() as i64,
            net: NetOf {
                d_mm: self.net.d,
                step_mm: self.net.step,
            },
            along_mm: practice().parapet.along_mm as i64,
            nets: 1 + u32::from(self.twice()),
            into_mm: down.deep.round() as i64,
            leg_mm: down.leg.round() as i64,
            knm_m: round(self.asks.strength[0] / 1e3, 100.0),
            used: round(used, 1000.0),
            crack: round(crack, 1000.0),
            kg: Real(0.0),
        }
    }

    /// How many others meet it, and whether water goes through it.
    pub fn corners(&self) -> (usize, usize) {
        (self.next.iter().flatten().count(), self.holes.len())
    }

    /// Whether it has a second net.
    fn twice(&self) -> bool {
        self.thick > practice().parapet.twice_mm
    }

    /// A place of it: along its axis, across that and in height.
    fn at(&self, u: f64, v: f64, z: f64) -> P3 {
        if self.along_x {
            [u, v, z]
        } else {
            [v, u, z]
        }
    }

    /// The heights of the bars along it, the same in all of the parapets that meet: a bar goes round
    /// a corner beside one of the next wall. The openings in them are between two of these where
    /// they are low enough for that; else they cut some.
    fn levels(&self, holes: &[[f64; 2]], apart: f64) -> Vec<f64> {
        let own = &practice().parapet;
        let (low, high) = (self.z[0] + own.first_mm, self.z[1] - own.top_mm - apart);
        let evenly = |from: f64, to: f64| -> Vec<f64> {
            let n = ((to - from) / own.along_mm - 1e-9).ceil().max(0.0);
            let step = if n > 0.0 { (to - from) / n } else { 0.0 };
            (0..=n as u32).map(|i| from + step * f64::from(i)).collect()
        };
        let clear = self.clear();
        let band = holes.iter().copied();
        let band = band.reduce(|a, b| [a[0].min(b[0]), a[1].max(b[1])]);
        let band = band.map(|[a, b]| [a - clear - apart, b + clear]);
        match band.filter(|[a, b]| b - a <= own.along_mm && *a >= low && *b <= high) {
            None => evenly(low, high),
            Some([a, b]) => {
                let mut out = evenly(low, a);
                out.extend(evenly(b, high));
                out
            }
        }
    }

    /// From an opening to the middle of a bar beside it.
    fn clear(&self) -> f64 {
        COVER + 1.0 + practice().spacer_mm.ribs * self.net.d as f64 / 2.0
    }
}

/// Where a net of a parapet stands: across its axis its upright bars and those along it.
#[derive(Clone, Copy)]
struct Plane {
    up: f64,
    along: f64,
}

/// The two nets of a parapet.
fn planes(g: &Guard) -> [Option<Plane>; 2] {
    let thick = practice().spacer_mm.ribs * g.net.d as f64;
    let up = g.middle + g.out * g.aside;
    let main = Plane {
        up,
        along: up + g.out * (thick + 0.3),
    };
    // The bars along it are the outer ones: they keep the cracks narrow.
    let outer = g.middle + g.out * (g.thick - g.over / 2.0);
    let along = outer - g.out * (COVER + 1.0 + thick / 2.0);
    let more = Plane {
        up: along - g.out * (thick + 0.3),
        along,
    };
    [Some(main), g.twice().then_some(more)]
}

/// Lays the bars of the parapets: each as its net came to stand.
pub fn lay<'a>(yard: &mut Yard, judge: &Judge, all: &[Guard<'a>]) -> Vec<Guard<'a>> {
    let all: Vec<Guard> = all.iter().map(|g| stands(yard, judge, g, all)).collect();
    let nets: Vec<[Option<Plane>; 2]> = all.iter().map(planes).collect();
    for n in [0, 1] {
        for (i, g) in all.iter().enumerate() {
            if let Some(plane) = nets[i][n] {
                let down = (n == 0).then(|| g.down(judge));
                upright(yard, judge, (g, &all), plane, down);
            }
        }
        for (i, g) in all.iter().enumerate() {
            if let Some(plane) = nets[i][n] {
                let other = |k: Option<usize>| k.and_then(|k| Some((&all[k], nets[k][n]?)));
                let holes = openings(&all, g);
                along(yard, judge, g, plane, g.next.map(other), &holes);
            }
        }
    }
    all
}

/// The heights of the openings in the parapets round the same terrace.
fn openings(all: &[Guard], g: &Guard) -> Vec<[f64; 2]> {
    // Those that meet, one after another.
    let mut ring: Vec<&Guard> = vec![g];
    let mut i = 0;
    while i < ring.len() {
        for k in ring[i].next.into_iter().flatten() {
            if !ring.iter().any(|r| r.wall.id == all[k].wall.id) {
                ring.push(&all[k]);
            }
        }
        i += 1;
    }
    ring.iter().flat_map(|r| &r.holes).map(|h| h[1]).collect()
}

/// The line of an upright bar of the net in the middle, from its top down; one that turns `back`
/// along the beam does so over the others.
fn line_of(g: &Guard, plane: Plane, down: Down, back: bool) -> Vec<P3> {
    let top = g.z[1] - practice().parapet.top_mm - 10.0;
    let up = if back { 2.5 * g.net.d as f64 } else { 0.0 };
    let low = g.z[0] - down.deep + up;
    let mut line = vec![g.at(0.0, plane.up, top), g.at(0.0, plane.up, low)];
    if down.leg > 0.0 {
        let leg = if back { -down.leg - up } else { down.leg };
        line.push(g.at(leg, plane.up, low));
    }
    line
}

fn row<'s>(g: &'s Guard, judge: &Judge, role: Role) -> Row<'s> {
    let d = g.net.d;
    let r = radius(d as f64, judge.norms.details().mandrel(d as f64, true));
    let thick = practice().spacer_mm.ribs * d as f64;
    let least = |role| {
        if role == Role::Parapet {
            NEXT + thick
        } else {
            0.0
        }
    };
    let along = match role {
        Role::Parapet => g.at(1.0, 0.0, 0.0),
        _ => [0.0, 0.0, 1.0],
    };
    Row {
        part: g.wall.id.as_str(),
        role,
        d,
        r,
        along,
        most: 30.0,
        least: least(role),
        out: [LESS; 2],
        room: [0.0; 2],
    }
}

/// A parapet with its net where all the upright bars find their places between the bars of the
/// beam, or the most of them.
fn stands<'a>(yard: &Yard, judge: &Judge, g: &Guard<'a>, all: &[Guard]) -> Guard<'a> {
    let mut best: Option<(usize, Guard<'a>)> = None;
    for way in g.ways(judge) {
        let Some(plane) = planes(&way)[0] else {
            continue;
        };
        let row = row(&way, judge, Role::Parapet);
        let line = line_of(&way, plane, way.down(judge), false);
        let at = places(&way, all, judge);
        let left: usize = at.iter().map(|at| row.misses(yard, &line, at)).sum();
        if best.as_ref().is_none_or(|b| left < b.0) {
            best = Some((left, way));
        }
        if left == 0 {
            break;
        }
    }
    best.map_or_else(|| g.clone(), |b| b.1)
}

/// Where the upright bars of a parapet stand along it: from its ends no farther apart than the
/// step, and beside an opening those that it has cut; by its stretches between the openings.
fn places(g: &Guard, all: &[Guard], judge: &Judge) -> Vec<Vec<f64>> {
    let own = practice();
    let d = g.net.d as f64;
    let step = g.net.step as f64;
    let mut ends = [0, 1].map(|e| {
        let inwards = if e == 0 { 1.0 } else { -1.0 };
        let Some(other) = g.next[e].map(|i| &all[i]) else {
            return g.ends[e] + inwards * own.bars.first_mm;
        };
        // The bar in the corner sits in the bends of those that go round it; it is of the parapet
        // along x, and the first one of the other is a step from it.
        let bend = radius(d, judge.norms.details().mandrel(d, true)) - own.spacer_mm.ribs * d;
        let corner = other.middle - other.out * bend;
        if g.along_x {
            corner
        } else {
            corner + inwards * step
        }
    });
    if ends[1] < ends[0] {
        ends = [(ends[0] + ends[1]) / 2.0; 2];
    }
    let beside = COVER + 1.0 + own.spacer_mm.ribs * d / 2.0;
    let mut holes: Vec<[f64; 2]> = g.holes.iter().map(|h| h[0]).collect();
    holes.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let mut out: Vec<Vec<f64>> = Vec::new();
    // From the last opening: what it has cut stands beside it.
    let (mut from, mut cut) = (ends[0], false);
    let next = NEXT + own.spacer_mm.ribs * d;
    let mut put = |a: f64, b: f64, more: [bool; 2]| {
        let n = ((b - a) / step - 1e-9).ceil().max(0.0) as u32;
        let each = if n > 0 { (b - a) / f64::from(n) } else { 0.0 };
        let mut at: Vec<f64> = (0..=n).map(|i| a + each * f64::from(i)).collect();
        if each > 2.0 * next {
            at.extend(more[0].then_some(a + next));
            at.extend(more[1].then_some(b - next));
        }
        at.sort_by(f64::total_cmp);
        out.push(at);
    };
    for h in holes {
        let [low, high] = [h[0] - beside, h[1] + beside];
        if low >= from {
            put(from, low, [cut, true]);
        }
        (from, cut) = (from.max(high), true);
    }
    if from <= ends[1] {
        put(from, ends[1], [cut, false]);
    }
    out
}

/// Lays the upright bars of a net: of the main one, `down` in the beam, or of the one near the
/// outer face.
fn upright(
    yard: &mut Yard,
    judge: &Judge,
    (g, all): (&Guard, &[Guard]),
    plane: Plane,
    down: Option<Down>,
) {
    let all = places(g, all, judge);
    let mut row = row(g, judge, Role::Parapet);
    // None of them comes nearer to an opening.
    let out = |i: usize| [0, all.len() - 1].map(|end| if i == end { LESS } else { 0.0 });
    let Some(down) = down else {
        // It stands on the slab and holds on to the other net with its foot.
        let ribs = practice().spacer_mm.ribs;
        let foot = g.z[0] + COVER + ribs * g.net.d as f64;
        let inner = g.middle - g.out * (g.over / 2.0 - COVER - 5.0);
        let top = g.z[1] - practice().parapet.top_mm - 40.0;
        let [low, end] = [plane.up, inner].map(|v| g.at(0.0, v, foot));
        row.room = [40.0, 0.0];
        for (i, at) in all.iter().enumerate() {
            row.out = out(i);
            row.lay(yard, &[g.at(0.0, plane.up, top), low, end], at);
        }
        return;
    };
    row.room = [10.0, if down.leg > 0.0 { 40.0 } else { down.more }];
    let most = g.ends[1] - down.leg - row.room[1] - COVER - 1.0;
    for (i, at) in all.iter().enumerate() {
        row.out = out(i);
        let turns = |u: &&f64| down.leg == 0.0 || **u < most;
        let (on, back): (Vec<f64>, Vec<f64>) = at.iter().partition(turns);
        for (part, back) in [(on, false), (back, true)] {
            if !part.is_empty() {
                row.lay(yard, &line_of(g, plane, down, back), &part);
            }
        }
    }
}

/// Lays the bars along a parapet: from one end to the other, those of one along x round its
/// corners.
fn along(
    yard: &mut Yard,
    judge: &Judge,
    g: &Guard,
    plane: Plane,
    next: [Option<(&Guard, Plane)>; 2],
    holes: &[[f64; 2]],
) {
    let own = practice();
    let d = g.net.d as f64;
    let whole = judge.whole_length(d, g.body.concrete);
    let lap = judge.norms.details().lapped(d, whole, false);
    // Those of the two ways lie one on the other in the corners.
    let apart = own.spacer_mm.ribs * d + 0.3;
    let up = if g.along_x { 0.0 } else { apart };
    let edge = COVER + 1.0;
    let ends = [0, 1].map(|e| {
        let inwards = if e == 0 { 1.0 } else { -1.0 };
        match next[e] {
            // Round the corner and on beside the bars of the next one.
            Some((other, plane)) if g.along_x => {
                let from = plane.along;
                let middle = (other.ends[0] + other.ends[1]) / 2.0;
                let to = if middle > g.middle { lap } else { -lap };
                (from, Some(to))
            }
            _ => (g.ends[e] + inwards * (edge + LESS), None),
        }
    });
    let mut first = vec![g.at(ends[0].0, plane.along, 0.0)];
    if let (u, Some(to)) = ends[0] {
        first.insert(0, g.at(u, plane.along + to, 0.0));
    }
    let mut last = vec![g.at(ends[1].0, plane.along, 0.0)];
    if let (u, Some(to)) = ends[1] {
        last.push(g.at(u, plane.along + to, 0.0));
    }
    let room = ends.map(|e| if e.1.is_some() { 40.0 } else { LESS });
    let mut row = row(g, judge, Role::ParapetAlong);
    row.most = 10.0;
    // Those at a height that the same openings cut are alike.
    let clear = g.clear();
    let mut alike: Vec<(Vec<[f64; 2]>, Vec<f64>)> = Vec::new();
    for z in g.levels(holes, apart).iter().map(|z| z + up) {
        let own = g.holes.iter();
        let cut = own.filter(|[_, [a, b]]| a - clear < z - 0.5 && z + 0.5 < b + clear);
        let mut cut: Vec<[f64; 2]> = cut.map(|h| h[0]).collect();
        cut.sort_by(|a, b| a[0].total_cmp(&b[0]));
        match alike.iter_mut().find(|a| a.0 == cut) {
            Some(had) => had.1.push(z),
            None => alike.push((cut, vec![z])),
        }
    }
    for (cut, at) in &alike {
        let mut line = first.clone();
        let mut from = room[0];
        for [low, high] in cut {
            line.push(g.at(low - edge - LESS, plane.along, 0.0));
            row.room = [from, LESS];
            row.lay(yard, &line, at);
            line = vec![g.at(high + edge + LESS, plane.along, 0.0)];
            from = LESS;
        }
        line.extend(last.iter().copied());
        row.room = [from, room[1]];
        row.lay(yard, &line, at);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sikkatu_norms::package;

    fn wall() -> Wall {
        let text = r#"{"id": "wal-1", "level": "lvl-2", "a": [4000, 0], "b": [0, 0],
            "type": "wtp-1", "height_mm": 1220, "external": true, "load_bearing": false}"#;
        serde_json::from_str(text).unwrap()
    }

    /// A parapet of 120 mm, 1500 over its slab, along x between two columns.
    fn guard(wall: &Wall, holes: Vec<[[f64; 2]; 2]>) -> Guard<'_> {
        Guard {
            wall,
            along_x: true,
            ends: [150.0, 3850.0],
            next: [None; 2],
            middle: 40.0,
            over: 120.0,
            out: 1.0,
            thick: 120.0,
            z: [2880.0, 4380.0],
            holes,
            beam: 400.0,
            body: in_middle(120.0, "B25", 10),
            asks: practice().parapet.asks(1500.0, None),
            net: Net { d: 10, step: 200 },
            aside: 0.0,
        }
    }

    /// The wind of 0.85 kPa with gusts of 76 % on a wall that stands alone, 2.1, and half a
    /// kilonewton by the metre at its top, on a parapet of 1500 mm: 3.1416 kPa bend its foot with
    /// 3534.3 N, people with 0.9·750 = 675. A stronger wind counts, a weaker one the user has named
    /// does not.
    #[test]
    fn what_bends_the_foot_of_a_parapet() {
        let own = &practice().parapet;
        let t = own.asks(1500.0, None);
        assert!((t.service[1] - 4209.3).abs() < 0.1, "{t:?}");
        assert!((t.strength[0] - (1.4 * 3534.3 + 1.2 * 675.0)).abs() < 0.1);
        assert_eq!(own.asks(1500.0, Some(0.38)), t);
        let more = own.asks(1500.0, Some(1.7));
        assert!((more.service[1] - (2.0 * 3534.3 + 675.0)).abs() < 0.1);
    }

    /// Ten bars of 10 mm in two metres in the middle of 120 mm of B25 take 7.5 kN·m by the metre by
    /// hand: 392.7·350 N over 60 − 137.4/14.5/2 mm. Nearer to a face they take less, and go down
    /// into the beam farther for it; in a low beam they turn along it.
    #[test]
    fn a_net_in_the_middle() {
        let norms = package("sp-ru").unwrap();
        let shop = crate::practice::Shop::of(None, norms, "A400", "A400").unwrap();
        let judge = Judge {
            norms,
            rebar: "A400",
            shop: &shop,
        };
        let w = wall();
        let g = guard(&w, Vec::new());
        let [used, crack] = g.used(&judge);
        let rs = norms.rebar("A400").unwrap().rs_mpa;
        let pull = rs * 392.7;
        let hand = pull * (60.0 - pull / 14.5 / 2000.0) / 1000.0;
        let asks = g.asks.strength[0];
        assert!((asks / used - hand).abs() < 0.03 * hand, "{used} {hand}");
        assert!(crack < 1.0);
        let down = g.down(&judge);
        let whole = judge.whole_length(10.0, "B25");
        assert!((down.deep - (whole * used).max(200.0)).abs() < 1.0 && down.leg == 0.0);
        let aside = Guard {
            aside: -10.0,
            ..g.clone()
        };
        assert!(aside.used(&judge)[0] > 1.15 * used);
        assert!(aside.down(&judge).deep > down.deep);
        let low = Guard {
            beam: 250.0,
            ..g.clone()
        };
        let down = low.down(&judge);
        assert!(down.deep == 205.0 && down.leg >= 100.0, "{down:?}");
        // The first way is the middle with bars as far apart as they may be; those that turn along
        // the beam come after all the straight ones.
        let ways = g.ways(&judge);
        assert_eq!((ways[0].aside, ways[0].net.step), (0.0, 200));
        let ways = low.ways(&judge);
        let turned: Vec<bool> = ways.iter().map(|g| g.down(&judge).leg > 0.0).collect();
        assert!(turned.windows(2).all(|w| w[0] <= w[1]) && turned.contains(&true));
    }

    /// The bars along a parapet are no farther apart than 200 mm from its foot to its top; an
    /// overflow is between two of them, and where a spout and an overflow take more room than that
    /// they are at the same heights as without them.
    #[test]
    fn the_heights_of_the_bars_along_a_parapet() {
        let w = wall();
        let g = guard(&w, Vec::new());
        let plain = g.levels(&[], 11.1);
        assert_eq!((plain[0], plain.len()), (2930.0, 8));
        assert!((plain[7] - (4380.0 - 45.0 - 11.1)).abs() < 0.01);
        let even = |z: &[f64]| z.windows(2).all(|w| w[1] - w[0] <= 200.001);
        assert!(even(&plain));
        let over = g.levels(&[[3085.0, 3185.0]], 11.1);
        assert!(even(&over), "{over:?}");
        let clear = g.clear();
        for z in &over {
            assert!(*z + 11.1 <= 3085.0 - clear + 0.01 || 3185.0 + clear - 0.01 <= *z);
        }
        assert_eq!(g.levels(&[[2920.0, 3020.0], [2980.0, 3080.0]], 11.1), plain);
    }

    /// An overflow of 250 mm: a bar stands 36.4 mm from each side of it and one more with 50 mm of
    /// concrete between them, 60.8 mm farther (10.8 mm is a bar with its ribs); none is between.
    #[test]
    fn upright_bars_stand_beside_an_opening() {
        let norms = package("sp-ru").unwrap();
        let shop = crate::practice::Shop::of(None, norms, "A400", "A400").unwrap();
        let judge = Judge {
            norms,
            rebar: "A400",
            shop: &shop,
        };
        let w = wall();
        let g = guard(&w, vec![[[1875.0, 2125.0], [3085.0, 3185.0]]]);
        let all = [g.clone()];
        let at = places(&g, &all, &judge);
        assert_eq!(at.len(), 2);
        let near = |v: f64, w: f64| (v - w).abs() < 0.01;
        let (a, b) = (&at[0], &at[1]);
        assert!(near(a[0], 200.0) && near(a[a.len() - 1], 1875.0 - 36.4));
        assert!(near(a[a.len() - 2], 1875.0 - 97.2), "{a:?}");
        assert!(near(b[0], 2125.0 + 36.4) && near(b[1], 2125.0 + 97.2));
        assert!(near(b[b.len() - 1], 3800.0));
        // As many as without it.
        let plain = places(&guard(&w, Vec::new()), &all, &judge);
        assert!(a.len() + b.len() >= plain[0].len());
        let far = at.iter().flat_map(|at| at.windows(2).map(|w| w[1] - w[0]));
        assert!(far.fold(0.0, f64::max) <= 200.001);
    }
}
