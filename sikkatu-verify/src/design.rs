// SPDX-License-Identifier: AGPL-3.0-or-later
//! The check of the reinforcement (PR 5.2). It reads what `design.run` left in the directory of
//! its run ([`Design`]) and the forces of the analysis, and shares no code with the choice of
//! the bars: there the stresses of a section are added up exactly over a polygon and the
//! strains are found by the method of Newton, here they are added up over small squares of
//! concrete and the strains are found by elastic solutions one after another, the way the code
//! itself describes; there a crack that leans has a formula, here many of them are tried.
//!
//! * `stale-design`: the house was analysed anew since, its roof was worked out anew, or the
//!   numbers the bars are chosen by have changed; then nothing else is said;
//! * `util-over` with `data.check`: `strength`, `shear` or `crack`: a part does not hold what
//!   the analysis gives, by more than two ways of reckoning may differ ([`APART`]);
//! * `rebar-over-max`: more steel than concrete can be placed around;
//! * `slenderness-over`: a column too slender for its height;
//! * `detailing-violation` with `data.rule`: `least` steel at a face, `thin` bars or stirrups,
//!   a `gap` too narrow for concrete, bars too `far` apart, too little concrete over them
//!   (`cover`), stirrups with a `step` too wide, bars over a support that `reach` past it too
//!   little, bars of two parts in each other's way in a `joint` ([`crate::joints`]), and what the
//!   design `said` is used of a part where the second count finds more: the calculation of the
//!   house is printed with these numbers (PR 5.8).
//!
//! The nets of slabs, rafts and flights are looked at in [`crate::slabs`]; a raft may also give
//! way to what presses on it (`util-over`, `punch`). The caps of the piles and the piles are in
//! [`crate::caps`], with two rules more: `foot`, the bars of a column go down into its cap too
//! little; `aside`, piles may not stand so far from their places as the design says.
//!
//! What a pitched roof does to the frame (PR 5.4) is in every number: a beam under its feet is
//! bent sideways and twisted too, and when the wind lifts the roof there is only what is left of
//! the house against that.
//!
//! Without a design the check is skipped ([`NO_DESIGN`]), without a frame as those of the
//! frame are. Without the forces, as in
//! `project.status`, only what needs none is judged.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::{json, Value};
use sikkatu_model::brought::{Brought, Ranges};
use sikkatu_model::design::{ColumnBars, Design, LineBars, MoreBars, SpanBars};
use sikkatu_model::lang::{num, object, ByLang, TextFile};
use sikkatu_model::results::{scheme_hash, BarForces, Forces};
use sikkatu_model::{
    Code, Footing, FootingKind, Issue, Load, LoadCase, LoadNature, LoadWhat, MatId, Project, Real,
    SecId,
};
use sikkatu_norms::details::Details;
use sikkatu_norms::ends::Ends;
use sikkatu_norms::NormPackage;

use crate::check::{Check, CheckCtx, CheckReport, Scope};
use crate::joints::joints;
use crate::structure::NO_FRAME;

pub const DESIGN: &str = "design";
/// Why the check does not run: no bars have been chosen.
pub const NO_DESIGN: &str = "no-design";
/// By how much two ways to reckon the same section may differ.
pub const APART: f64 = 0.05;
/// By how much more or less than the design says the second count may find used of a part, where
/// it looks at all that the design does; and what the design asks a part for besides may have it
/// say much more.
pub(crate) const SAID: [f64; 2] = [0.06, 0.2];
pub(crate) const SAID_MORE: [f64; 2] = [0.06, f64::INFINITY];
/// Of a face of concrete no more than this share is let to be steel.
const MOST_COLUMN: f64 = 0.05;
const MOST_FACE: f64 = 0.03;
/// How much deeper than against the legs of a stirrup a bar lies in its round corner at the most, mm.
const IN_CORNER: f64 = 10.0;

/// The texts of the check (`data/texts_<lang>.json`, object `design_check`).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Texts {
    /// `{pct}` of what it has is asked for.
    pub strength: String,
    pub shear: String,
    /// `{pct}` of the width the norms allow.
    pub crack: String,
    /// What presses on a raft is `{other}`.
    pub punch: String,
    most: String,
    slender: String,
    pub least: String,
    pub thin: String,
    pub gap: String,
    pub far: String,
    /// `{has}` mm of concrete over the bars.
    pub cover: String,
    pub step: String,
    reach: String,
    /// `{needs}` mm are lacking for the bars of two parts to pass each other.
    pub joint: String,
    /// The bars of a column go `{has}` mm down into the cap.
    pub foot: String,
    /// Piles may stand no more than `{has}` mm from their places, and `{needs}` mm is said.
    pub aside: String,
    /// Of every bar ([`crate::bars`]): the numbers of the list do not agree, a bar is bent
    /// round `{has}` mm, goes through `{other}` or through what holds the roof at `{at}`, holds
    /// `{has}` % of what is asked for, is lapped for `{has}` mm, has `{has}` of `{needs}` bars
    /// beside it, a corner of a stirrup has nothing in it.
    pub list: String,
    pub bend: String,
    pub through: String,
    pub stud: String,
    pub short: String,
    pub lap: String,
    pub missing: String,
    pub loose: String,
    /// A bar lies `{has}` mm higher or lower than the design says; goes on for `{has}` mm where
    /// `{needs}` mm are needed.
    pub place: String,
    pub ends: String,
    /// It has the mark of `{other}` and other bars.
    pub mark: String,
    /// The design says that `{has}` % of a part is used and the second count finds `{needs}` %.
    said: String,
}

pub(crate) fn texts() -> &'static Texts {
    static T: ByLang<Texts> = ByLang::new();
    object(TextFile::Texts, "design_check", &T)
}

pub(crate) fn area(d: i64) -> f64 {
    core::f64::consts::FRAC_PI_4 * (d * d) as f64
}

/// The materials of a section: concrete and steel, MPa, and the strains at which they give up.
#[derive(Clone, Copy)]
pub(crate) struct Made {
    pub rb: f64,
    /// Where the stress of concrete stops to grow.
    pub bend: f64,
    pub even: f64,
    pub edge: f64,
    pub rs: f64,
    pub rsc: f64,
    pub es: f64,
    pub stretch: f64,
}

/// A bar: its place from the middle of the section and its area.
pub(crate) type Rod = (f64, f64, f64);

/// A rectangle with bars, its concrete in small squares.
struct Cells<'a> {
    b: f64,
    h: f64,
    rods: &'a [Rod],
    made: Made,
}

