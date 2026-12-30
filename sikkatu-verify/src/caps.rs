// SPDX-License-Identifier: AGPL-3.0-or-later
//! The check of the pile caps and of the piles (PR 5.2), a part of the check `design`
//! ([`crate::design`]). It shares no code with the choice of the bars and reckons another way:
//!
//! * a cap as a truss: every pile has a strut of its own up to its part of the foot of the
//!   column, and the bars take the level pull of the struts over the depth the pressed concrete
//!   leaves them;
//! * the concrete round a column or a pile that goes through the cap by the sides of the
//!   pyramid it would push out, the stronger the steeper they are, as the Russian manuals on
//!   pile caps have it;
//! * a pile in its bed step by step from the head to the tip, and its concrete by the block
//!   round the place where the force stands;
//! * how far from their places its piles may stand by [`crate::strays`].

use sikkatu_model::design::CapBars;
use sikkatu_model::results::Forces;
use sikkatu_model::units::poly;
use sikkatu_model::{Column, FootingKind, GrdId, Issue, PilId, Pile};
use sikkatu_norms::ends::{Ends, Factors};
use sikkatu_norms::pile::{PileSide, PileSpec};

use crate::design::{
    area, broken, over, places, said, said_crack, texts, Judge, Loads, APART, SAID, SAID_MORE,
};
use crate::strays::strays;

/// How much thicker a bar is over its ribs.
const RIBS: f64 = 1.08;
/// Bars hold what a pile brings no farther from its middle than so many of its sides (BS 8110-1,
/// 3.11.4.3).
const BAND: f64 = 1.5;
/// Bars that stand beside each other for longer than this need concrete between them, mm.
const LONG: f64 = 500.0;

/// A pile under a cap: its place from the middle of the column, its side, and the forces up at
/// its head by the rows of the analysis, N.
pub(crate) struct Foot {
    pub id: PilId,
    pub at: [f64; 2],
    side: f64,
    pub up: Vec<f64>,
}

/// A cap of the project with what stands on it and under it.
pub(crate) struct Cap<'a> {
    h: f64,
    concrete: &'a str,
    /// From the middle of the column to the edges.
    edges: [[f64; 2]; 2],
    pub column: &'a Column,
    pub sides: [f64; 2],
    pub piles: Vec<Foot>,
    inside: f64,
}

impl Cap<'_> {
    fn wide(&self, k: usize) -> f64 {
        self.edges[k][0] + self.edges[k][1]
    }

    /// From the face of the column to the near face of a pile along an axis: under zero where
    /// the pile is under the column.
    fn gap(&self, q: &Foot, k: usize) -> f64 {
        q.at[k].abs() - q.side / 2.0 - self.sides[k] / 2.0
    }
}

fn read<'a>(j: &'a Judge, id: &str, forces: Option<&Forces>) -> Option<Cap<'a>> {
    let s = &j.model.structure;
    let f = s.footings.iter().find(|f| f.id.as_str() == id)?;
    let contour = f.contour.as_ref()?;
    let shape = poly(contour);
    let axis = |id: &GrdId| {
        let g = j.model.grid.iter().find(|g| &g.id == id);
        g.map(|g| g.pos_mm.0)
    };
    let place = |c: &Column| Some([axis(&c.node.x)?, axis(&c.node.y)?]);
    let (column, at) = s.columns.iter().find_map(|c| {
        let at = place(c)?;
        shape
            .contains(sikkatu_geom::Pt::new(at[0], at[1]))
            .then_some((c, at))
    })?;
    let [b, h] = j.size(&column.section)?;
    let thick = f.thickness_mm?.0;
    let mut piles = Vec::new();
    let mut inside = f64::INFINITY;
    for q in s.piles.iter().filter(|q| q.cap == f.id) {
        let rows = forces.and_then(|f| f.piles.iter().find(|r| r.id == q.id));
        piles.push(Foot {
            id: q.id.clone(),
            at: [(q.x_mm.0 - at[0]) as f64, (q.y_mm.0 - at[1]) as f64],
            side: j.size(&q.section)?[0],
            up: rows.map_or(Vec::new(), |r| r.up.iter().map(|v| v.0 * 1e3).collect()),
        });
        inside = inside.min((q.head_z_mm.0 - (f.top_z_mm.0 - thick)) as f64);
    }
    let edge = |k: usize, high: bool| {
        let on = contour.iter().map(|q| [q.0 .0, q.1 .0][k] - at[k]);
        let far = if high { on.max() } else { on.min().map(|v| -v) };
        far.unwrap_or(0) as f64
    };
    Some(Cap {
        h: thick as f64,
        concrete: j.concrete(&f.material)?,
        edges: [0, 1].map(|k| [edge(k, false), edge(k, true)]),
        column,
        sides: if column.rotation_deg == 90 {
            [h, b]
        } else {
            [b, h]
        },
        piles,
        inside,
    })
}

