// SPDX-License-Identifier: AGPL-3.0-or-later
//! The frame of a roof as bodies in space, for the check `rafters` (PR 5.7): what is told of
//! its members and its joints has to be possible to build.
//!
//! * No two members share room, nor do two parts of a joint, or a part and a member.
//! * A bolt goes through what it joins with room for its head and its nut, and keeps its
//!   distances (SP 64.13330.2017, 8.20): in wood seven diameters along the grain from an end
//!   and from the next bolt, three and a half across it, three from an edge.
//! * A nail or a screw ends in the wood, not beside it and not beyond it.
//! * A stud stands in the concrete, goes through what it holds down, and nothing stands on it.
//! * A steel plate is welded to another one along the whole of an edge; that on the concrete
//!   lies on it with all of its corners.
//! * No member runs into the concrete under the roof.

use sikkatu_model::rafters::{
    bodies, Detail, Fix, JointKind, Member, Part, PartKind, Pin, PinKind, RafterKind, RoofFrame,
    SetKind, Thing, Way, What,
};
use sikkatu_model::solid::{add, cross, dot, length, scale, sub, unit, Solid, P3};

/// Two bodies share room where so much of one is inside the other, mm: the places of both are
/// told by whole millimetres.
const DEEP_MM: f64 = 2.0;
/// How much nearer than the code asks a bolt may be by the same reason, mm.
const OFF_MM: f64 = 3.0;
/// So much of a weld at each end of an edge is not looked for, mm.
const ENDS_MM: f64 = 10.0;

/// What cannot be built.
#[derive(Clone, Debug, PartialEq)]
pub struct Wrong {
    pub what: Kind,
    /// The joint, or nothing where it is of the frame as a whole.
    pub joint: Option<(JointKind, Option<PartKind>)>,
    /// The marks of the members, or what the parts of a joint are.
    pub of: Vec<String>,
    /// How far a bolt is from an edge, an end or another bolt, and how far it has to be, mm.
    pub far: Option<[f64; 2]>,
    /// Where: in the house, or in the axes of the joint.
    pub at: P3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// Two at one place.
    Clash,
    /// A bolt too near to an edge, an end or another bolt.
    Near,
    /// A bolt, a nail or a stud that holds nothing.
    Loose,
    /// A member on a stud.
    OnStud,
    /// Two studs in the concrete too near to each other: those of two shoes at one place.
    Studs,
    /// A steel plate that goes beyond what it is welded to, or beyond the concrete under it.
    Beyond,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Of {
    Wood,
    Steel,
    Concrete,
}

struct Body {
    solid: Solid,
    lo: P3,
    hi: P3,
    of: Of,
    /// Bodies with one number are one thing: the boards of a member.
    one: usize,
    /// One of the two pieces of a member that is spliced, told without its cuts.
    piece: bool,
    /// A short rafter: where it ends at a cover on its hip the heads of the bolts of that are let
    /// into its end.
    jack: bool,
    name: String,
    /// The way of its grain.
    grain: P3,
    /// The lines it is held against others by.
    lines: Vec<[P3; 2]>,
}

/// The middle lines of a body along three of its edges.
fn middles(s: &Solid) -> Vec<[P3; 2]> {
    let points: Vec<P3> = s.faces.iter().flatten().copied().collect();
    let n = points.len().max(1) as f64;
    let mid = scale(points.iter().fold([0.0; 3], |a, p| add(a, *p)), 1.0 / n);
    let mut ways: Vec<P3> = Vec::new();
    for [a, b] in &s.edges {
        let way = unit(sub(*b, *a));
        let other = |w: &P3| length(cross(*w, way)) > 0.2;
        if ways.len() < 3 && ways.iter().all(other) {
            ways.push(way);
        }
    }
    let mut out = Vec::new();
    for way in ways {
        const FAR_MM: f64 = 1e5;
        let (a, b) = (add(mid, scale(way, -FAR_MM)), add(mid, scale(way, FAR_MM)));
        let at = |t: f64| add(a, scale(sub(b, a), t));
        for two in s.crossed(a, b).windows(2) {
            if s.holds(at((two[0] + two[1]) / 2.0)) {
                out.push([at(two[0]), at(two[1])]);
            }
        }
    }
    out
}

impl Body {
    fn new(solid: Solid, of: Of, one: usize, name: String, grain: P3) -> Body {
        let (lo, hi) = solid.reach();
        let mut lines = solid.edges.clone();
        lines.extend(middles(&solid));
        Body {
            solid,
            lo,
            hi,
            of,
            one,
            piece: false,
            jack: false,
            name,
            grain,
            lines,
        }
    }