impl Cells<'_> {
    /// Along the width and the height.
    const N: [usize; 2] = [12, 40];

    /// Whether some strains within what the code allows carry the thrust `n` and the moments
    /// `mx` (it presses the top) and `my` (the right side), N and N·mm.
    fn holds(&self, n: f64, mx: f64, my: f64) -> bool {
        let m = &self.made;
        let [kx, ky] = Self::N.map(|k| k as f64);
        let one = self.b * self.h / (kx * ky);
        // The axial strain and the two curvatures.
        let mut q = [0.0f64; 3];
        let mut first = true;
        for _ in 0..400 {
            // The stiffness of every square and bar at the strain it has: the stress it gives
            // over that strain.
            let mut k = [[0.0f64; 3]; 3];
            let mut add = |x: f64, y: f64, e: f64, a: f64| {
                let at = [1.0, y, x];
                for i in 0..3 {
                    for j in 0..3 {
                        k[i][j] += e * a * at[i] * at[j];
                    }
                }
            };
            for i in 0..Self::N[0] {
                let x = self.b * ((i as f64 + 0.5) / kx - 0.5);
                for j in 0..Self::N[1] {
                    let y = self.h * ((j as f64 + 0.5) / ky - 0.5);
                    let e = q[0] + q[1] * y + q[2] * x;
                    let secant = if first || (0.0..=m.bend).contains(&e) {
                        m.rb / m.bend
                    } else if e > 0.0 {
                        m.rb / e
                    } else {
                        0.0
                    };
                    add(x, y, secant, one);
                }
            }
            for (x, y, a) in self.rods {
                let e = q[0] + q[1] * y + q[2] * x;
                let s = (e * m.es).clamp(-m.rs, m.rsc);
                add(*x, *y, if e == 0.0 { m.es } else { s / e }, *a);
            }
            let Some(next) = solved(&k, [n, mx, my]) else {
                return false;
            };
            let moved = (0..3).map(|i| {
                let arm = [1.0, self.h, self.b][i];
                ((next[i] - q[i]) * arm).abs()
            });
            let moved = moved.fold(0.0f64, f64::max);
            q = next;
            first = false;
            if q.iter().any(|v| !v.is_finite()) || q[0].abs() > 0.1 {
                return false;
            }
            if moved < 1e-7 {
                break;
            }
        }
        let corner = |sx: f64, sy: f64| q[0] + q[1] * sy * self.h / 2.0 + q[2] * sx * self.b / 2.0;
        let all = [
            corner(-1.0, -1.0),
            corner(1.0, -1.0),
            corner(1.0, 1.0),
            corner(-1.0, 1.0),
        ];
        let most = all.iter().fold(f64::NEG_INFINITY, |a, v| a.max(*v));
        let least = all.iter().fold(f64::INFINITY, |a, v| a.min(*v));
        let edge = match least > 0.0 {
            true => m.edge - (m.edge - m.even) * least / most,
            false => m.edge,
        };
        let bars = self.rods.iter().map(|(x, y, _)| q[0] + q[1] * y + q[2] * x);
        most <= edge && bars.fold(0.0f64, |a, e| a.max(-e)) <= m.stretch
    }
}

/// The solution of three equations; none when they have none.
fn solved(k: &[[f64; 3]; 3], f: [f64; 3]) -> Option<[f64; 3]> {
    let det = |m: &[[f64; 3]; 3]| {
        m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
            - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
            + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
    };
    let d = det(k);
    if d.abs() < 1e-300 {
        return None;
    }
    Some([0, 1, 2].map(|c| {
        let mut m = *k;
        for (r, v) in f.iter().enumerate() {
            m[r][c] = *v;
        }
        det(&m) / d
    }))
}

/// The forces at a place under a combination, N and N·mm: each has its least and its most.
#[derive(Clone, Copy)]
pub(crate) struct Act {
    pub lasts: bool,
    pub n: [f64; 2],
    pub m: [f64; 2],
    pub side: [f64; 2],
    /// The largest shear forces in the two planes, and the largest moment that twists the bar.
    pub v: [f64; 2],
    twist: f64,
    /// The largest of the parts that act long, without a sign.
    n_long: f64,
    m_long: f64,
    side_long: f64,
}

/// What acts on a bar at its places between the faces of what holds it: under the combinations
/// for strength, and without factors, what acts long and all of it.
pub(crate) struct Places {
    pub at: Vec<f64>,
    pub strength: Vec<Vec<Act>>,
    long: Vec<Vec<Act>>,
    pub free: Vec<[f64; 2]>,
}

/// The forces of the analysis, how they are put together, and what the roof adds to them.
pub(crate) type Loads<'a> = (&'a Forces, &'a Ends, Option<&'a Lifted<'a>>);

/// What the roof of the house does to its frame (PR 5.4), and what of the rest is there at the
/// least when the wind lifts it: a factor for each of the cases.
pub(crate) struct Lifted<'a> {
    by: &'a Brought,
    rest: Vec<f64>,
}

impl<'a> Lifted<'a> {
    pub fn of(ctx: &CheckCtx<'a>) -> Option<Lifted<'a>> {
        let by = ctx.brought?;
        let stays = |c: &LoadCase| {
            let roof = |l: &Load| l.what() == LoadWhat::Roof;
            c.nature == LoadNature::Permanent && !c.loads.iter().all(roof)
        };
        let cases = ctx.model.loads.cases.iter();
        let rest = cases.map(|c| if stays(c) { by.least.0 } else { 0.0 });
        Some(Lifted {
            by,
            rest: rest.collect(),
        })
    }
}

/// The least and the most a roof adds to the force `of` at the two numbers of a place, by `k`.
fn added(of: &[[Real; 2]], (i, j): (usize, usize), k: f64) -> [f64; 2] {
    let one = |e: usize| k * (of[i][e].0 + of[j][e].0) / 2.0;
    let (a, b) = (one(0), one(1));
    [a.min(b), a.max(b)]
}

pub(crate) fn places(b: &BarForces, ends: &Ends, roof: Option<&Lifted>) -> Places {
    let own = roof.and_then(|r| Some((r, r.by.of(&b.id)?)));
    let mut out = Places {
        at: Vec::new(),
        strength: Vec::new(),
        long: Vec::new(),
        free: b.free_mm.iter().map(|f| [f[0].0, f[1].0]).collect(),
    };
    for (i, j) in b.places(false) {
        let of = |rows: &[Vec<Real>], k: f64| -> Vec<f64> {
            rows.iter().map(|r| k * (r[i].0 + r[j].0) / 2.0).collect()
        };
        let (n, m, side) = (of(&b.n, -1e3), of(&b.my, 1e6), of(&b.mz, 1e6));
        let (v, w, t) = (of(&b.vz, 1e3), of(&b.vy, 1e3), of(&b.t, 1e6));
        // `by` is what the roof does then, and `long` the part of it that acts long.
        let act = |f: &Vec<f64>, lasts: bool, by: Option<&Ranges>, long: Option<&Ranges>| -> Act {
            let range = |rows: &[f64], f: &Vec<f64>| {
                let (most, least) = ends.under(std::slice::from_ref(f), rows);
                [least, most]
            };
            let more = |r: [f64; 2], of: Option<&Vec<[Real; 2]>>, k: f64| {
                let by = of.map_or([0.0; 2], |of| added(of, (i, j), k));
                [r[0] + by[0], r[1] + by[1]]
            };
            let part: Vec<f64> = match lasts {
                true => f.clone(),
                false => f.iter().zip(&ends.shares).map(|(f, s)| f * s).collect(),
            };
            let largest = |r: [f64; 2]| r[0].abs().max(r[1].abs());
            let shear = [
                more(range(&v, f), by.map(|r| &r.vz), 1e3),
                more(range(&w, f), by.map(|r| &r.vy), 1e3),
            ];
            Act {
                lasts,
                n: more(range(&n, f), by.map(|r| &r.n), -1e3),
                m: more(range(&m, f), by.map(|r| &r.my), 1e6),
                side: more(range(&side, f), by.map(|r| &r.mz), 1e6),
                v: shear.map(largest),
                twist: largest(more(range(&t, f), by.map(|r| &r.t), 1e6)),
                n_long: more(range(&n, &part), long.map(|r| &r.n), -1e3)[1].max(0.0),
                m_long: largest(more(range(&m, &part), long.map(|r| &r.my), 1e6)),
                side_long: largest(more(range(&side, &part), long.map(|r| &r.mz), 1e6)),
            }
        };
        out.at.push(b.at_mm[i].0);
        let lasts = own.map(|o| &o.1.lasts);
        let strength = ends.strength.iter().zip(&ends.strength_long);
        let strength = strength.map(|(f, long)| {
            let all = own.map(|o| if *long { &o.1.lasts } else { &o.1.all });
            act(f, *long, all, lasts)
        });
        // The wind has lifted the roof.
        let up = own.map(|(r, b)| act(&r.rest, false, Some(&b.lifts), None));
        out.strength.push(strength.chain(up).collect());
        let long = own.map(|o| &o.1.long);
        let long = ends.long.iter().map(|f| act(f, true, long, long));
        out.long.push(long.collect());
    }
    out
}

pub(crate) struct Judge<'a> {
    pub model: &'a Project,
    pub norms: &'static dyn NormPackage,
    pub design: &'a Design,
}