/// How much of what the concrete round a body takes is used when `force` pushes it through: `far`
/// is how far the foot of the crack is on every side, along both axes; none where the cap ends
/// before that, `edge` how far. Every side is as strong as it is steep, up to `steep` depths.
fn pyramid(
    size: [f64; 2],
    force: f64,
    far: [[Option<f64>; 2]; 2],
    edge: [[f64; 2]; 2],
    (h0, rbt): (f64, f64),
    strong: impl Fn(f64) -> f64,
) -> f64 {
    let mut all = 0.0;
    for k in [0usize, 1] {
        for s in [0usize, 1] {
            let Some(c) = far[k][s] else { continue };
            let c = c.clamp(0.4 * h0, h0);
            let beside = |e: usize| match far[1 - k][e] {
                Some(c) => c.clamp(0.0, h0) / 2.0,
                None => edge[1 - k][e].min(h0),
            };
            all += strong(c / h0) * (size[1 - k] + beside(0) + beside(1));
        }
    }
    if force <= 0.0 {
        0.0
    } else {
        force / (all * h0 * rbt)
    }
}

/// How strong a side of the pyramid over a pile is by how far the foot of the crack is, in
/// depths: table 1 of the Russian manual on pile caps of 1985 (clause 2.9), to its third digit.
fn corner(far: f64) -> f64 {
    let steep = (1.0 / far).clamp(1.0, 2.5);
    steep * (11.0 - 2.0 * steep) / 15.0
}

/// The largest shares found in a cap.
#[derive(Default)]
struct Worst {
    strength: f64,
    crack: f64,
    shear: f64,
    punch: f64,
}

/// The bars of a cap that lie along the axis `k`: how many, how deep over the bottom their middle
/// is, and their places across it from the middle of the column.
struct Bars {
    n: u32,
    deep: f64,
    from: f64,
    step: f64,
}

impl Bars {
    fn new(j: &Judge, cap: &Cap, c: &CapBars, k: usize) -> Bars {
        let d = c.d_mm as f64;
        let lower = (k == 0) == c.lower_x;
        // The upper ones stand inside of the bends of the lower ones and of their ends.
        let r = j.details();
        let bend = (r.mandrel(d, true) + d) / 2.0;
        let apart = match c.up_mm as f64 >= LONG {
            true => r.gap.upright.max(d) + d,
            false => 0.0,
        };
        let inside = if lower { 0.0 } else { bend.max(apart) };
        let edge = c.cover_mm as f64 + inside + d / 2.0;
        let room = cap.wide(1 - k) - 2.0 * edge;
        Bars {
            n: c.n[k],
            deep: cap.inside + d / 2.0 + if lower { 0.0 } else { RIBS * d },
            from: edge - cap.edges[1 - k][0],
            step: room / f64::from(c.n[k].max(2) - 1),
        }
    }

