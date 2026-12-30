// SPDX-License-Identifier: AGPL-3.0-or-later
//! What holds the landing of a stair where no wall does (PR 5.4): a post under each end of its far
//! edge, and the edge between them.
//!
//! No more than a few tonnes press a post, far less than the least one that is poured on the site
//! carries. Its four bars are two: each goes down, turns along its foot and goes up again. So they
//! stand by themselves on the net of the slab under them and need nothing beside the post. A post
//! beside the axis of a grade beam turns that: the beam holds what turns it ([`crate::acts`] has
//! it from the analysis), and the post is strong enough to hold all of it in its stead.
//!
//! The edge is a beam hidden in the landing: what comes to it goes from post to post in a strip as
//! wide as a post and the landing are thick. Its bars lie among those across the landing, at the
//! bottom.
//!
//! The ledge of a grade beam under a post is held to the beam by bars that go round those of the
//! post and into the beam as far as its other side. A slab under a post is not punched by it.

use sikkatu_model::catalog::STAIR_WAIST_MM;
use sikkatu_model::design::LandingBars;
use sikkatu_model::landing::{self, Foot, Post, POST_MM};
use sikkatu_model::rebar::Role;
use sikkatu_model::{Load, LoadWhat, Project, Real, Stair};
use sikkatu_norms::Duration;

use crate::column::{step_under, Judge as Columns};
use crate::house::{Chosen, House, Refused};
use crate::mats::Rib;
use crate::net::{Body, Judge, Net};
use crate::plate::{Take, BOTTOM};
use crate::practice::{area, practice};
use crate::rod::{plus, times, P3};
use crate::section::{materials, Forces, Section};
use crate::shape::{Bar, Shape};
use crate::shear::Web;
use crate::slabs::{Flight, Slabs};
use crate::yard::{stations, Row, Stirrups, Yard};

/// The strip of a landing that goes from post to post.
const STRIP: f64 = (POST_MM + STAIR_WAIST_MM) as f64;
/// The bars of a post go no deeper into what is under it than this.
const DEEP: f64 = 400.0;
/// They turn along the foot: thicker ones have no room for that in a post.
const TURNS: i64 = 16;
/// The bars round a post in a ledge: one over another.
const ROUND: u32 = 3;
/// A post may be so much out of its place, mm.
const OFF: f64 = 20.0;

/// The posts under a landing and its edge with their bars.
#[derive(Clone, Debug)]
pub struct Held<'a> {
    pub stair: &'a Stair,
    pub posts: [Post; 2],
    /// The most that presses one of them, N, and what bends the edge, N·mm.
    pub presses: f64,
    pub bends: f64,
    /// The bars of the posts, and how far apart their stirrups are.
    pub d: i64,
    pub step: i64,
    /// How many of these go along the edge.
    pub edge: u32,
    /// How much of a post or of a slab under it is used, of the edge, and of what holds a ledge.
    pub used: [f64; 3],
}

impl Held<'_> {
    /// The places of its posts that go down through the floor on the ground.
    pub fn on_ground(&self) -> Vec<[[f64; 2]; 2]> {
        let down = self.posts.iter().filter(|q| match &q.on {
            Foot::Grade(..) => true,
            Foot::Plate(id) => id.starts_with("ftg"),
            Foot::Landing(_) => false,
        });
        down.map(|q| {
            let r = &q.rect;
            [[r.x0, r.x1], [r.y0, r.y1]].map(|p| p.map(|v| v as f64))
        })
        .collect()
    }

    /// As the design tells it.
    pub fn told(&self) -> LandingBars {
        let round = |v: f64, by: f64| Real((v * by).round() / by);
        let ledges = self.posts.iter();
        let ledges = ledges.filter(|q| matches!(q.on, Foot::Grade(_, Some(_))));
        let [post, edge, ledge] = self.used.map(|v| round(v, 1000.0));
        LandingBars {
            side_mm: POST_MM,
            kn: round(self.presses / 1e3, 10.0),
            d_mm: self.d,
            step_mm: self.step,
            used: post,
            edge: self.edge,
            edge_knm: round(self.bends / 1e6, 10.0),
            edge_used: edge,
            ledges: ledges.count() as u32,
            ledge_used: ledge,
        }
    }
}