    fn near(&self, o: &Body) -> bool {
        (0..3).all(|k| self.hi[k].min(o.hi[k]) - self.lo[k].max(o.lo[k]) > DEEP_MM)
    }

    /// Where a line of the other one goes through this one.
    fn pierced(&self, o: &Body) -> Option<P3> {
        o.lines.iter().find_map(|[a, b]| {
            let long = length(sub(*b, *a));
            let mut at = vec![0.0];
            at.extend(self.solid.crossed(*a, *b));
            at.push(1.0);
            at.windows(2).find_map(|w| {
                let mid = add(*a, scale(sub(*b, *a), (w[0] + w[1]) / 2.0));
                let deep = (w[1] - w[0]) * long > 2.0 * DEEP_MM;
                (deep && self.solid.holds_well(mid, DEEP_MM)).then_some(mid)
            })
        })
    }

    /// Where the two share room.
    fn clashes(&self, o: &Body) -> Option<P3> {
        self.near(o)
            .then(|| self.pierced(o).or_else(|| o.pierced(self)))
            .flatten()
    }

    /// The parts of the way from `a` to `b` inside it, by the points in the middle of each.
    fn on_way(&self, a: P3, b: P3) -> Vec<P3> {
        let at = |t: f64| add(a, scale(sub(b, a), t));
        let mut all = vec![0.0];
        all.extend(self.solid.crossed(a, b));
        all.push(1.0);
        // It goes into it by a millimetre at the least.
        let least = 1.0 / length(sub(b, a)).max(1.0);
        let mids = all.windows(2).filter(|w| w[1] - w[0] > least);
        let mids = mids.map(|w| at((w[0] + w[1]) / 2.0));
        mids.filter(|p| self.solid.holds(*p)).collect()
    }

    /// How far the point `p` is from the nearest edge of the section across `way`, and along
    /// the grain from the nearer end of that.
    fn margins(&self, p: P3, way: P3) -> [f64; 2] {
        let across = unit(cross(way, self.grain));
        let mut out = [f64::MAX; 2];
        for [a, b] in self.solid.sliced(p, way) {
            let d = sub(b, a);
            let l = dot(d, d).max(1e-12);
            let t = (dot(sub(p, a), d) / l).clamp(0.0, 1.0);
            out[0] = out[0].min(length(sub(add(a, scale(d, t)), p)));
            // Where it crosses the line of the grain through the point: an end, if it does so
            // rather across the grain than along it.
            let (s, e) = (dot(sub(a, p), across), dot(sub(b, p), across));
            let end = dot(unit(d), self.grain).abs() < 0.7;
            if end && (s > 0.0) != (e > 0.0) {
                let q = add(a, scale(d, s / (s - e)));
                out[1] = out[1].min(dot(sub(q, p), self.grain).abs());
            }
        }
        out
    }
}

/// The bodies of a member, by `place` in the axes they are looked at in.
fn of_member(m: &Member, part: &Part, one: usize, place: &dyn Fn(P3) -> P3) -> Vec<Body> {
    let w = Way::of(m);
    let (a, b) = if w.long > 0.0 {
        (w.a, w.at(w.long, 0.0, w.long * w.tan))
    } else {
        (w.a, w.at(0.0, 0.0, 1_000.0))
    };
    let grain = unit(sub(place(b), place(a)));
    let of = if part.made.t_mm.is_some() {
        Of::Steel
    } else {
        Of::Wood
    };
    let all = bodies(m, &part.made).into_iter();
    all.map(|s| Body {
        jack: part.kind == PartKind::Jack,
        ..Body::new(s.moved(place), of, one, m.mark.clone(), grain)
    })
    .collect()
}

fn part_of<'a>(f: &'a RoofFrame, m: &Member) -> Option<&'a Part> {
    f.parts.iter().find(|p| p.mark == m.mark)
}

/// Two studs much nearer to each other than five of their diameters: what one of them pulls out of
/// the concrete the other one needs, and there is no room for two nuts and a wrench.
fn studs_apart(f: &RoofFrame, out: &mut Vec<Wrong>) {
    const APART: f64 = 4.7;
    let studs: Vec<_> = f.sets.iter().filter(|s| s.kind == SetKind::Stud).collect();
    for (i, u) in studs.iter().enumerate() {
        for v in &studs[i + 1..] {
            let (a, b) = (u.at.map(|v| v as f64), v.at.map(|v| v as f64));
            let far = length([a[0] - b[0], a[1] - b[1], 0.0]);
            let least = APART * u.size_mm.max(v.size_mm);
            if far < least - 1.0 {
                out.push(Wrong {
                    what: Kind::Studs,
                    joint: None,
                    of: Vec::new(),
                    far: Some([far, least]),
                    at: a,
                });
            }
        }
    }
}