impl Judge<'_> {
    pub fn made(&self, concrete: &str, lasts: bool, upright: bool) -> Option<Made> {
        let (c, r) = (
            self.norms.concrete(concrete)?,
            self.norms.rebar(&self.design.steel.class)?,
        );
        let s = self.norms.sections();
        let weaker = if lasts { s.long } else { 1.0 } * if upright { s.upright } else { 1.0 };
        Some(Made {
            rb: c.rb_mpa * weaker,
            bend: s.eps_b1_red,
            even: s.eps_b0,
            edge: s.eps_b2,
            rs: r.rs_mpa,
            rsc: if lasts {
                r.rsc_long_mpa
            } else {
                r.rsc_short_mpa
            },
            es: r.es_mpa,
            stretch: s.eps_s,
        })
    }

    pub fn details(&self) -> &'static Details {
        self.norms.details()
    }

    pub fn size(&self, id: &SecId) -> Option<[f64; 2]> {
        let s = self.model.lib.sections.iter().find(|s| &s.id == id)?;
        Some([s.b_mm.0 as f64, s.h_mm.0 as f64])
    }

    pub fn concrete(&self, id: &MatId) -> Option<&str> {
        let m = self.model.lib.materials.iter().find(|m| &m.id == id)?;
        Some(m.norm_class.as_str())
    }

    pub fn tie(&self) -> f64 {
        self.design.steel.ties.d_mm as f64
    }

    /// The largest share of a shear force `v` that a section takes: the strip between two cracks,
    /// and the weakest of many cracks.
    #[allow(clippy::too_many_arguments)]
    fn sheared(
        &self,
        concrete: &str,
        b: f64,
        h0: f64,
        v: f64,
        along: f64,
        lasts: bool,
        step: f64,
    ) -> f64 {
        let legs = if b < self.details().frame.four_legs_mm {
            2.0
        } else {
            4.0
        };
        self.torn_with(concrete, [b, h0], v, along, lasts, (legs, step))
    }

    /// The same of a body nothing presses along under what acts long, with so many legs of
    /// stirrups a `step` apart.
    pub fn torn(&self, concrete: &str, web: [f64; 2], v: f64, ties: (f64, f64)) -> f64 {
        self.torn_with(concrete, web, v, 0.0, true, ties)
    }

    fn torn_with(
        &self,
        concrete: &str,
        [b, h0]: [f64; 2],
        v: f64,
        along: f64,
        lasts: bool,
        (legs, step): (f64, f64),
    ) -> f64 {
        let Some(c) = self.norms.concrete(concrete) else {
            return f64::INFINITY;
        };
        let s = self.norms.sections();
        let by = &s.shear;
        let k = if lasts { s.long } else { 1.0 };
        let (rb, rbt) = (c.rb_mpa * k, c.rbt_mpa * k);
        let share = along / rb;
        let helped = match along {
            a if a < 0.0 => (1.0 + a / (by.tension * rbt)).max(0.0),
            _ if share <= by.rise => 1.0 + share,
            _ if share <= by.fall => 1.0 + by.rise,
            _ => ((1.0 + by.rise) * (1.0 - share) / (1.0 - by.fall)).max(0.0),
        };
        let steel = self.design.steel.ties.mpa.0 * legs * area(self.design.steel.ties.d_mm) / step;
        let steel = if steel < by.counted * rbt * b {
            0.0
        } else {
            steel
        };
        let mut weakest = f64::INFINITY;
        for i in 0..=60 {
            let c = h0 * (by.from + (by.to - by.from) * f64::from(i) / 60.0);
            let concrete = (by.concrete * h0 / c).clamp(by.least, by.most) * rbt * b * h0 * helped;
            weakest = weakest.min(concrete + by.stirrups * steel * c);
        }
        v / weakest.min(by.strip * rb * b * h0 * helped).max(1.0)
    }
}

fn found(code: Code, id: &str, detail: String, data: Value) -> Issue {
    let mut issue = Issue::new(code, vec![id.to_string()], &[("detail", detail)]);
    for (k, v) in data.as_object().into_iter().flatten() {
        issue = issue.with_data(k, v.clone());
    }
    issue
}

pub(crate) fn over(id: &str, check: &str, text: &str, times: f64) -> Issue {
    let pct = (times * 100.0).ceil();
    let detail = text.replace("{pct}", &num(pct));
    found(
        Code::UtilOver,
        id,
        detail,
        json!({"check": check, "used": pct / 100.0}),
    )
}

pub(crate) fn broken(id: &str, rule: &str, text: &str, has: f64, needs: f64) -> Issue {
    let round = |v: f64| (v * 100.0).round() / 100.0;
    let detail = text
        .replace("{has}", &num(round(has)))
        .replace("{needs}", &num(round(needs)));
    let data = json!({"rule": rule, "has": round(has), "needs": round(needs)});
    found(Code::DetailingViolation, id, detail, data)
}