/// What the loads of a stair and of those over it that stand on a post press it with: without
/// factors, what is always there and those who walk there.
fn pressed(p: &Project, s: &Stair, post: &Post) -> [f64; 2] {
    let height = |id| {
        let l = p.levels.iter().find(|l| &l.id == id);
        l.map(|l| l.elevation_mm.0)
    };
    let own = height(&s.from);
    let over = |id: &str| {
        let t = p.arch.stairs.iter().find(|t| t.id.as_str() == id);
        t.is_some_and(|t| height(&t.from) >= own)
    };
    let [x, y] = post.middle();
    let mut out = [0.0; 2];
    for l in p.loads.cases.iter().flat_map(|c| &c.loads) {
        let Load::Point {
            what, from, at, kn, ..
        } = l
        else {
            continue;
        };
        let here = (at.0 .0, at.1 .0) == (x, y) && from.as_deref().is_some_and(over);
        match what {
            LoadWhat::Stair if here => out[0] += kn.0 * 1000.0,
            LoadWhat::People if here => out[1] += kn.0 * 1000.0,
            _ => {}
        }
    }
    out
}

/// The factors of the loads of a stair and of those who walk there, and the part of these that
/// lasts.
fn factors(p: &Project) -> [f64; 3] {
    let of = |what: LoadWhat| {
        let mut cases = p.loads.cases.iter();
        cases.find(|c| c.loads.iter().any(|l| l.what() == what))
    };
    let (own, people) = (of(LoadWhat::Stair), of(LoadWhat::People));
    [
        own.map_or(1.0, |c| c.gamma_f.0),
        people.map_or(1.0, |c| c.gamma_f.0),
        people.map_or(0.0, |c| c.long_share.0),
    ]
}

/// The posts of the landings of the house with their bars; the stairs for which none are enough
/// when there are such.
pub fn held<'a>(
    house: &House<'a>,
    c: &Chosen,
    slabs: &Slabs<'a>,
) -> Result<Vec<Held<'a>>, Refused> {
    let mut out = Vec::new();
    let mut weak = Vec::new();
    for f in &slabs.flights {
        let stair = house.p.arch.stairs.iter().find(|s| &s.id == f.id);
        let Some((stair, posts)) = stair.and_then(|s| Some((s, landing::posts(house.p, s)?)))
        else {
            continue;
        };
        match one(house, c, f, (stair, posts)) {
            Some(h) => out.push(h),
            None => weak.push(f.id.to_string()),
        }
    }
    if weak.is_empty() {
        Ok(out)
    } else {
        Err(Refused::TooWeak(weak))
    }
}

/// How far beside the axis of its beam a post stands, and beside its side.
fn beside(house: &House, post: &Post) -> Option<[f64; 2]> {
    let Foot::Grade(id, _) = &post.on else {
        return None;
    };
    let b = house.beams.iter().find(|b| b.id == id.as_str())?;
    let [x, y] = post.middle();
    let off = (if b.along_x { y } else { x } - b.across) as f64;
    Some([off.abs(), (off.abs() - b.b / 2.0).max(0.0)])
}