/// How far from the middle of a post the member it bears has to go on, where that ends there:
/// seven diameters beyond the bolts of the cap.
fn beyond_posts(f: &RoofFrame, out: &mut Vec<Wrong>) {
    let kind = |m: &Member| part_of(f, m).map(|p| p.kind);
    for (joint, of) in f.joints.iter().filter_map(|j| Some((j, j.of?))) {
        let cap = joint.held.iter().find_map(|x| match x {
            Fix::Cap { d_mm, .. } => Some(*d_mm),
            _ => None,
        });
        let (Some(d), JointKind::PostTop) = (cap, joint.kind) else {
            continue;
        };
        let borne: Vec<&Member> = f.members.iter().filter(|m| kind(m) == Some(of)).collect();
        for p in f.members.iter().filter(|m| kind(m) == Some(PartKind::Post)) {
            for m in &borne {
                let w = Way::of(m);
                let v = [p.a[0] as f64 - w.a[0], p.a[1] as f64 - w.a[1]];
                let (s, off) = (
                    v[0] * w.along[0] + v[1] * w.along[1],
                    v[1] * w.along[0] - v[0] * w.along[1],
                );
                // Its two pieces may meet over a post.
                let ends = |q: [i64; 3]| {
                    let same = |o: &&&Member| !std::ptr::eq(**o, *m) && (o.a == q || o.b == q);
                    !borne.iter().any(|o| same(&o))
                };
                if off.abs() > 2.0 || s < 0.0 || s > w.long {
                    continue;
                }
                let want = 10.0 * d;
                for (far, q) in [(s, m.a), (w.long - s, m.b)] {
                    if ends(q) && far < want - OFF_MM {
                        out.push(Wrong {
                            what: Kind::Near,
                            joint: Some((joint.kind, joint.of)),
                            of: vec![m.mark.clone()],
                            far: Some([far, want]),
                            at: p.a.map(|v| v as f64),
                        });
                    }
                }
            }
        }
    }
}

/// How far a point is from the way from `a` to `b`.
fn off(p: P3, a: P3, b: P3) -> f64 {
    let d = sub(b, a);
    let t = (dot(sub(p, a), d) / dot(d, d).max(1e-9)).clamp(0.0, 1.0);
    length(sub(add(a, scale(d, t)), p))
}

/// The parts of a joint with the members that meet there and all others that come as near, in
/// its own axes.
fn of_joint(f: &RoofFrame, d: &Detail) -> Vec<Body> {
    // How far its parts go from its point, and how far from its line the corners of a member are.
    const HIGH_MM: f64 = 700.0;
    let own = d.things.iter().filter(|t| t.what != What::Concrete);
    let far = own
        .flat_map(|t| &t.face)
        .map(|p| length(*p))
        .fold(300.0, f64::max);
    let place = |p: P3| d.local(p);
    // The two pieces of a timber member are parts of its splice: it is not there as a whole.
    let cut = |m: &Member, part: &Part| {
        let whole = d
            .things
            .iter()
            .any(|t| t.what == What::Board && t.t_mm.is_none());
        let [a, b] = [m.a, m.b].map(|p| place(p.map(|v| v as f64)));
        whole && d.made.as_ref() == Some(&part.made) && off([0.0; 3], a, b) < 3.0
    };
    let mut out = Vec::new();
    for (n, m) in f.members.iter().enumerate() {
        let [a, b] = [m.a, m.b].map(|p| place(p.map(|v| v as f64)));
        if !d.members.contains(&n) && off([0.0; 3], a, b) > far + HIGH_MM {
            continue;
        }
        if let Some(part) = part_of(f, m).filter(|part| !cut(m, part)) {
            out.extend(of_member(m, part, n, &place));
        }
    }
    let from = f.members.len();
    for (n, t) in d.things.iter().enumerate() {
        let wood = matches!(
            t.what,
            What::Board | What::Lookout | What::Barge | What::Batten
        );
        let of = match (t.what, f.material) {
            (What::Concrete, _) => Of::Concrete,
            (_, RafterKind::Timber) if wood => Of::Wood,
            _ => Of::Steel,
        };
        // Its grain goes the longer way.
        let mut ways: Vec<P3> = (0..t.face.len())
            .map(|i| sub(t.face[(i + 1) % t.face.len()], t.face[i]))
            .collect();
        ways.push(t.by);
        let grain = ways
            .into_iter()
            .max_by(|a, b| length(*a).total_cmp(&length(*b)));
        let grain = unit(grain.unwrap_or([1.0, 0.0, 0.0]));
        let mut body = Body::new(t.body(), of, from + n, format!("{:?}", t.what), grain);
        body.piece = t.what == What::Board && t.t_mm.is_none();
        out.push(body);
    }
    out
}