/// How much wider than the design `says` a crack may be found. A little more of a moment than what
/// opens it makes it at once a third as wide as it may be, and there a part that bends by a fifth
/// more has a crack two thirds wider.
pub(crate) fn said_crack(says: f64) -> [f64; 2] {
    [
        (0.35 - says).max(0.65 * says + 0.05).max(0.15),
        f64::INFINITY,
    ]
}

/// What the design says is used of a part, where the second count finds more, or less, by so much
/// as two ways to reckon do not make.
pub(crate) fn said(id: &str, check: &str, says: f64, has: f64, apart: [f64; 2]) -> Option<Issue> {
    let [more, less] = apart;
    let off = has > says + more + 1e-6 || says > has + less;
    off.then(|| {
        let pct = |v: f64| (v.min(99.0) * 100.0).round();
        let issue = broken(id, "said", &texts().said, pct(says), pct(has));
        issue.with_data("check", json!(check))
    })
}

/// How many times the forces a part is asked for it can carry, found by halving: `most` when it
/// carries them so many times.
fn carries(most: f64, holds: impl Fn(f64) -> bool) -> f64 {
    if holds(most) {
        return most;
    }
    let (mut lo, mut hi) = (0.0, most);
    for _ in 0..10 {
        let mid = (lo + hi) / 2.0;
        (lo, hi) = if holds(mid) { (mid, hi) } else { (lo, mid) };
    }
    lo
}

/// How many times the forces a part has to carry at the least for no more of it to be used than
/// the design says.
fn enough(says: f64) -> f64 {
    (1.0 / (says + SAID[0])).max(1.0)
}

/// How much of the strength of a column with the bars `rods` is used at all its places, or at one
/// of them, where it may have fewer than `all` that make it stiff from its foot to its head; so
/// little as `1 / most` is not looked for. `edge` is from its face to the middle of its outer bars.
pub(crate) fn bent(
    j: &Judge,
    ([x, y], edge, concrete): ([f64; 2], f64, &str),
    (rods, all): (&[Rod], &[Rod]),
    p: &Places,
    length: f64,
    (only, most): (Option<usize>, f64),
) -> f64 {
    let r = j.details();
    let steel: f64 = rods.iter().map(|q| q.2).sum();
    let of = j.norms.rebar(&j.design.steel.class);
    let (rs, es) = of.map_or((1.0, 0.0), |s| (s.rs_mpa, s.es_mpa));
    let modulus = j.norms.concrete(concrete).map_or(0.0, |c| c.eb_mpa);
    // A moment grows as the column bends under the thrust (8.1.15).
    let grown = |k: usize, m: f64, n: f64, long: [f64; 2], height: f64| -> f64 {
        if n <= 0.0 {
            return m;
        }
        let (along, across) = if k == 1 { (y, x) } else { (x, y) };
        let e = (m / n)
            .max(height / r.aside.height)
            .max(along / r.aside.depth)
            .max(r.aside.mm);
        let arm = along - 2.0 * edge;
        let far = |q: &Rod| if k == 1 { q.1 } else { q.0 };
        let own: f64 = all.iter().map(|q| q.2 * far(q) * far(q)).sum();
        let phi = 1.0 + (long[1] + long[0] * arm / 2.0) / (n * (e + arm / 2.0));
        let k = r.sway.kb
            / (phi.min(r.sway.long_most)
                * (r.sway.add + (e / along).clamp(r.sway.least, r.sway.most)));
        let stiff = k * modulus * across * along * along * along / 12.0 + r.sway.ks * es * own;
        let l0 = r.height.share * height;
        let euler = core::f64::consts::PI * core::f64::consts::PI * stiff / l0 / l0;
        match n < euler {
            true => n * e / (1.0 - n / euler),
            false => f64::INFINITY,
        }
    };
    // Which forces use the column the most, by a line between a thrust alone and moments alone;
    // the first few are looked at closely.
    let mut worst: Vec<(f64, bool, [f64; 3])> = Vec::new();
    for (i, (at, acts)) in p.at.iter().zip(&p.strength).enumerate() {
        if only.is_some_and(|o| o != i) {
            continue;
        }
        let height = p.storey(*at, length);
        for a in acts {
            for n in a.n {
                let largest = |r: [f64; 2]| r[0].abs().max(r[1].abs());
                let mx = grown(1, largest(a.m), n, [a.n_long, a.m_long], height);
                let my = grown(0, largest(a.side), n, [a.n_long, a.side_long], height);
                let made = j.made(concrete, a.lasts, true);
                let crush = made.map_or(1.0, |m| m.rb) * x * y;
                let helps = |s: f64| {
                    steel / 2.0 * rs * (s - 2.0 * edge)
                        + 0.4 * s * n.max(0.0) * (1.0 - n / crush).max(0.0)
                };
                worst.push((mx / helps(y) + my / helps(x), a.lasts, [n, mx, my]));
            }
        }
    }
    worst.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut used = most;
    for (_, lasts, [n, mx, my]) in worst.iter().take(4) {
        let Some(made) = j.made(concrete, *lasts, true) else {
            continue;
        };
        let cells = Cells {
            b: x,
            h: y,
            rods,
            made,
        };
        used = used.min(carries(most, |k| cells.holds(n * k, mx * k, my * k)));
    }
    1.0 / used.max(1e-6)
}

impl Places {
    /// How high the storey of a column `length` long is at `at`: from the middle of a beam to the
    /// middle of the next.
    fn storey(&self, at: f64, length: f64) -> f64 {
        let i = self.free.iter().position(|f| at <= f[1]);
        let i = i.unwrap_or(self.free.len() - 1);
        let low = match i > 0 {
            true => (self.free[i - 1][1] + self.free[i][0]) / 2.0,
            false => 0.0,
        };
        let next = self.free.get(i + 1);
        next.map_or(length, |n| (self.free[i][1] + n[0]) / 2.0) - low
    }
}