fn one<'a>(
    house: &House<'a>,
    c: &Chosen,
    f: &Flight<'a>,
    (stair, posts): (&'a Stair, [Post; 2]),
) -> Option<Held<'a>> {
    let p = house.p;
    let [own, people, lasts] = factors(p);
    let all = [0, 1].map(|i| pressed(p, stair, &posts[i]));
    let design = |[g, q]: [f64; 2]| g * own + q * people;
    let presses = all.map(design).into_iter().fold(0.0, f64::max);
    // The thinnest bars of the house that can turn in it.
    let main = &house.shop.main;
    let d = c
        .set
        .first()
        .copied()
        .filter(|d| *d <= TURNS)
        .or(main.first().copied())?;
    let columns = house.columns(&c.tie);
    let rule = &house.norms.details().held;
    let side = POST_MM as f64;
    let most = (rule.bars * d as f64).min(rule.mm).min(side);
    let step = step_under(&practice().steps_mm, most);

    // A post as a column: what presses it may be a little beside its middle, and all that would
    // turn the beam under it bends it.
    let out = side / 2.0 - columns.edge(d);
    let bars: Vec<Bar> = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]]
        .map(|[x, y]| Bar {
            x: x * out,
            y: y * out,
            area: area(d as f64),
        })
        .to_vec();
    let concrete = f.body.concrete;
    let eb = house.norms.concrete(concrete)?.eb_mpa;
    let mut post_used = 0.0f64;
    for (post, all) in posts.iter().zip(all) {
        let high = post.high();
        let aside = beside(house, post).map_or(0.0, |b| b[0]);
        let off = OFF.max(side / 30.0).max(high / 600.0) + aside;
        // How little the bend of the post itself adds: by its stiffness with cracks.
        let square = side * side;
        let stiff = 0.15 * eb * square * square / 12.0;
        let bends_at = std::f64::consts::PI * std::f64::consts::PI * stiff / (high * high);
        for (duration, n) in [
            (Duration::Full, design(all)),
            (Duration::Long, all[0] * own + all[1] * people * lasts),
        ] {
            let (mix, steel) = materials(house.norms, concrete, &house.rebar, duration, true)?;
            let section = Section::new(Shape::rect(side, side, bars.clone())?, mix, steel);
            let grows = 1.0 / (1.0 - n / bends_at).max(1e-6);
            let on = Forces {
                n,
                mx: n * off * grows,
                my: 0.0,
            };
            post_used = post_used.max(section.used(&on));
        }
    }

    // The edge from the middle of one post to that of the other, all that comes to it evenly.
    let [a, b] = [0, 1].map(|i| posts[i].middle());
    let span = ((a[0] - b[0]).abs() + (a[1] - b[1]).abs()) as f64;
    let long = span + side;
    let sum = |k: usize| all[0][k] + all[1][k];
    let bends = |n: f64| n / long * span * span / 8.0;
    let (g, q) = (sum(0), sum(1));
    let take = Take {
        strength: [
            bends(g * own + q * people) / STRIP,
            bends(g * own + q * people * lasts) / STRIP,
        ],
        by: [0; 2],
        service: [bends(g + q * lasts) / STRIP, bends(g + q) / STRIP],
        plain: bends(g + q) / STRIP,
    };
    let judge = house.plates();
    let body = Body {
        h: STAIR_WAIST_MM as f64,
        ..f.body
    };
    let (edge, edge_used) = (2..=4u32).find_map(|n| {
        let net = Net {
            d,
            step: (STRIP / f64::from(n)).round() as i64,
        };
        let able = judge.able(&body, net, BOTTOM, false)?;
        let [strength, crack] = able.used(&take);
        let shear = sheared(
            &judge,
            &body,
            net,
            (g * own + q * people) / 2.0 * span / long,
        )?;
        let used = strength.max(crack).max(shear);
        (used <= 1.0).then_some((n, used))
    })?;

    post_used = post_used.max(punches(house, &posts, all.map(design), concrete)?);
    let ledge = ledge_used(house, c, (&posts, d), all.map(design))?;
    (post_used <= 1.0 && ledge <= 1.0).then_some(Held {
        stair,
        posts,
        presses,
        bends: bends(g * own + q * people),
        d,
        step,
        edge,
        used: [post_used, edge_used, ledge],
    })
}

/// How much of what the concrete of the edge holds across it at the face of a post is used: it has
/// no stirrups.
fn sheared(judge: &Judge, body: &Body, net: Net, force: f64) -> Option<f64> {
    let sections = judge.norms.sections();
    let (concrete, _) = materials(
        judge.norms,
        body.concrete,
        judge.rebar,
        Duration::Full,
        false,
    )?;
    let web = Web {
        b: STRIP,
        h0: body.h - judge.deep(body, net.d, BOTTOM, false),
        rb: concrete.rb,
        rbt: judge.norms.concrete(body.concrete)?.rbt_mpa,
        along: 0.0,
    };
    Some(force / web.takes(&sections.shear, None))
}