/// What one joint has wrong.
fn joint(f: &RoofFrame, d: &Detail, out: &mut Vec<Wrong>) {
    let all = of_joint(f, d);
    let mut wrong = |what: Kind, of: Vec<String>, far: Option<[f64; 2]>, at: P3| {
        out.push(Wrong {
            what,
            joint: Some((d.kind, d.of)),
            of,
            far,
            at,
        });
    };
    let cast = format!("{:?}", What::Cast);
    let members = f.members.len();
    for (i, a) in all.iter().enumerate() {
        for b in &all[i + 1..] {
            let own = a.one == b.one || b.one < members;
            let set = a.name == cast || b.name == cast;
            // A piece told without its cuts would touch what it rests on.
            let cut = a.one < members && b.piece;
            if own || set || cut {
                continue;
            }
            if let Some(at) = a.clashes(b) {
                wrong(Kind::Clash, vec![a.name.clone(), b.name.clone()], None, at);
            }
        }
    }
    let bolts: Vec<&Pin> = d.pins.iter().filter(|p| p.what == PinKind::Bolt).collect();
    for (i, p) in bolts.iter().enumerate() {
        let way = unit(sub(p.b, p.a));
        let mut held: Vec<usize> = Vec::new();
        for b in &all {
            for mid in b.on_way(p.a, p.b) {
                held.push(b.one);
                let [edge, end] = b.margins(mid, way);
                let want = match b.of {
                    Of::Wood => [3.0 * p.d_mm, 7.0 * p.d_mm],
                    _ => [1.5 * p.d_mm, 0.0],
                };
                for (got, want) in [(edge, want[0]), (end, want[1])] {
                    if got < want - OFF_MM {
                        wrong(Kind::Near, vec![b.name.clone()], Some([got, want]), mid);
                    }
                }
                if b.of != Of::Wood {
                    continue;
                }
                // The others through the same piece.
                for q in &bolts[i + 1..] {
                    if dot(unit(sub(q.b, q.a)), way).abs() < 0.99 || b.on_way(q.a, q.b).is_empty() {
                        continue;
                    }
                    let apart = sub(q.a, p.a);
                    let along = dot(apart, b.grain).abs();
                    let across = dot(apart, unit(cross(way, b.grain))).abs();
                    let want = [7.0 * p.d_mm, 3.5 * p.d_mm];
                    if along < want[0] - OFF_MM && across < want[1] - OFF_MM {
                        let far = Some([along.max(across), want[1]]);
                        wrong(Kind::Near, vec![b.name.clone()], far, mid);
                    }
                }
            }
        }
        held.sort_unstable();
        held.dedup();
        // Its head and its nut lie on what it joins.
        let ends = [
            add(p.a, scale(way, -0.6 * p.d_mm)),
            add(p.b, scale(way, 0.8 * p.d_mm)),
        ];
        let covers = matches!(d.kind, JointKind::Break | JointKind::Splice);
        let on_leg = matches!(d.of, Some(PartKind::Hip | PartKind::Valley));
        let let_in = |b: &Body| b.jack && covers && on_leg;
        let free = |q: &P3| !all.iter().any(|b| !let_in(b) && b.solid.holds(*q));
        if held.len() < 2 || !ends.iter().all(free) {
            wrong(Kind::Loose, vec!["Bolt".into()], None, p.a);
        }
    }
    for p in &d.pins {
        let way = unit(sub(p.b, p.a));
        // With `r` mm around it every way, in whatever pieces.
        let holds = |of: Of, q: P3, r: f64| {
            let own: Vec<&Body> = all.iter().filter(|b| b.of == of).collect();
            (0..8).all(|i: usize| {
                let c = [0, 1, 2].map(|k| q[k] + if i >> k & 1 == 0 { r } else { -r });
                own.iter().any(|b| b.solid.holds(c))
            })
        };
        let fine = match p.what {
            PinKind::Nail | PinKind::Screw => {
                let half = scale(add(p.a, p.b), 0.5);
                holds(Of::Wood, p.b, 2.0) && holds(Of::Wood, add(half, scale(way, 5.0)), 1.0)
            }
            PinKind::Stud => {
                let foot = add(p.b, [0.0, 0.0, 30.0]);
                let through = [0.0, 0.0, 4.0 - p.b[2]];
                let through = add(p.b, through);
                let borne = |b: &Body| b.of != Of::Concrete && b.solid.holds(through);
                let over = [p.a[0], p.a[1], p.a[2] - 6.0];
                let free = !all.iter().any(|b| b.solid.holds(over));
                holds(Of::Concrete, foot, 30.0) && all.iter().any(borne) && free
            }
            PinKind::Bolt | PinKind::Bar => true,
        };
        if !fine {
            wrong(Kind::Loose, vec![format!("{:?}", p.what)], None, p.b);
        }
    }
    let concrete = || all.iter().filter(|b| b.of == Of::Concrete);
    for (n, t) in d.things.iter().enumerate() {
        let Some(own) = all.iter().find(|b| b.one == members + n) else {
            continue;
        };
        let name = vec![format!("{:?}", t.what)];
        match t.what {
            What::Side | What::Rib | What::Seat | What::Shelf | What::Bent => {
                // The ends of its edges, but for those across its thickness.
                let thick = t.t_mm.unwrap_or(0.0);
                let edges = own.solid.edges.iter();
                let mut edges = edges.filter(|[a, b]| length(sub(*b, *a)) > thick + 1.0);
                let steel = |b: &&Body| b.of == Of::Steel && b.one != own.one;
                // Two on the sides of a hip end one behind the other.
                let far = match t.what {
                    What::Bent | What::Shelf => thick,
                    _ => DEEP_MM,
                };
                let on = |b: &Body, p: P3| near_by(p, far).any(|q| b.solid.holds(q));
                // Where a plate ends in a sharp corner there is too little of it to be found:
                // an edge is looked at a little before both its ends.
                let along = |[a, b]: &[P3; 2], o: &Body| {
                    let way = sub(*b, *a);
                    let less = (ENDS_MM / length(way)).min(0.25);
                    on(o, add(*a, scale(way, less))) && on(o, add(*b, scale(way, -less)))
                };
                let welded = |e: &[P3; 2]| all.iter().filter(steel).any(|o| along(e, o));
                // Of two at a fold the higher one is welded as far as the other goes.
                let lower = |o: &Body| {
                    let mut own_edges = o.solid.edges.iter();
                    let long = |[a, b]: &[P3; 2]| length(sub(*b, *a)) > thick + 1.0;
                    o.name == name[0] && own_edges.any(|e| long(e) && along(e, own))
                };
                let fold = t.what == What::Bent && all.iter().filter(steel).any(lower);
                // Where there is no plate along the ridge between them, or a short one, the outer
                // ones go on to those on the hips at its other end.
                let bent = || d.things.iter().filter(|t| t.what == What::Bent);
                let along = |t: &Thing| t.face.iter().all(|p| (p[1] - t.face[0][1]).abs() < 1.0);
                let out = t.what == What::Bent && t.face.iter().any(|p| p[0] > 0.0);
                let fold = fold || out && !bent().any(along);
                if !fold && !edges.any(welded) {
                    wrong(Kind::Beyond, name, None, t.face[0]);
                }
            }
            What::Base if concrete().next().is_some() => {
                // Each corner a little inside, and as much down.
                let mid = scale(t.face.iter().fold([0.0; 3], |a, p| add(a, *p)), 0.25);
                let within = |p: &P3| {
                    let q = add(*p, scale(unit(sub(mid, *p)), DEEP_MM));
                    let low = [q[0], q[1], own.lo[2] - DEEP_MM];
                    concrete().any(|b| b.solid.holds(low))
                };
                if !t.face.iter().all(within) {
                    wrong(Kind::Beyond, name, None, t.face[0]);
                }
            }
            _ => {}
        }
    }
}