    /// How many of them hold what a pile at `v` brings.
    fn near(&self, v: f64, side: f64) -> f64 {
        let at = |i: u32| self.from + self.step * f64::from(i);
        let near = |i: &u32| (at(*i) - v).abs() <= BAND * side + 0.1;
        (0..self.n).filter(near).count() as f64
    }
}

/// How a cap holds under the factors `f`, those of what acts `long` or of all.
fn holds(j: &Judge, cap: &Cap, c: &CapBars, ends: &Ends, f: &Factors, long: bool) -> Option<Worst> {
    let mut w = Worst::default();
    let made = j.made(cap.concrete, long, false)?;
    let by = j.norms.sections();
    let rbt = j.norms.concrete(cap.concrete)?.rbt_mpa * if long { by.long } else { 1.0 };
    let f = std::slice::from_ref(f);
    let up: Vec<f64> = cap.piles.iter().map(|q| ends.under(f, &q.up).0).collect();
    let piles = || cap.piles.iter().zip(&up);
    let bars = [0, 1].map(|k| Bars::new(j, cap, c, k));
    for k in [0usize, 1] {
        let b = &bars[k];
        let h0 = cap.h - b.deep;
        // What each side of the column pulls with, and what holds it: the bars near its piles.
        for sign in [-1.0, 1.0] {
            let side = piles().filter(|(q, _)| sign * q.at[k] > q.side / 4.0);
            let lever = |q: &Foot| (q.at[k].abs() - cap.sides[k] / 4.0).max(0.0);
            let m: f64 = side.clone().map(|(q, p)| p * lever(q)).sum();
            let mut arm = 0.9 * h0;
            for _ in 0..5 {
                arm = h0 - m / arm / (made.rb * cap.wide(1 - k)) / 2.0;
            }
            // Piles one beside another across the bars share all of them.
            let mut lines: Vec<f64> = side.clone().map(|(q, _)| q.at[1 - k]).collect();
            lines.sort_by(f64::total_cmp);
            lines.dedup_by(|a, b| (*a - *b).abs() < 1.0);
            for v in &lines {
                let mine = side.clone().filter(|(q, _)| (q.at[1 - k] - v).abs() < 1.0);
                let m: f64 = mine.map(|(q, p)| p * lever(q)).sum();
                let width = cap.piles[0].side;
                let near = match lines.len() {
                    1 => b.near(*v, width),
                    // Each of the bars is counted once, with the nearer line.
                    n => f64::from(b.n) / n as f64,
                };
                w.strength = w
                    .strength
                    .max(m / arm / (near.max(1e-3) * area(c.d_mm) * made.rs));
            }
            // The cap sheared off between the column and the nearest pile of the side.
            let out = side.filter(|(q, _)| cap.gap(q, k) > 0.0);
            let near = out.clone().map(|(q, _)| cap.gap(q, k));
            let near = near.fold(f64::INFINITY, f64::min);
            let force: f64 = out.map(|(_, p)| *p).sum();
            let bears = (by.shear.concrete * h0 / near).clamp(by.shear.least, by.shear.most);
            w.shear = w.shear.max(force / (bears * rbt * cap.wide(1 - k) * h0));
        }
        // Over a pile narrower than the cap its force spreads and pulls the concrete apart.
        for (q, p) in piles() {
            let to = |s: usize| cap.edges[k][s] - if s == 1 { q.at[k] } else { -q.at[k] };
            let wide = 2.0 * to(0).min(to(1));
            let pull = 0.25 * p * (1.0 - q.side / wide);
            let near = b.near(q.at[1 - k], q.side).max(1e-3);
            w.strength = w.strength.max(pull / (near * area(c.d_mm) * made.rs));
        }
    }
    let h0 = cap.h - (bars[0].deep + bars[1].deep) / 2.0;
    let aside = |q: &Foot| cap.gap(q, 0) > 0.0 || cap.gap(q, 1) > 0.0;
    let force: f64 = piles().filter(|(q, _)| aside(q)).map(|(_, p)| *p).sum();
    let edge = [0usize, 1].map(|k| cap.edges[k].map(|e| e - cap.sides[k] / 2.0));
    let far = [0usize, 1].map(|k| {
        [-1.0, 1.0].map(|sign| {
            let here = cap.piles.iter().filter(|q| sign * q.at[k] > 0.0);
            let gaps = here.map(|q| cap.gap(q, k)).filter(|g| *g > 0.0);
            let near = gaps.fold(f64::INFINITY, f64::min);
            let e = edge[k][usize::from(sign > 0.0)];
            match near.is_finite() {
                true => Some(near),
                false => (e >= h0).then_some(h0),
            }
        })
    });
    w.punch = pyramid(cap.sides, force, far, edge, (h0, rbt), |c| 1.0 / c);
    if cap.piles.len() > 2 {
        for (q, p) in piles().filter(|(q, _)| aside(q)) {
            let edge = [0usize, 1].map(|k| {
                [cap.edges[k][0] + q.at[k], cap.edges[k][1] - q.at[k]].map(|e| e - q.side / 2.0)
            });
            let far = [0usize, 1].map(|k| {
                [-1.0, 1.0].map(|sign| {
                    let inward = sign * q.at[k] < 0.0;
                    (inward && cap.gap(q, k) > 0.0).then_some(cap.gap(q, k))
                })
            });
            let used = pyramid([q.side; 2], *p, far, edge, (h0, rbt), corner);
            w.punch = w.punch.max(used);
        }
    }
    Some(w)
}