/// A column against its forces and the rules for its bars.
fn column(j: &Judge, c: &ColumnBars, forces: Option<&Places>) -> Vec<Issue> {
    let t = texts();
    let mut out = Vec::new();
    let id = c.id.as_str();
    let Some(post) = j.model.structure.columns.iter().find(|q| q.id == c.id) else {
        return out;
    };
    let (Some([b, h]), Some(concrete)) = (j.size(&post.section), j.concrete(&post.material)) else {
        return out;
    };
    let [x, y] = if post.rotation_deg == 90 {
        [h, b]
    } else {
        [b, h]
    };
    let d = c.bars.d_mm as f64;
    let r = j.details();
    let edge = c.cover_mm as f64 + j.tie() + d / 2.0;
    out.extend(covered(j, id, &[c.cover_mm]));
    // As many at every side.
    if c.bars.n < 4 || !c.bars.n.is_multiple_of(4) {
        let needs = f64::from(c.bars.n.div_ceil(4).max(1) * 4);
        out.push(broken(id, "missing", &t.missing, c.bars.n.into(), needs));
        return out;
    }
    let side = c.bars.n / 4 + 1;
    let between = |s: f64| (s - 2.0 * edge) / f64::from(side - 1);
    let gap = between(x).min(between(y)) - d;
    if gap < r.gap.upright.max(d) {
        out.push(broken(id, "gap", &t.gap, gap, r.gap.upright.max(d)));
    }
    let far = between(x).max(between(y));
    if far > r.far.across_mm {
        out.push(broken(id, "far", &t.far, far, r.far.across_mm));
    }
    if d < r.frame.column_mm {
        out.push(broken(id, "thin", &t.thin, d, r.frame.column_mm));
    }
    let tie = (r.tie.share * d).max(r.tie.least_mm);
    if j.tie() < tie {
        out.push(broken(id, "thin", &t.thin, j.tie(), tie));
    }
    let steel = f64::from(c.bars.n) * area(c.bars.d_mm);
    let whole = steel / (x * y);
    if whole > MOST_COLUMN {
        let detail = t
            .most
            .replace("{pct}", &num((whole * 1000.0).round() / 10.0));
        out.push(found(
            Code::RebarOverMax,
            id,
            detail,
            json!({"pct": whole * 100.0}),
        ));
    }
    // Of its highest storey.
    let length = (post.top_z_mm.0 - post.bottom_z_mm.0) as f64;
    let high = |p: &Places| {
        let of = p.free.iter().map(|f| p.storey(f[1], length));
        of.fold(0.0f64, f64::max)
    };
    let slender = forces.map_or(c.slender.0, |p| {
        r.height.share * high(p) / (x.min(y) / 12f64.sqrt())
    });
    if slender > r.slender.column {
        let detail = t.slender.replace("{has}", &num(slender.round()));
        let detail = detail.replace("{needs}", &num(r.slender.column));
        out.push(found(
            Code::SlendernessOver,
            id,
            detail,
            json!({"slender": slender.round()}),
        ));
    }
    let least = r.least.all_round * r.least.at(slender) / 100.0;
    if whole < least {
        out.push(broken(id, "least", &t.least, whole * 100.0, least * 100.0));
    }
    let face = f64::from(side) * area(c.bars.d_mm) / (x * y) * 100.0;
    let step = match face > r.held.heavy_pct {
        true => (r.held.heavy_bars * d).min(r.held.heavy_mm),
        false => (r.held.bars * d).min(r.held.mm),
    };
    if c.step_mm as f64 > step {
        out.push(broken(id, "step", &t.step, c.step_mm as f64, step));
    }
    if c.dense_mm as f64 > (r.frame.lap_bars * d).max(100.0) {
        out.push(broken(
            id,
            "step",
            &t.step,
            c.dense_mm as f64,
            r.frame.lap_bars * d,
        ));
    }
    let Some(p) = forces else {
        return out;
    };
    let mut rods: Vec<Rod> = Vec::new();
    for i in 0..side {
        for k in 0..side {
            if i % (side - 1) == 0 || k % (side - 1) == 0 {
                let at = |s: f64, i: u32| -s / 2.0 + edge + between(s) * f64::from(i);
                rods.push((at(x, i), at(y, k), area(c.bars.d_mm)));
            }
        }
    }
    let says = enough(c.used.0);
    let of = ([x, y], edge, concrete);
    let used = bent(j, of, (&rods, &rods), p, length, (None, says));
    if used > 1.0 + APART {
        out.push(over(id, "strength", &t.strength, used));
    } else {
        out.extend(said(id, "strength", c.used.0, used, SAID_MORE));
    }
    let mut shear = 0.0f64;
    for a in p.strength.iter().flatten() {
        let along = a.n[0] / (x * y);
        let h0 = x.min(y) - edge;
        let step = c.step_mm as f64;
        let v = a.v[0] + a.v[1];
        shear = shear.max(j.sheared(concrete, x.max(y), h0, v, along, a.lasts, step));
    }
    if shear > 1.0 + APART {
        out.push(over(id, "shear", &t.shear, shear));
    } else {
        out.extend(said(id, "shear", c.shear.0, shear, SAID));
    }
    out
}

/// Whether the concrete over the stirrups is said to be as thick as the code asks for where the
/// part stands.
fn covered(j: &Judge, id: &str, over: &[i64]) -> Option<Issue> {
    let c = &j.details().cover;
    let place = if id.starts_with("ftg") {
        c.ground
    } else {
        c.dry
    };
    let needs = c.over(place, j.tie(), true);
    let has = over.iter().min().map_or(0.0, |v| *v as f64);
    (has < needs).then(|| broken(id, "cover", &texts().cover, has, needs))
}

/// A face of a beam: the two bars in its corners and those between them.
#[derive(Clone, Copy)]
pub(crate) struct Face {
    pub corner: i64,
    pub more: Option<MoreBars>,
    /// The concrete over its stirrups.
    pub over: f64,
    /// How much deeper its second row is.
    pub row: f64,
}

/// The rows of a face from its edge: how far each lies and the bars of it.
pub(crate) struct Rows {
    rows: Vec<(f64, Vec<(f64, f64)>)>,
    pub steel: f64,
    /// From the edge to the middle of the bars.
    pub a: f64,
    /// The thickness of equal bars concrete holds as well as these.
    d: f64,
}

impl Face {
    /// `gap` is the least between two bars. Where they do not fit: the clear way between two of
    /// them, and what it has to be.
    pub fn rows(&self, b: f64, beside: f64, tie: f64, gap: f64) -> Result<Rows, [f64; 2]> {
        let fits = |has: f64, needs: f64| match has < needs - 1e-9 {
            true => Err([has, needs]),
            false => Ok(()),
        };
        let c = self.corner as f64;
        let side = beside + tie;
        let half = b / 2.0 - side - c / 2.0;
        let mut first = vec![(-half, area(self.corner)), (half, area(self.corner))];
        let edge = self.over + tie;
        let mut rows = Vec::new();
        let (mut nd, mut ndd) = (2.0 * c, 2.0 * c * c);
        fits(2.0 * half - c, gap.max(c))?;
        if let Some(m) = self.more {
            let d = m.d_mm as f64;
            (nd, ndd) = (nd + f64::from(m.n) * d, ndd + f64::from(m.n) * d * d);
            let k = m.n - m.second.min(m.n);
            if k > 0 {
                // One bar has those in the corners beside it, others have each other as well.
                let next = if k == 1 { c } else { c.max(d) };
                let clear = 2.0 * half / f64::from(k + 1) - (next + d) / 2.0;
                fits(clear, gap.max(c).max(d))?;
            }
            for i in 1..=k {
                let x = -half + 2.0 * half * f64::from(i) / f64::from(k + 1);
                first.push((x, area(m.d_mm)));
            }
            if m.second > 0 {
                let half = b / 2.0 - side - d / 2.0;
                let apart = 2.0 * half / f64::from(m.second.max(2) - 1);
                fits((apart - d).min(self.row - c.max(d)), gap.max(d))?;
                let x = |i: u32| match m.second {
                    1 => 0.0,
                    _ => -half + apart * f64::from(i),
                };
                let row = (0..m.second).map(|i| (x(i), area(m.d_mm)));
                rows.push((edge + self.row + d / 2.0, row.collect()));
            }
        }
        rows.insert(0, (edge + c / 2.0, first));
        let all = || {
            rows.iter()
                .flat_map(|(y, r)| r.iter().map(move |q| (*y, q.1)))
        };
        let steel: f64 = all().map(|q| q.1).sum();
        let a = all().map(|(y, s)| y * s).sum::<f64>() / steel;
        Ok(Rows {
            rows,
            steel,
            a,
            d: ndd / nd,
        })
    }
}