/// The points about one, no farther from it than that along every axis.
fn near_by(p: P3, far: f64) -> impl Iterator<Item = P3> {
    const STEPS: i32 = 2;
    let all = move || (-STEPS..=STEPS).map(move |i| f64::from(i) / f64::from(STEPS) * far);
    let flat = move || all().flat_map(move |x| all().map(move |y| [x, y]));
    flat().flat_map(move |[x, y]| all().map(move |z| add(p, [x, y, z])))
}

/// The members that run into the concrete: of each beam its name and its two outer corners.
pub fn in_concrete(f: &RoofFrame, beams: &[(String, P3, P3)]) -> Vec<Wrong> {
    let cast: Vec<Body> = beams
        .iter()
        .map(|(name, lo, hi)| {
            let way = if hi[0] - lo[0] > hi[1] - lo[1] {
                [1.0, 0.0, 0.0]
            } else {
                [0.0, 1.0, 0.0]
            };
            Body::new(Solid::upright(*lo, *hi), Of::Concrete, 0, name.clone(), way)
        })
        .collect();
    let mut out: Vec<Wrong> = Vec::new();
    for (i, m) in f.members.iter().enumerate() {
        let Some(part) = part_of(f, m) else { continue };
        for b in of_member(m, part, i, &|p| p) {
            let hits = cast.iter().filter_map(|c| Some((c, b.clashes(c)?)));
            out.extend(hits.map(|(c, at)| Wrong {
                what: Kind::Clash,
                joint: None,
                of: vec![b.name.clone(), c.name.clone()],
                far: None,
                at,
            }));
        }
    }
    let mut told: Vec<Vec<String>> = Vec::new();
    out.retain(|w| {
        !told.contains(&w.of) && {
            told.push(w.of.clone());
            true
        }
    });
    out
}