/// How much of what a slab under a post holds is used before the post goes through it: as at an edge
/// of the slab, with two of its sides alone.
fn punches(house: &House, posts: &[Post; 2], presses: [f64; 2], concrete: &str) -> Option<f64> {
    const BARS: f64 = 35.0;
    let s = &house.p.structure;
    let rbt = house.norms.concrete(concrete)?.rbt_mpa;
    let of = |(post, n): (&Post, f64)| {
        let Foot::Plate(id) = &post.on else {
            return 0.0;
        };
        let slab = s.slabs.iter().find(|q| q.id.as_str() == id);
        let plate = s.footings.iter().find(|f| f.id.as_str() == id);
        let thick = slab.map(|q| q.thickness_mm).or_else(|| plate?.thickness_mm);
        let deep = thick.map_or(0.0, |t| t.0 as f64) - BARS;
        n / (rbt * 2.0 * (POST_MM as f64 + deep) * deep).max(1e-6)
    };
    Some(posts.iter().zip(presses).map(of).fold(0.0, f64::max))
}

/// How much of the bars that hold a ledge to its beam is used, of the more loaded one. They are
/// held in the beam as far as its other side; the ledge would turn about the lower edge of its
/// face.
fn ledge_used(
    house: &House,
    c: &Chosen,
    (posts, d): (&[Post; 2], i64),
    presses: [f64; 2],
) -> Option<f64> {
    let mut out = 0.0f64;
    for (post, n) in posts.iter().zip(presses) {
        let Foot::Grade(id, Some(_)) = &post.on else {
            continue;
        };
        let b = house.beams.iter().find(|b| b.id == id.as_str())?;
        let [_, far] = beside(house, post)?;
        let whole = house.beams(&c.tie).whole_length(d as f64, b.concrete);
        let within = b.b - short();
        let rs = house.norms.rebar(&house.rebar)?.rs_mpa;
        let one = 2.0 * area(d as f64) * rs * (within / whole).min(1.0);
        // The highest of them has the longest arm, and is the first to hold.
        let arm = 0.9 * (b.h - levels(b.h)[0]);
        out = out.max(n * (far + OFF) / (one * arm));
    }
    Some(out)
}

/// How far from the other side of a beam the bars round a post in its ledge end at the least: they
/// may be a little longer, so that their lengths come out round.
fn short() -> f64 {
    let own = practice();
    own.spacer_mm.ground + own.spacer_mm.between + 2.0 * own.cut.fine_mm as f64
}

/// How far under the top of a beam the bars round a post in its ledge are.
fn levels(h: f64) -> Vec<f64> {
    const FIRST: f64 = 110.0;
    let step = (h - 2.0 * FIRST) / f64::from(ROUND - 1);
    (0..ROUND).map(|i| FIRST + step * f64::from(i)).collect()
}

/// What is under a post: how thick it is from its top down, and how high over its underside the
/// bars of the post may turn: over its own.
fn under(house: &House, c: &Chosen, slabs: &Slabs, held: &Held, post: &Post) -> [f64; 2] {
    let ribs = practice().spacer_mm.ribs;
    let own = ribs * held.d as f64 / 2.0 + 1.0;
    let nets = slabs.plates.iter().zip(&c.nets.plates);
    match &post.on {
        Foot::Plate(id) => {
            let of = |q: &crate::net::Plate| q.slabs.iter().position(|s| s.id == id);
            let here = nets.filter_map(|(q, n)| Some((&q.slabs[of(q)?].body, n)));
            let here = here.map(|(b, n)| [b.h, b.under + 2.0 * ribs * n.net.d as f64 + own]);
            let cap = || {
                let f = house.p.structure.footings.iter();
                let f = f
                    .filter(|f| f.id.as_str() == id)
                    .find_map(|f| f.thickness_mm);
                let ground = house.norms.details().cover.ground;
                [f.map_or(DEEP, |t| t.0 as f64), 2.0 * ground + own]
            };
            here.into_iter().next().unwrap_or_else(cap)
        }
        Foot::Grade(id, _) => {
            let b = house.beams.iter().find(|b| b.id == id.as_str());
            let ground = practice().spacer_mm.ground + c.tie.d;
            let thick = c.set.last().map_or(0.0, |d| ribs * *d as f64);
            [b.map_or(DEEP, |b| b.h), ground + thick + own]
        }
        Foot::Landing(_) => {
            let along = slabs.flights.iter().zip(&c.nets.flights);
            let d = along.map(|(_, h)| h.along.d).max().unwrap_or(held.d);
            let cover = practice().spacer_mm.frame;
            [STAIR_WAIST_MM as f64, cover + 2.0 * ribs * d as f64 + own]
        }
    }
}