/// A beam of a line against its forces and the rules for its bars.
fn span(j: &Judge, l: &LineBars, i: usize, forces: Option<&Places>) -> Vec<Issue> {
    let t = texts();
    let mut out = Vec::new();
    let s: &SpanBars = &l.spans[i];
    let id = s.id.as_str();
    let frame = &j.model.structure;
    let beam = frame.beams.iter().find(|b| b.id.as_str() == id);
    let grade = frame.footings.iter().find(|f| f.id.as_str() == id);
    let of = match (beam, grade) {
        (Some(b), _) => (Some(&b.section), &b.material),
        (_, Some(f)) => (f.section.as_ref(), &f.material),
        _ => return out,
    };
    let (Some([b, h]), Some(concrete)) = (of.0.and_then(|s| j.size(s)), j.concrete(of.1)) else {
        return out;
    };
    let r = j.details();
    let tie = j.tie();
    let bottom = Face {
        corner: l.bottom_d_mm,
        more: s.more,
        over: l.under_mm as f64,
        row: l.row_mm as f64,
    };
    let top = |k: usize| Face {
        corner: l.top_d_mm,
        more: l.supports[i + k].more,
        over: l.over_mm as f64,
        row: l.row_mm as f64,
    };
    let faces = [
        (bottom, r.gap.bottom),
        (top(0), r.gap.top),
        (top(1), r.gap.top),
    ];
    let beside = l.beside_mm as f64;
    out.extend(covered(j, id, &[l.over_mm, l.under_mm, l.beside_mm]));
    let mut rows = Vec::new();
    for (f, gap) in &faces {
        let q = match f.rows(b, beside, tie, *gap) {
            Ok(q) => q,
            Err([has, needs]) => {
                out.push(broken(id, "gap", &t.gap, has, needs));
                return out;
            }
        };
        let share = q.steel / (b * (h - q.a));
        if share > MOST_FACE {
            let detail = t
                .most
                .replace("{pct}", &num((share * 1000.0).round() / 10.0));
            out.push(found(
                Code::RebarOverMax,
                id,
                detail,
                json!({"pct": share * 100.0}),
            ));
        }
        // Its bars lie in the round corners of the stirrups, a little deeper than against their legs.
        let round = q.steel / (b * (h - q.a - IN_CORNER));
        if round * 100.0 < r.least.stocky_pct {
            out.push(broken(
                id,
                "least",
                &t.least,
                round * 100.0,
                r.least.stocky_pct,
            ));
        }
        let least = if h >= r.frame.beam_h_mm {
            r.frame.beam_mm
        } else {
            10.0
        };
        if (f.corner as f64) < least {
            out.push(broken(id, "thin", &t.thin, f.corner as f64, least));
        }
        rows.push(q);
    }
    let a = rows.iter().map(|q| q.a).fold(0.0f64, f64::max);
    let h0 = h - a;
    if s.ties.between_mm as f64 > (r.step.plain_depths * h0).min(r.step.plain_mm) {
        let most = (r.step.plain_depths * h0).min(r.step.plain_mm);
        out.push(broken(id, "step", &t.step, s.ties.between_mm as f64, most));
    }
    // Bars over a support go on until concrete holds all of their strength.
    let strengths = (
        j.norms.concrete(concrete),
        j.norms.rebar(&j.design.steel.class),
    );
    if let (Some(c), Some(steel)) = strengths {
        for k in 0..2 {
            let over = &l.supports[i + k];
            let Some(m) = over.more else { continue };
            let whole = r.whole_length(m.d_mm as f64, true, steel.rs_mpa, c.rbt_mpa);
            let half = forces.map_or(f64::INFINITY, |p| (p.free[0][1] - p.free[0][0]) / 2.0);
            if over.reach_mm.0 < whole.min(half) - 1.0 {
                out.push(broken(id, "reach", &t.reach, over.reach_mm.0, whole));
            }
        }
    }
    let Some(p) = forces else {
        return out;
    };
    let (from, to) = (p.free[0][0], p.free[p.free.len() - 1][1]);
    let middle = (from + to) / 2.0;
    let rods = |f: &Rows, up: bool| -> Vec<Rod> {
        let put = |(deep, row): &(f64, Vec<(f64, f64)>)| -> Vec<Rod> {
            let y = if up { h / 2.0 - deep } else { deep - h / 2.0 };
            row.iter().map(|(x, s)| (*x, y, *s)).collect()
        };
        f.rows.iter().flat_map(put).collect()
    };
    let mut used = 1.0f64;
    let mut crack = 0.0f64;
    let says = [s.bottom.as_ref(), s.top[0].as_ref(), s.top[1].as_ref()];
    let near = |x: f64| (x - from).min(to - x) < s.ties.zone_mm.0;
    let step = |x: f64| {
        if near(x) {
            s.ties.near_mm
        } else {
            s.ties.between_mm
        }
    };
    // What part of the moment that twists a beam until a crack winds round it `t` is, at a place
    // of it and at a face so wide and so deep, with so much steel at it and one leg of the
    // stirrups there (8.1.38 of SP 63).
    let twisted = |t: f64, x: f64, [wide, deep]: [f64; 2], steel: f64| -> f64 {
        let own = j.norms.rebar(&j.design.steel.class);
        let along = own.map_or(0.0, |s| s.rs_mpa) * steel;
        let ties = &j.design.steel.ties;
        let across = ties.mpa.0 * area(ties.d_mm) / step(x) as f64 * wide;
        let (across, along) = (across.min(1.5 * along), along.min(2.0 * across));
        let holds = (across * wide / (2.0 * deep + wide) + along / 2.0) * deep;
        t / holds.max(1.0)
    };
    // The bottom all along, and the top in each half.
    for (k, q) in rows.iter().enumerate() {
        let up = k > 0;
        let here = |x: f64| k == 0 || (x <= middle) == (k == 1);
        let mut all = rods(q, up);
        all.extend(rods(&rows[if up { 0 } else { 1 }], !up));
        let says = says[k].map_or([0.0; 2], |u| [u.used.0, u.crack.0]);
        let most = enough(says[0]);
        let mut carried = most;
        let pulls = |a: &Act| if up { -a.m[0] } else { a.m[1] };
        for lasts in [false, true] {
            let acts = p.at.iter().zip(&p.strength).filter(|(x, _)| here(**x));
            let acts = acts.flat_map(|(x, a)| a.iter().map(|a| (*x, a)));
            let acts = acts.filter(|(_, a)| a.lasts == lasts);
            // A push aside counts as well: by the width of the beam, as its height does.
            let asks = |a: &Act| pulls(a) / h + a.side[0].abs().max(a.side[1].abs()) / b;
            let acts = acts.filter(|(_, a)| pulls(a) > 0.0);
            let Some((at, a)) = acts.max_by(|p, q| asks(p.1).total_cmp(&asks(q.1))) else {
                continue;
            };
            let (m, Some(made)) = (pulls(a), j.made(concrete, lasts, false)) else {
                continue;
            };
            if m <= 0.0 {
                continue;
            }
            let cells = Cells {
                b,
                h,
                rods: &all,
                made,
            };
            let m = if up { -m } else { m };
            let side = a.side[0].abs().max(a.side[1].abs());
            // The same bars hold what twists the beam: the two shares lie on a circle.
            let part = twisted(a.twist, at, [b, h], q.steel);
            let left = (1.0 - part * part).max(1e-6).sqrt();
            for n in a.n {
                let holds = |k: f64| cells.holds(n * k / left, m * k / left, side * k / left);
                carried = carried.min(carries(most, holds));
            }
        }
        used = used.min(carried);
        if carried > 1.0 / (1.0 + APART) {
            out.extend(said(id, "strength", says[0], 1.0 / carried, SAID_MORE));
        }
        // The crack after long, of a section under a moment alone (8.2.15). What bends it aside
        // pulls at the bars of one side, and so at the one in the corner too.
        let [low, high] = [l.bottom_d_mm, l.top_d_mm].map(area);
        let across = b - beside - tie - l.top_d_mm.max(l.bottom_d_mm) as f64 / 2.0;
        let aside = q.steel * (h - q.a) / ((low + high) * across);
        let both = |a: &Act| match pulls(a) {
            m if m > 0.0 => m + aside * a.side[0].abs().max(a.side[1].abs()),
            _ => 0.0,
        };
        let long = p.at.iter().zip(&p.long).filter(|(x, _)| here(**x));
        let m = long.flat_map(|(_, a)| a).map(both).fold(0.0f64, f64::max);
        let opens = j.cracked(concrete, [b, h], q, m);
        crack = crack.max(opens);
        if opens <= 1.0 + 2.0 * APART {
            out.extend(said(id, "crack", says[1], opens, said_crack(says[1])));
        }
    }
    if 1.0 / used > 1.0 + APART {
        out.push(over(id, "strength", &t.strength, 1.0 / used));
    }
    if crack > 1.0 + 2.0 * APART {
        out.push(over(id, "crack", &t.crack, crack));
    }
    let mut shear = 0.0f64;
    // Where concrete alone does not carry the shear, stirrups stand closer.
    let close = (r.step.needed_depths * h0).min(r.step.needed_mm);
    let mut wide = 0i64;
    for (x, acts) in p.at.iter().zip(&p.strength) {
        let step = step(*x);
        for a in acts {
            let along = a.n[0] / (b * h);
            let [up, aside] = a.v;
            let sheared = |step: f64| j.sheared(concrete, b, h0, up, along, a.lasts, step);
            // Aside its stirrups have two legs, the upper one and the lower one.
            let level = |step: f64| {
                let web = [
                    h,
                    b - beside - tie - l.top_d_mm.max(l.bottom_d_mm) as f64 / 2.0,
                ];
                j.torn_with(concrete, web, aside, along, a.lasts, (2.0, step))
            };
            let [top, bottom] = [l.top_d_mm, l.bottom_d_mm].map(area);
            let beside = twisted(a.twist, *x, [h, b], top + bottom);
            let over = twisted(a.twist, *x, [b, h], 2.0 * top.min(bottom));
            let (v, w) = (sheared(step as f64), level(step as f64));
            shear = shear.max((v * v + w * w).sqrt() + beside).max(w + over);
            if step as f64 > close && sheared(f64::INFINITY) > 1.0 + APART {
                wide = wide.max(step);
            }
        }
    }
    if shear > 1.0 + APART {
        out.push(over(id, "shear", &t.shear, shear));
    } else {
        out.extend(said(id, "shear", s.ties.used.0, shear, SAID));
    }
    if wide > 0 {
        out.push(broken(id, "step", &t.step, wide as f64, close));
    }
    out
}