/// All that cannot be built of a frame, each told once.
pub fn wrong(f: &RoofFrame) -> Vec<Wrong> {
    let mut out: Vec<Wrong> = Vec::new();
    let mut all: Vec<Body> = Vec::new();
    let mut kinds = Vec::new();
    for (i, m) in f.members.iter().enumerate() {
        let Some(part) = part_of(f, m) else { continue };
        kinds.push((i, part.kind));
        all.extend(of_member(m, part, i, &|p| p));
    }
    for (i, a) in all.iter().enumerate() {
        for b in all[i + 1..].iter().filter(|b| b.one != a.one) {
            if let Some(at) = a.clashes(b) {
                out.push(Wrong {
                    what: Kind::Clash,
                    joint: None,
                    of: vec![a.name.clone(), b.name.clone()],
                    far: None,
                    at,
                });
            }
        }
    }
    // Nothing but the plate it holds down is over a stud.
    let plate = |b: &&Body| {
        !kinds
            .iter()
            .any(|(i, k)| *i == b.one && *k == PartKind::Plate)
    };
    let on_plate = |p: P3| {
        let mut own = all.iter().filter(|b| !plate(b));
        own.find(|b| b.solid.holds(add(p, [0.0, 0.0, 5.0])))
            .map(|b| b.hi[2] - p[2])
    };
    for s in f.sets.iter().filter(|s| s.kind == SetKind::Stud) {
        let foot = s.at.map(|v| v as f64);
        // Through its plate, or that of a shoe.
        let high = on_plate(foot).unwrap_or(8.0);
        let (a, b) = (
            add(foot, [0.0, 0.0, 10.0]),
            add(foot, [0.0, 0.0, high + 30.0]),
        );
        for o in all.iter().filter(plate) {
            if (0..2).all(|k| o.lo[k] < a[k] && a[k] < o.hi[k]) && !o.on_way(a, b).is_empty() {
                out.push(Wrong {
                    what: Kind::OnStud,
                    joint: None,
                    of: vec![o.name.clone()],
                    far: None,
                    at: foot,
                });
            }
        }
    }
    studs_apart(f, &mut out);
    beyond_posts(f, &mut out);
    for d in &f.details {
        // A plate without three corners is none.
        match d.things.iter().find(|t| t.face.len() < 3) {
            Some(t) => out.push(Wrong {
                what: Kind::Beyond,
                joint: Some((d.kind, d.of)),
                of: vec![format!("{:?}", t.what)],
                far: None,
                at: t.by,
            }),
            None => joint(f, d, &mut out),
        }
    }
    let mut told: Vec<Wrong> = Vec::new();
    for w in out {
        let same = |o: &&mut Wrong| o.what == w.what && o.joint == w.joint && o.of == w.of;
        match told.iter_mut().find(same) {
            // Of several that are too near the nearest one.
            Some(o) => {
                if let (Some(a), Some(b)) = (o.far, w.far) {
                    if b[0] / b[1] < a[0] / a[1] {
                        o.far = w.far;
                    }
                }
            }
            None => told.push(w),
        }
    }
    told
}