/// How far the bars of a column go down into its cap, and how far they must.
fn foot(j: &Judge, cap: &Cap, c: &CapBars, loads: Option<Loads>) -> Option<[f64; 2]> {
    let bars = j.design.columns.iter().find(|b| b.id == cap.column.id)?;
    let r = j.details();
    let d = bars.bars.d_mm as f64;
    let (concrete, steel) = (
        j.norms.concrete(cap.concrete)?,
        j.norms.rebar(&j.design.steel.class)?,
    );
    let whole = steel.rs_mpa * d / (4.0 * r.bond.ribbed * concrete.rbt_mpa);
    // What the bars of one side pull with when the foot lifts there.
    let mut share = 0.0f64;
    if let Some((f, ends, roof)) = loads {
        let bar = f.bars.iter().find(|b| b.id == cap.column.id.as_str())?;
        for a in places(bar, ends, roof).strength.first()? {
            for (k, m) in [(0, a.side), (1, a.m)] {
                let m = m[0].abs().max(m[1].abs());
                let arm = cap.sides[k] - 2.0 * (bars.cover_mm as f64 + 10.0 + d / 2.0);
                let pull = (m / arm - a.n[0] / 2.0).max(0.0);
                let side = (bars.bars.n / 4 + 1) as f64 * area(bars.bars.d_mm);
                share = share.max(pull / (side * steel.rs_mpa));
            }
        }
    }
    let needs = (whole * share.min(1.0))
        .max(r.anchor.share * whole)
        .max(r.anchor.bars * d)
        .max(r.anchor.mm);
    Some([cap.h - cap.inside - 2.0 * RIBS * c.d_mm as f64, needs])
}