impl Judge<'_> {
    /// How wide a crack opens after long at the bars `q` of a beam under a moment `m`, against
    /// what the norms allow: the formulas of 8.2.15 to 8.2.18 for a rectangle with bars at one
    /// face.
    fn cracked(&self, concrete: &str, size: [f64; 2], q: &Rows, m: f64) -> f64 {
        self.cracks(concrete, size, [q.steel, q.a, q.d], m)
    }

    /// The same for bars of so much steel, their middle so far from the face, as thick as this.
    pub fn cracks(&self, concrete: &str, [b, h]: [f64; 2], bars: [f64; 3], m: f64) -> f64 {
        let [steel, a, d] = bars;
        let (Some(c), Some(s)) = (
            self.norms.concrete(concrete),
            self.norms.rebar(&self.design.steel.class),
        ) else {
            return f64::INFINITY;
        };
        let k = &self.details().crack;
        let opens = c.rbt_n_mpa * k.plastic * b * h * h / 6.0;
        if m <= opens {
            return 0.0;
        }
        let h0 = h - a;
        let to = s.es_mpa * self.norms.sections().eps_b1_red / c.rb_n_mpa * steel / (b * h0);
        let x = h0 * ((to * (to + 2.0)).sqrt() - to);
        let stress = m / (steel * (h0 - x / 3.0));
        let deep = (k.zone * h / 2.0).max(k.covers * a).min(k.half * h);
        let apart = (k.between * b * deep / steel * d)
            .clamp(
                (k.least_bars * d).max(k.least_mm),
                k.most_mm.max(k.least_bars * d),
            )
            .min(
                (k.most_bars * d)
                    .min(k.most_mm)
                    .max((k.least_bars * d).max(k.least_mm)),
            );
        let helped = 1.0 - k.relief * opens / m;
        k.long * k.ribbed * k.bent * helped * stress / s.es_mpa * apart / k.long_mm
    }
}

/// What a design is judged with; none when it is not of the house and the rules of now.
pub(crate) fn judge<'a>(ctx: &CheckCtx<'a>, d: &'a Design) -> Option<Judge<'a>> {
    let norms = ctx.norms?;
    let now = scheme_hash(ctx.model, norms.hash()).ok();
    // The numbers of now, and the roof as it stands: the bars hold what its feet do.
    let roof = d.roof.as_ref().map(|r| &r.frame);
    let rules = ctx
        .design_rules
        .is_none_or(|r| r == &d.rules_hash && roof == ctx.roof_now);
    let known = ctx.forces.is_none() || roof == ctx.brought.map(|b| &b.roof);
    // Every line has a support at both ends of each of its spans.
    let whole = |l: &LineBars| l.supports.len() == l.spans.len() + 1;
    let known = known && d.lines.iter().all(whole);
    (now.as_ref() == Some(&d.scheme_hash) && rules && known).then_some(Judge {
        model: ctx.model,
        norms,
        design: d,
    })
}