/// The far edge of a landing in the axes of its stair: along it from its lower end, and inwards.
struct Axes {
    from: [f64; 2],
    along: P3,
    inwards: P3,
    long: f64,
}

impl Axes {
    fn of(s: &Stair) -> Option<Axes> {
        use sikkatu_model::StairStart as At;
        let [a, b] = [&s.rect.min, &s.rect.max].map(|q| [q.0 .0 as f64, q.1 .0 as f64]);
        let (x, y) = ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
        let back = |v: P3| times(v, -1.0);
        let (from, along, inwards, k) = match s.start_or_default() {
            At::XMin => ([b[0], a[1]], y, back(x), 1),
            At::XMax => (a, y, x, 1),
            At::YMin => ([a[0], b[1]], x, back(y), 0),
            At::YMax => (a, x, y, 0),
        };
        Some(Axes {
            from,
            along,
            inwards,
            long: b[k] - a[k],
        })
    }

    fn at(&self, u: f64, v: f64, z: f64) -> P3 {
        let from = [self.from[0], self.from[1], z];
        plus(from, plus(times(self.along, u), times(self.inwards, v)))
    }

    /// A place of the house along the edge and inwards.
    fn own(&self, [x, y]: [f64; 2]) -> [f64; 2] {
        let d = [x - self.from[0], y - self.from[1]];
        let on = |v: P3| d[0] * v[0] + d[1] * v[1];
        [on(self.along), on(self.inwards)]
    }
}

/// Lays the bars of the posts and those that hold the ledges; `ribs` are the grade beams.
pub fn lay(
    yard: &mut Yard,
    house: &House,
    c: &Chosen,
    slabs: &Slabs,
    (all, ribs): (&[Held], &[Rib]),
) {
    for h in all {
        let Some(axes) = Axes::of(h.stair) else {
            continue;
        };
        let columns = house.columns(&c.tie);
        for post in &h.posts {
            let foot = under(house, c, slabs, h, post);
            upright(yard, &columns, (h, post), &axes, (foot, ribs));
            if let Foot::Grade(id, Some(_)) = &post.on {
                if let Some(b) = house.beams.iter().find(|b| b.id == id.as_str()) {
                    round(
                        yard,
                        house,
                        c,
                        (h, post),
                        (id.as_str(), b.across as f64, [b.b, b.h]),
                    );
                }
            }
        }
    }
}

/// Lays the bars along the edges of the landings, those across them being in their places.
pub fn edges(yard: &mut Yard, slabs: &Slabs, c: &Chosen, all: &[Held]) {
    for h in all {
        if let Some(axes) = Axes::of(h.stair) {
            along(yard, slabs, c, h, &axes);
        }
    }
}