fn cap(j: &Judge, c: &CapBars, loads: Option<Loads>) -> Vec<Issue> {
    let t = texts();
    let id = c.id.as_str();
    let mut out = Vec::new();
    let Some(cap) = read(j, id, loads.map(|f| f.0)) else {
        return out;
    };
    let r = j.details();
    let d = c.d_mm as f64;
    for k in [0usize, 1] {
        let b = Bars::new(j, &cap, c, k);
        let wide = cap.wide(1 - k);
        let pct = f64::from(b.n) * area(c.d_mm) / (wide * (cap.h - b.deep)) * 100.0;
        if pct < r.least.stocky_pct {
            out.push(broken(id, "least", &t.least, pct, r.least.stocky_pct));
        }
        if b.step > r.far.level_mm {
            out.push(broken(id, "far", &t.far, b.step, r.far.level_mm));
        }
        let gap = r.gap.bottom.max(d);
        if b.step - d < gap {
            out.push(broken(id, "gap", &t.gap, b.step - d, gap));
        }
    }
    let over_ends = cap.h - cap.inside - c.up_mm as f64;
    for has in [c.cover_mm as f64, cap.inside, over_ends] {
        if has < r.cover.ground {
            out.push(broken(id, "cover", &t.cover, has, r.cover.ground));
        }
    }
    if let Some([has, needs]) = foot(j, &cap, c, loads) {
        if has < needs {
            out.push(broken(id, "foot", &t.foot, has, needs));
        } else {
            out.extend(said(id, "foot", c.foot.0, needs / has, SAID_MORE));
        }
    }
    let Some((_, ends, _)) = loads else {
        return out;
    };
    // Its piles need not stand quite where they were drawn, as far as the design says.
    let off = c.off_mm as f64;
    if let Some(far) = loads.and_then(|l| strays(j, &cap, l, 1.0 + APART)) {
        if far < off {
            out.push(broken(id, "aside", &t.aside, far.floor(), off));
        }
    }
    let mut w = Worst::default();
    for (f, long) in ends.strength.iter().zip(&ends.strength_long) {
        let Some(one) = holds(j, &cap, c, ends, f, *long) else {
            continue;
        };
        w.strength = w.strength.max(one.strength);
        w.shear = w.shear.max(one.shear);
        w.punch = w.punch.max(one.punch);
    }
    // The cracks along its bottom, as of a beam as wide as the cap.
    for k in [0usize, 1] {
        let b = Bars::new(j, &cap, c, k);
        for sign in [-1.0, 1.0] {
            let side = cap.piles.iter().filter(|q| sign * q.at[k] > q.side / 4.0);
            let m = side.map(|q| {
                let lever = (q.at[k].abs() - cap.sides[k] / 4.0).max(0.0);
                ends.under(&ends.long, &q.up).0 * lever
            });
            let steel = f64::from(b.n) * area(c.d_mm);
            let size = [cap.wide(1 - k), cap.h];
            w.crack = w
                .crack
                .max(j.cracks(cap.concrete, size, [steel, b.deep, d], m.sum()));
        }
    }
    for (check, text, used, apart) in [
        ("strength", &t.strength, w.strength, 2.0 * APART),
        ("crack", &t.crack, w.crack, 2.0 * APART),
        ("shear", &t.shear, w.shear, APART),
    ] {
        if used > 1.0 + apart {
            out.push(over(id, check, text, used));
        }
    }
    if w.punch > 1.0 + APART {
        let text = t.punch.replace("{other}", cap.column.id.as_str());
        out.push(over(id, "punch", &text, w.punch));
    }
    for (check, says, has, apart) in [
        ("strength", c.used.0, w.strength, SAID),
        ("crack", c.crack.0, w.crack, said_crack(c.crack.0)),
        ("shear", c.shear.0, w.shear, SAID),
        ("punch", c.punch.0, w.punch, SAID),
    ] {
        if has <= 1.0 + APART {
            out.extend(said(id, check, says, has, apart));
        }
    }
    out
}