/// The stairs, the parapets and the floor on the ground that the design has nothing of.
fn unlaid<'a>(p: &'a Project, d: &Design) -> Vec<&'a str> {
    let stairs = p
        .arch
        .stairs
        .iter()
        .filter(|s| !d.flights.iter().any(|f| f.id == s.id));
    let guards = p.arch.walls.iter().filter(|w| {
        let known = d.parapets.iter().any(|q| q.id == w.id);
        !known && sikkatu_model::terrace::parapet_of(p, w).is_some()
    });
    let mut out: Vec<&str> = stairs.map(|s| s.id.as_str()).collect();
    out.extend(guards.map(|w| w.id.as_str()));
    // A house on a raft walks on that one.
    let s = &p.structure;
    let raft = s.footings.iter().any(|f| f.kind == FootingKind::Raft);
    let low = p.levels.iter().min_by_key(|l| l.elevation_mm.0);
    out.extend(
        low.filter(|l| {
            let walked = p.arch.spaces.iter().any(|r| r.level == l.id);
            let slab = s.slabs.iter().any(|q| q.level == l.id);
            walked && !slab && !raft && !s.footings.is_empty() && d.ground.is_none()
        })
        .map(|l| l.id.as_str()),
    );
    out
}

fn issues(ctx: &CheckCtx, d: &Design) -> Vec<Issue> {
    let Some(norms) = ctx.norms else {
        return Vec::new();
    };
    let Some(judge) = judge(ctx, d) else {
        return vec![Issue::new(Code::StaleDesign, Vec::new(), &[])];
    };
    let ends = ctx
        .forces
        .and_then(|f| Ends::new(&ctx.model.loads.cases, &f.rows, norms));
    let roof = Lifted::of(ctx);
    let of = |f: &Forces, id: &str| -> Option<Places> {
        let bar = f.bars.iter().find(|b| b.id == id)?;
        Some(places(bar, ends.as_ref()?, roof.as_ref())).filter(|p| !p.free.is_empty())
    };
    let forces = |id: &str| ctx.forces.and_then(|f| of(f, id));
    let mut out = Vec::new();
    for c in &d.columns {
        out.extend(column(&judge, c, forces(c.id.as_str()).as_ref()));
    }
    for l in &d.lines {
        for (i, s) in l.spans.iter().enumerate() {
            out.extend(span(&judge, l, i, forces(&s.id).as_ref()));
        }
    }
    // A part of the frame without bars has none of the least there must be.
    let s = &ctx.model.structure;
    let beams = s.beams.iter().map(|b| b.id.as_str());
    let grade = |f: &&Footing| f.kind == FootingKind::GradeBeam;
    let grade = s.footings.iter().filter(grade).map(|f| f.id.as_str());
    let bare = beams.chain(grade).filter(|id| d.beam(id).is_none());
    let columns = s.columns.iter().map(|c| c.id.as_str());
    let has = |id: &&str| d.columns.iter().any(|c| c.id.as_str() == *id);
    let bare = bare.chain(columns.filter(|id| !has(id)));
    let (t, least) = (texts(), norms.details().least.stocky_pct);
    out.extend(bare.map(|id| broken(id, "least", &t.least, 0.0, least)));
    let loads = ctx.forces.zip(ends.as_ref());
    let loads: Option<Loads> = loads.map(|(f, ends)| (f, ends, roof.as_ref()));
    out.extend(crate::slabs::slabs(&judge, loads));
    out.extend(crate::caps::caps(&judge, loads));
    let slabs = s.slabs.iter().map(|q| q.id.as_str());
    let rafts = s.footings.iter().filter(|f| f.kind == FootingKind::Raft);
    let bare = slabs.chain(rafts.map(|f| f.id.as_str()));
    let bare = bare.filter(|id| d.slab(id).is_none());
    let bare = bare.chain(unlaid(ctx.model, d));
    out.extend(bare.map(|id| broken(id, "least", &t.least, 0.0, least)));
    // Where every bar has its place the check `bars` looks at them there.
    let none = ctx.rebar.is_none();
    for w in none.then(|| joints(ctx.model, d)).into_iter().flatten() {
        let text = t.joint.replace("{other}", &w.b);
        let mut issue = broken(&w.a, "joint", &text, 0.0, w.short);
        issue.ids.push(w.b);
        out.push(issue);
    }
    out
}

/// The check `design`.
pub struct DesignCheck;

impl Check for DesignCheck {
    fn id(&self) -> &'static str {
        DESIGN
    }

    fn scope(&self) -> Scope {
        Scope::Design
    }

    fn codes(&self) -> Vec<Code> {
        vec![
            Code::StaleDesign,
            Code::UtilOver,
            Code::RebarOverMax,
            Code::SlendernessOver,
            Code::DetailingViolation,
        ]
    }

    fn skip(&self, ctx: &CheckCtx) -> Option<&'static str> {
        let s = &ctx.model.structure;
        match s.columns.is_empty() && s.beams.is_empty() {
            true => Some(NO_FRAME),
            false => ctx.design.is_none().then_some(NO_DESIGN),
        }
    }

    fn run(&self, ctx: &CheckCtx) -> CheckReport {
        let mut stats = BTreeMap::new();
        let mut all = Vec::new();
        if let Some(d) = ctx.design {
            all = issues(ctx, d);
            let spans = d.lines.iter().map(|l| l.spans.len()).sum::<usize>();
            let slabs = d.plates.iter().map(|p| p.slabs.len()).sum::<usize>();
            let all = d.columns.len() + spans + slabs + d.flights.len() + d.caps.len();
            stats.insert("reinforced".to_string(), all as f64);
        }
        CheckReport {
            check: DESIGN,
            scope: Scope::Design,
            model_hash: ctx.model.model_hash().ok(),
            issues: all,
            stats,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// In a beam 200 mm wide the corner bars of 12 mm stand 122 mm apart. One bar of 32 mm in the
    /// middle has only them beside it: 61 - 22 = 39 mm on each side, and 32 is needed. Two of
    /// them would have 40.7 - 32 = 8.7 mm between each other.
    #[test]
    fn one_bar_has_only_the_corner_bars_beside_it() {
        let face = |n: u32| Face {
            corner: 12,
            more: Some(MoreBars {
                n,
                d_mm: 32,
                second: 0,
            }),
            over: 25.0,
            row: 0.0,
        };
        assert!(face(1).rows(200.0, 25.0, 8.0, 30.0).is_ok());
        let Err([has, needs]) = face(2).rows(200.0, 25.0, 8.0, 30.0) else {
            panic!("two of them do not fit");
        };
        assert!(
            (has - (122.0 / 3.0 - 32.0)).abs() < 1e-9 && needs == 32.0,
            "{has}"
        );
    }
}