/// The bars of a post, and the stirrups round them.
fn upright(
    yard: &mut Yard,
    judge: &Columns,
    (h, post): (&Held, &Post),
    axes: &Axes,
    ([thick, low], ribs): ([f64; 2], &[Rib]),
) {
    let own = &practice().bars;
    let side = POST_MM as f64;
    let half = side / 2.0 - judge.edge(h.d);
    let [x, y] = post.middle().map(|v| v as f64);
    let [u, v] = axes.own([x, y]);
    // An end may be a little shorter, so that the lengths come out round.
    let play = 2.0 * practice().cut.fine_mm as f64;
    let bottom = post.z[0] - (thick - low).min(DEEP);
    let top = post.z[1] + STAIR_WAIST_MM as f64 - judge.top(h.d) - 5.0 - play;
    // One at its outer face and one at the inner one; a little nearer to its middle where a bar
    // of what is under it is in the way.
    let line = [
        axes.at(u - half, v - half, top),
        axes.at(u - half, v - half, bottom),
        axes.at(u + half, v - half, bottom),
        axes.at(u + half, v - half, top),
    ];
    let row = Row {
        part: h.stair.id.as_str(),
        role: Role::Post,
        d: h.d,
        r: judge.radius(h.d),
        along: axes.inwards,
        most: 25.0,
        least: 0.0,
        out: [0.0; 2],
        room: [play; 2],
    };
    // In a beam that goes along the edge the stirrups come later: a bar that lay in the line of
    // their sides would leave them no place at all.
    let legs = ribs.iter().filter(|r| {
        let a = &r.axis;
        let [across, on] = if a.along_x { [y, x] } else { [x, y] };
        let beside = a.along_x == (axes.along[0].abs() > 0.5) && (a.from..=a.to).contains(&on);
        beside && (a.at - across).abs() < r.half + side && r.z[0] < bottom && bottom < r.z[1]
    });
    let legs: Vec<u32> = legs
        .flat_map(|r| [-r.leg, r.leg].map(|by| (r.axis, by, r.tie)))
        .map(|(a, by, tie)| {
            let place = if a.along_x {
                [x, a.at + by]
            } else {
                [a.at + by, y]
            };
            let v = axes.own(place)[1];
            let side = [u - half, u + half].map(|u| axes.at(u, v, bottom));
            let body = yard.body(tie as i64, true, &side, 0.0);
            yard.space.put(body)
        })
        .collect();
    let before = yard.lays.len();
    row.lay(yard, &line, &[0.0, 2.0 * half]);
    legs.into_iter().for_each(|b| yard.space.take(b));
    // Where they came to be, from the outer one.
    let found = yard.lays.get(before).map(|l| {
        let to = axes.own([l.line[0][0], l.line[0][1]])[1];
        [to, to + l.places.last().copied().unwrap_or(0.0)]
    });
    let [near, far] = found.unwrap_or([v - half, v + half]);
    let round = side / 2.0 - judge.over - judge.tie.d / 2.0;
    let more = round - half;
    let ring = [round, (far - near) / 2.0 + more];
    let middle = axes.at(u, (near + far) / 2.0, 0.0);
    let back = |v: P3| times(v, -1.0);
    let (p, q) = (axes.along, axes.inwards);
    let stirrups = Stirrups {
        part: h.stair.id.as_str(),
        role: Role::PostTie,
        along: [0.0, 0.0, 1.0],
        far: own.aside_mm,
        gap: h.step as f64,
        r: yard.corner(h.d),
        ways: vec![[p, q], [back(p), back(q)], [p, back(q)], [back(p), q]],
        turns: 4,
        back: false,
    };
    let r = stirrups.r;
    let step = h.step as f64;
    let at = stations(post.z[0], post.z[1], own.first_mm, [step, 0.0, step]);
    yard.stirrups(&stirrups, &at, |yard, z, ways, end| {
        yard.ring([middle[0], middle[1], z], ring, ways, r, end)
    });
}

/// The bars that go round a post in the ledge of its beam and into the beam.
fn round(
    yard: &mut Yard,
    house: &House,
    c: &Chosen,
    (h, post): (&Held, &Post),
    (id, axis, [wide, deep]): (&str, f64, [f64; 2]),
) {
    let own = practice();
    let columns = house.columns(&c.tie);
    let thick = own.spacer_mm.ribs * h.d as f64;
    let along_x = house.beams.iter().any(|b| b.id == id && b.along_x);
    let [x, y] = post.middle().map(|v| v as f64);
    let (u, v) = if along_x { (x, y) } else { (y, x) };
    let out = if v > axis { 1.0 } else { -1.0 };
    // Close round the bars of the post, that lie in its bends, and as far as the bars at the other
    // side of the beam.
    let r = columns.radius(h.d);
    let bend = r - (r - thick) * core::f64::consts::FRAC_1_SQRT_2;
    let half = POST_MM as f64 / 2.0 - columns.edge(h.d) + bend + 1.0;
    let far = v + out * half;
    let near = axis - out * (wide / 2.0 - short());
    let at = |u: f64, v: f64, z: f64| if along_x { [u, v, z] } else { [v, u, z] };
    let level = levels(deep);
    let z = post.z[0] - level[0];
    let line = [
        at(u - half, near, z),
        at(u - half, far, z),
        at(u + half, far, z),
        at(u + half, near, z),
    ];
    let row = Row {
        part: id,
        role: Role::Ledge,
        d: h.d,
        r,
        along: [0.0, 0.0, -1.0],
        most: 60.0,
        least: 0.0,
        out: [30.0, 30.0],
        room: [2.0 * own.cut.fine_mm as f64; 2],
    };
    let places: Vec<f64> = level.iter().map(|l| l - level[0]).collect();
    row.lay(yard, &line, &places);
}