/// The largest moment along a pile under a level force of one kilonewton at its hinged head,
/// kN·m: its shape is followed step by step from the head to the tip, where neither a moment nor
/// a force is left.
fn bends(bed: &PileSide) -> f64 {
    let a = bed.alpha_per_m;
    // Beyond this a pile no longer feels what its head does.
    let long = bed.long_m.min(5.0 / a);
    const STEPS: u32 = 2000;
    let dz = long / f64::from(STEPS);
    let hard = a * a * a * a * a;
    // The shift, its three derivatives (over EI): `w'''' = -a^5 z w`.
    let way = |z: f64, w: [f64; 4]| [w[1], w[2], w[3], -hard * z * w[0]];
    let add = |w: [f64; 4], d: [f64; 4], k: f64| [0, 1, 2, 3].map(|i| w[i] + d[i] * k);
    let along = |start: [f64; 4]| -> Vec<[f64; 4]> {
        let mut out = vec![start];
        for i in 0..STEPS {
            let (z, w) = (f64::from(i) * dz, out[out.len() - 1]);
            let k1 = way(z, w);
            let k2 = way(z + dz / 2.0, add(w, k1, dz / 2.0));
            let k3 = way(z + dz / 2.0, add(w, k2, dz / 2.0));
            let k4 = way(z + dz, add(w, k3, dz));
            let mean = [0, 1, 2, 3].map(|i| (k1[i] + 2.0 * k2[i] + 2.0 * k3[i] + k4[i]) / 6.0);
            out.push(add(w, mean, dz));
        }
        out
    };
    // The head brings one kilonewton and, where soil under it holds nothing, its arm.
    let of = [
        along([1.0, 0.0, 0.0, 0.0]),
        along([0.0, 1.0, 0.0, 0.0]),
        along([0.0, 0.0, bed.free_m, 1.0]),
    ];
    let tip = of.each_ref().map(|w| w[w.len() - 1]);
    let det = tip[0][2] * tip[1][3] - tip[1][2] * tip[0][3];
    let shift = (tip[1][2] * tip[2][3] - tip[2][2] * tip[1][3]) / det;
    let turn = (tip[2][2] * tip[0][3] - tip[0][2] * tip[2][3]) / det;
    let m = |i: usize| (shift * of[0][i][2] + turn * of[1][i][2] + of[2][i][2]).abs();
    (0..of[0].len()).map(m).fold(0.0, f64::max)
}

/// How much of the strength of the concrete of a pile is used.
fn pile(j: &Judge, q: &Pile, f: &Forces, ends: &Ends) -> Option<f64> {
    let said = j.design.piles.iter().find(|s| s.id == q.id);
    let squeezed = said.map_or(0.0, |s| s.wires_mpa.0);
    let rows = f.piles.iter().find(|r| r.id == q.id)?;
    let side = j.size(&q.section)?[0];
    let class = j.concrete(&q.material)?;
    let c = j.norms.concrete(class)?;
    let ground = j
        .model
        .geology
        .boreholes
        .iter()
        .find(|b| b.id == q.borehole)?;
    let spec = PileSpec {
        side_mm: side as i64,
        concrete: class.to_string(),
        rebar: None,
        prestress_mpa: None,
        maker_kn: None,
    };
    let head = (ground.ground_z_mm.0 - q.head_z_mm.0).max(0);
    let tip = head + q.length_mm.0;
    let bed = j
        .norms
        .pile_side(&spec, &j.model.geology, &q.borehole, head, tip)?;
    let arm = bends(&bed);
    let rb = c.rb_mpa * j.norms.sections().long;
    let own = |v: &Vec<sikkatu_model::Real>| v.iter().map(|v| v.0).collect::<Vec<f64>>();
    let (up, x, y) = (own(&rows.up), own(&rows.x), own(&rows.y));
    let r = &j.details();
    let mut used = 0.0f64;
    for one in &ends.strength {
        let one = std::slice::from_ref(one);
        let far = |v: &Vec<f64>| {
            let (a, b) = ends.under(one, v);
            a.abs().max(b.abs()) * arm * 1e6
        };
        let m = [far(&x), far(&y)];
        let (most, least) = ends.under(one, &up);
        for n in [most * 1e3, least * 1e3] {
            if n <= 0.0 {
                return Some(f64::INFINITY);
            }
            // As it bends between its head and where the soil holds it built in (8.1.15).
            let l0 = bed.fixed_m * 1e3;
            let i = side * side * side * side / 12.0;
            let grown = |m: f64| {
                let e = (m / n).max(r.aside.mm).max(side / r.aside.depth);
                let bent = (e / side).clamp(r.sway.least, r.sway.most);
                let stiff = r.sway.kb * c.eb_mpa * i / (r.sway.long_most * (r.sway.add + bent));
                let most = 9.87 * stiff / (l0 * l0);
                (n < most).then(|| n * e / (1.0 - n / most))
            };
            let (Some(a), Some(b)) = (grown(m[0]), grown(m[1])) else {
                return Some(f64::INFINITY);
            };
            for wires in [0.0, squeezed * side * side] {
                // The block of concrete whose middle is where the force stands.
                let holds = |k: f64| {
                    let all = k * n + wires;
                    let left = [a, b].map(|m| side - 2.0 * k * m / all);
                    left[0] > 0.0 && left[1] > 0.0 && all <= rb * left[0] * left[1]
                };
                let (mut lo, mut hi) = (0.0, 50.0);
                for _ in 0..40 {
                    let mid = (lo + hi) / 2.0;
                    (lo, hi) = if holds(mid) { (mid, hi) } else { (lo, mid) };
                }
                used = used.max(1.0 / f64::max(lo, 1e-6));
            }
        }
    }
    Some(used)
}