/// The bars along the edge of a landing, over those along its flights and between those across it.
fn along(yard: &mut Yard, slabs: &Slabs, c: &Chosen, h: &Held, axes: &Axes) {
    const LESS: f64 = 15.0;
    let own = practice();
    let ribs = own.spacer_mm.ribs;
    let mut flights = slabs.flights.iter().zip(&c.nets.flights);
    let Some((f, held)) = flights.find(|(f, _)| f.id == &h.stair.id) else {
        return;
    };
    let (cover, main) = (f.body.under, ribs * held.along.d as f64);
    let z = h.posts[0].z[1] + cover + main + ribs * h.d as f64 / 2.0 + 0.5;
    let ends = [cover + LESS, axes.long - cover - LESS];
    let line = ends.map(|u| axes.at(u, 0.0, z));
    let row = Row {
        part: h.stair.id.as_str(),
        role: Role::Edge,
        d: h.d,
        r: 0.0,
        along: axes.inwards,
        most: 2.0 * own.bars.aside_mm,
        least: 0.0,
        out: [0.0; 2],
        room: [LESS; 2],
    };
    let across = across(yard, h.stair.id.as_str(), axes, z);
    let d = across.iter().map(|a| a.1).max().unwrap_or(h.d);
    let gap = yard.rules.gap.bottom.max(h.d.max(d) as f64);
    let from: Vec<f64> = across.iter().map(|a| a.0).collect();
    let beside = gap + (h.d + d) as f64 / 2.0;
    row.among(
        yard,
        &line,
        &between(&from, h.edge as usize, beside, gap + h.d as f64),
    );
}

/// How far from the far edge of a landing the bars across it are that lie at the height `z`, or
/// nearly there, the nearest first, and how thick each is.
fn across(yard: &Yard, stair: &str, axes: &Axes, z: f64) -> Vec<(f64, i64)> {
    let of = |l: &&crate::yard::Lay| l.part == stair && l.role == Role::FlightAcross;
    let mut out = Vec::new();
    for l in yard.lays.iter().filter(of) {
        let on = l.places.iter().map(|p| plus(l.line[0], times(l.along, *p)));
        let on = on.filter(|q| (q[2] - z).abs() < l.d as f64);
        out.extend(on.map(|q| (axes.own([q[0], q[1]])[1], l.d)));
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

/// Where `n` bars go between those at `from`: as many as there is room for between the first two
/// of them, the others between the next two, evenly. `beside` is how far from those they have to
/// be at the least, and `apart` from each other.
fn between(from: &[f64], n: usize, beside: f64, apart: f64) -> Vec<f64> {
    /// They may have to go a little aside.
    const PLAY: f64 = 4.0;
    let mut out = Vec::new();
    for w in from.windows(2) {
        let free = w[1] - w[0] - 2.0 * (beside + PLAY);
        if free < 0.0 || out.len() == n {
            continue;
        }
        let here = ((free / apart) as usize + 1).min(n - out.len());
        let step = (w[1] - w[0]) / (here + 1) as f64;
        out.extend((1..=here).map(|i| w[0] + step * i as f64));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Bars across a landing 180 mm from each other: a bar of 12 mm keeps 25 mm of concrete to
    /// one of 10 mm, 36 mm between their middles, and to another one of 12 mm, 37 mm. Three go
    /// between the first two, 45 mm from each other, and a fourth one in the middle of the next.
    #[test]
    fn bars_along_an_edge_go_between_those_across() {
        let from = [60.0, 240.0, 420.0];
        let of = |n: usize| between(&from, n, 36.0, 37.0);
        assert_eq!(of(2), [120.0, 180.0]);
        assert_eq!(of(3), [105.0, 150.0, 195.0]);
        assert_eq!(of(4), [105.0, 150.0, 195.0, 330.0]);
        // Where those are 100 mm apart one goes between two of them.
        let near = [60.0, 160.0, 260.0, 360.0];
        assert_eq!(between(&near, 3, 36.0, 37.0), [110.0, 210.0, 310.0]);
        assert!(between(&[60.0, 120.0], 2, 36.0, 37.0).is_empty());
    }
}