/// All the caps and the piles of a house.
pub(crate) fn caps(j: &Judge, loads: Option<Loads>) -> Vec<Issue> {
    let mut out = Vec::new();
    for c in &j.design.caps {
        out.extend(cap(j, c, loads));
    }
    let s = &j.model.structure;
    let has = |id: &str| j.design.caps.iter().any(|c| c.id.as_str() == id);
    let bare = s.footings.iter().filter(|f| f.kind == FootingKind::PileCap);
    let (t, least) = (texts(), j.details().least.stocky_pct);
    let bare = bare.map(|f| f.id.as_str()).filter(|id| !has(id));
    out.extend(bare.map(|id| broken(id, "least", &t.least, 0.0, least)));
    if let Some((f, ends, _)) = loads {
        for q in &s.piles {
            let used = pile(j, q, f, ends).unwrap_or(0.0);
            let id = q.id.as_str();
            if used > 1.0 + 2.0 * APART {
                out.push(over(id, "strength", &t.strength, used.min(99.0)));
            } else {
                let says = j.design.piles.iter().find(|s| s.id == q.id);
                let says = says.map_or(0.0, |s| s.used.0);
                out.extend(said(id, "strength", says, used, SAID));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The rows of the table of the manual: 1 is the flattest crack, 2.5 the steepest.
    #[test]
    fn a_corner_as_the_table_of_the_manual() {
        for (steep, strong) in [
            (0.5, 0.6),
            (1.0, 0.6),
            (1.25, 0.709),
            (1.5, 0.8),
            (1.75, 0.875),
            (2.0, 0.932),
            (2.25, 0.974),
            (2.5, 1.0),
            (4.0, 1.0),
        ] {
            assert!((corner(1.0 / steep) - strong).abs() < 0.0025, "{steep}");
        }
    }

    /// A long pile with its head at the ground: 0.77 of the force by the unit of length. One
    /// whose first metre stands free has the arm of the force besides.
    #[test]
    fn step_by_step_as_the_tables() {
        let bed = |free_m: f64| PileSide {
            k_kn_m4: 6000.0,
            width_m: 0.8,
            alpha_per_m: 0.8,
            free_m,
            fixed_m: 2.5 + free_m,
            long_m: 9.0,
            head_kn_per_mm: 1.0,
        };
        let m = bends(&bed(0.0));
        assert!((m - 0.771 / 0.8).abs() < 0.01, "{m}");
        let free = bends(&bed(1.0));
        assert!(free > 1.0 + 0.3 && free < 1.0 + m, "{free}");
        for free in [0.0, 0.5, 2.0] {
            let same = bed(free).bent(1.0, 0.0).knm;
            assert!((bends(&bed(free)) / same - 1.0).abs() < 0.01, "{free}");
        }
    }
}
