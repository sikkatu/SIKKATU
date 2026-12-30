// SPDX-License-Identifier: AGPL-3.0-or-later
//! The check of the frame of a roof (PR 5.7). It reads what `roof.run` left in the directory
//! of its run (`sikkatu_model::rafters`) and reckons the same roof another way, without the
//! scheme of bars the frame was chosen by:
//!
//! * the concrete under it gets the weight of the covering with its battens by its area and
//!   that of the members, no more and no less (`equilibrium-error`), and at least the snow; what
//!   the covering and the snow weigh is taken from the data and the norm package, not from the
//!   frame;
//! * every member is a beam over the supports the drawing shows, reckoned by the theorem of
//!   three moments: a rafter under the strip of the roof over it, a hip under the ends of the
//!   jack rafters, a purlin under the rafters that cross it (`util-over`); the straps over the
//!   rafters of a gable hold the wind on its walls;
//! * its members and its joints can be built as they are told: they are held against each other
//!   as bodies ([`crate::carpentry`], `detailing-violation`), and as many of them lie in the frame
//!   as its list has (PR 5.8).
//!
//! A frame made for another roof, or by other numbers than those of now, is `stale-roof`, and
//! none of the rest is judged.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde_json::Value;
use sikkatu_model::lang::{list_sep, num, num2, object, ByLang, TextFile};
use sikkatu_model::rafters::{
    roof_inputs_hash, Brace, FootKind, JointKind, Made, Member, Part, PartKind, RafterKind,
    RoofFrame,
};
use sikkatu_model::roof::{measure, slopes_of};
use sikkatu_model::solid::P3;
use sikkatu_model::{
    Beam, BeamKind, Code, Column, GrdId, Issue, Project, Roof, RoofKind, Sha256Hex,
};
use sikkatu_norms::weights::{weights, G};

use crate::carpentry::{in_concrete, wrong, Kind};
use crate::check::{Check, CheckCtx, CheckReport, Scope};

pub const RAFTERS: &str = "rafters";
/// Why the check does not run: nobody has worked out the frame of the roof, or it is flat and
/// has none.
pub const NO_RAFTERS: &str = "no-rafters";
pub const FLAT_ROOF: &str = "flat-roof";

/// How far the sums may be apart, and the least that is worth a word, kN.
const SUM_OFF: f64 = 0.03;
const SUM_KN: f64 = 1.0;
/// How much more of its strength than all a member may need: the supports of this way do not
/// give, and nothing leans on anything; those of the frame do.
const OVER: f64 = 1.1;
/// How far beside a line in plan a point still lies on it, mm.
const ON_LINE_MM: f64 = 30.0;

/// The numbers of `data/rafters.json` this check needs.
struct Numbers {
    /// The bending strength of a board, of a beam 110 to 130 mm wide, of a wider one.
    bend: [f64; 3],
    snow_share: f64,
    short_share: f64,
    hot: f64,
    steel: f64,
    /// The moments of resistance of the steel profiles by their names, mm3.
    profiles: BTreeMap<String, f64>,
    covering: f64,
    own: f64,
    guards: f64,
    /// A top nearer to the last support than this is only pinned.
    lever: f64,
    wind: f64,
    /// The straps there are: how wide and thick, and what one takes, kN.
    straps: Vec<([f64; 2], f64)>,
}

fn numbers() -> &'static Numbers {
    static N: OnceLock<Numbers> = OnceLock::new();
    N.get_or_init(|| {
        let v: Value = serde_json::from_str(include_str!("../../data/rafters.json"))
            .expect("data/rafters.json is JSON");
        let f = |p: &str| {
            let n = v.pointer(p).and_then(Value::as_f64);
            n.unwrap_or_else(|| panic!("data/rafters.json has {p}"))
        };
        let profiles = v["steel"]["profiles"].as_array().into_iter().flatten();
        let straps = ["timber", "steel"].into_iter();
        let straps = straps.flat_map(|k| v["brace"][k].as_array().into_iter().flatten());
        let strap = |s: &Value| {
            let of = |k: usize| s[k].as_f64().unwrap_or(0.0);
            ([of(0), of(1)], of(2) * f("/brace/mpa") / 1000.0)
        };
        Numbers {
            bend: ["board", "beam", "thick"].map(|k| f(&format!("/timber/bend_mpa/{k}"))),
            snow_share: f("/timber/lasts/snow"),
            short_share: f("/timber/lasts/short"),
            hot: f("/timber/hot"),
            steel: f("/steel/yield_mpa") / f("/steel/gamma_m") * f("/steel/gamma_c"),
            profiles: profiles
                .filter_map(|c| {
                    let w = c["ix"].as_f64()? / (c["h"].as_f64()? / 2.0);
                    Some((c["name"].as_str()?.to_string(), w))
                })
                .collect(),
            covering: f("/loads/covering_gamma"),
            own: f("/loads/own_gamma"),
            guards: f("/loads/guards_deg"),
            lever: f("/layout/lever_mm"),
            wind: f("/wind/gamma"),
            straps: straps.map(strap).collect(),
        }
    })
}

type Texts = BTreeMap<String, String>;

fn text(key: &str, vars: &[(&str, String)]) -> String {
    static T: ByLang<Texts> = ByLang::new();
    let all: &Texts = object(TextFile::Texts, "rafters_check", &T);
    let mut s = all.get(key).cloned().unwrap_or_default();
    for (k, v) in vars {
        s = s.replace(&format!("{{{k}}}"), v);
    }
    s
}

/// The names of the joints and of the members, as the drawings have them.
#[derive(serde::Deserialize)]
struct Names {
    joints: Texts,
    parts: Texts,
}

fn joint_name(joint: Option<(JointKind, Option<PartKind>)>) -> String {
    static T: ByLang<Names> = ByLang::new();
    let names: &Names = object(TextFile::Texts, "rafters", &T);
    let Some((kind, of)) = joint else {
        return String::new();
    };
    if let Some(own) = kind.named(of).and_then(|k| names.joints.get(k)) {
        return own.clone();
    }
    let key = |v: Value| v.as_str().unwrap_or_default().to_string();
    let of = of.map(|k| key(serde_json::json!(k)));
    let kind = key(serde_json::json!(kind));
    let name = names.joints.get(&kind).cloned().unwrap_or(kind);
    match of.and_then(|k| names.parts.get(&k)) {
        Some(part) => format!("{name}: {}", part.to_lowercase()),
        None => name,
    }
}

type P2 = [f64; 2];

fn flat(v: [i64; 3]) -> P2 {
    [v[0] as f64, v[1] as f64]
}

/// A straight way in plan: from the lower end of a member, and maybe on along the next piece.
#[derive(Clone, Copy)]
struct Way {
    a: P2,
    u: P2,
    long: f64,
}

impl Way {
    fn new(a: P2, b: P2) -> Way {
        let d = [b[0] - a[0], b[1] - a[1]];
        let long = (d[0] * d[0] + d[1] * d[1]).sqrt().max(1e-6);
        Way {
            a,
            u: [d[0] / long, d[1] / long],
            long,
        }
    }

    /// How far along it the point `q` lies; `None` beside it or beyond its ends.
    fn at(&self, q: P2) -> Option<f64> {
        let v = [q[0] - self.a[0], q[1] - self.a[1]];
        let (t, off) = (
            v[0] * self.u[0] + v[1] * self.u[1],
            v[0] * self.u[1] - v[1] * self.u[0],
        );
        let on = off.abs() <= ON_LINE_MM && t >= -ON_LINE_MM && t <= self.long + ON_LINE_MM;
        on.then_some(t)
    }

    /// How far along it the way `o` crosses it.
    fn crossed(&self, o: &Way) -> Option<f64> {
        let den = self.u[0] * o.u[1] - self.u[1] * o.u[0];
        if den.abs() < 0.1 {
            return None;
        }
        let d = [o.a[0] - self.a[0], o.a[1] - self.a[1]];
        let t = (d[0] * o.u[1] - d[1] * o.u[0]) / den;
        let s = (d[0] * self.u[1] - d[1] * self.u[0]) / den;
        let on = |v: f64, long: f64| v >= -ON_LINE_MM && v <= long + ON_LINE_MM;
        (on(t, self.long) && on(s, o.long)).then_some(t)
    }
}

/// A member from its foot to its top with the pieces it is made of.
struct Whole<'a> {
    part: &'a Part,
    way: Way,
    /// The height of its lower end.
    z: f64,
    /// The tangent of its steepest piece.
    tan: f64,
    /// Where it bends, or ends, and the tangents before that and beyond.
    bend: (f64, [f64; 2]),
}

impl Whole<'_> {
    /// How high it is `at` mm along it, seen from above.
    fn height(&self, at: f64) -> f64 {
        let (bend, [low, up]) = self.bend;
        self.z + low * at.min(bend) + up * (at - bend).max(0.0)
    }
}

/// What lies on a roof, kPa: the covering with the ceiling under it, by the slope; by the plan
/// the least of the even snow on its slopes, the most the wind may leave on one of them, and
/// the men who mend it; the factors of snow and men.
struct Above {
    covering: f64,
    fell: f64,
    most: f64,
    men: f64,
    gamma: [f64; 2],
}

impl Above {
    /// By the norm package of the project itself, whatever the frame says; guards keep the snow
    /// on a steep slope.
    fn of(p: &Project, r: &Roof) -> Option<Above> {
        let norms = sikkatu_norms::package(p.meta.norm_package.as_str())?;
        let snow = p.site.snow.as_ref().map_or(0.0, |s| s.value.ground_kpa.0);
        let steep: Vec<f64> = slopes_of(r).iter().map(|s| s.degrees()).collect();
        let on = |deg: &f64| norms.snow_on_roof(snow, deg.min(numbers().guards));
        let (fell, all) = (
            steep.iter().map(on).fold(f64::MAX, f64::min),
            steep.iter().map(on).fold(0.0, f64::max),
        );
        // Over a ridge the wind carries it.
        let by = norms.snow_carried();
        let ridge = r.kind != RoofKind::Shed && steep.iter().any(|deg| by.on(*deg));
        let case = norms.snow_case();
        let men = norms.load_cases().iter().find(|c| c.id == case.id)?;
        // Its rafters are weighed as they are.
        let laid = weights().roof(r.kind).layers.iter();
        let kg: f64 = laid.filter(|l| l.key != "rafters").map(|l| l.kg_m2).sum();
        Some(Above {
            covering: kg * G / 1000.0,
            fell,
            most: all * if ridge { by.more } else { 1.0 },
            men: norms.roof_load().q_kpa,
            gamma: [case.gamma_f, men.gamma_f],
        })
    }
}

struct Judge<'a> {
    frame: &'a RoofFrame,
    roof: &'a Roof,
    above: Above,
    parts: BTreeMap<&'a str, &'a Part>,
}

fn sorted(mut v: Vec<f64>) -> Vec<f64> {
    v.sort_by(f64::total_cmp);
    v.dedup_by(|a, b| (*a - *b).abs() < 60.0);
    v
}

/// The supports of a member and its top at `top`, where it leans on another, in the ways it may
/// be reckoned: with a support right beside it, past the foot, the top of a timber one is only
/// pinned and holds nothing where that is nearer than `lever`; beside a span so much longer that
/// the top would have to be held down against all of it, it may hold or not, or give way: either
/// will do and all that is between them ([`least`]).
fn with_top(on: Vec<f64>, top: f64, lever: f64) -> Vec<Vec<f64>> {
    const SHORT: f64 = 0.3;
    let on = sorted(on);
    let and_top = || on.iter().copied().chain([top]).collect::<Vec<f64>>();
    match on[..] {
        [.., _, last] if top - last < lever => vec![on],
        [.., before, last] if top - last < SHORT * (last - before) => vec![on.clone(), and_top()],
        _ => vec![and_top()],
    }
}

/// A beam on hinges over its supports.
struct Over {
    /// Its largest moment, whichever way it bends.
    most: f64,
    /// What it brings down to each support.
    stands: Vec<f64>,
}

/// A beam from `from` to `to` over the rigid supports `on`, under `q` for every millimetre of it
/// and under the points `(at, load)`, by the theorem of three moments; beyond the outer
/// supports it hangs free.
fn over(on: &[f64], [from, to]: [f64; 2], q: f64, loads: &[(f64, f64)]) -> Over {
    let n = on.len();
    if n == 0 {
        return Over {
            most: 0.0,
            stands: Vec::new(),
        };
    }
    let (mut m, mut stands) = (vec![0.0; n], vec![0.0; n]);
    // What hangs out at each end.
    for (k, out) in [(0, on[0] - from), (n - 1, to - on[n - 1])] {
        let out = out.max(0.0);
        let beyond = |t: f64| if k == 0 { t < on[0] } else { t > on[n - 1] };
        let there = loads.iter().filter(|(t, _)| beyond(*t));
        let (p, turns) = there.fold((0.0, 0.0), |(a, b), (t, p)| {
            (a + p, b + p * (t - on[k]).abs())
        });
        m[k] -= q * out * out / 2.0 + turns;
        stands[k] += q * out + p;
    }
    let spans: Vec<(f64, Vec<(f64, f64)>)> = on
        .windows(2)
        .map(|w| {
            let here = loads.iter().filter(|(t, _)| *t > w[0] && *t < w[1]);
            (w[1] - w[0], here.map(|(t, p)| (t - w[0], *p)).collect())
        })
        .collect();
    // How a span turns at its ends under what lies on it: the left end, or the right one.
    let turns = |(l, here): &(f64, Vec<(f64, f64)>), right: bool| {
        let far = |a: f64| if right { a } else { l - a };
        let of = |(a, p): &(f64, f64)| p * far(*a) * (l * l - far(*a) * far(*a)) / l;
        q * l * l * l / 4.0 + here.iter().map(of).sum::<f64>()
    };
    // `M[k] = d[k] - c[k] M[k + 1]`, from the left; then back.
    let (mut c, mut d) = (vec![0.0; n], m.clone());
    for k in 1..n.saturating_sub(1) {
        let (a, b) = (&spans[k - 1], &spans[k]);
        let by = 2.0 * (a.0 + b.0) - a.0 * c[k - 1];
        d[k] = (-turns(a, true) - turns(b, false) - a.0 * d[k - 1]) / by;
        c[k] = b.0 / by;
    }
    for k in (1..n.saturating_sub(1)).rev() {
        m[k] = d[k] - c[k] * m[k + 1];
    }
    let mut most = m.iter().fold(0.0f64, |a, v| a.max(v.abs()));
    for (k, (l, here)) in spans.iter().enumerate() {
        let (a, b) = (m[k], m[k + 1]);
        let at = |x: f64| {
            let of = |(t, p): &(f64, f64)| p * t.min(x) * (l - t.max(x)) / l;
            let own = q * x * (l - x) / 2.0 + here.iter().map(of).sum::<f64>();
            own + a + (b - a) * x / l
        };
        let places = (1..32).map(|i| l * f64::from(i) / 32.0);
        for x in places.chain(here.iter().map(|h| h.0)) {
            most = most.max(at(x).abs());
        }
        let right: f64 = here.iter().map(|(t, p)| p * t / l).sum();
        let all: f64 = here.iter().map(|h| h.1).sum();
        stands[k] += q * l / 2.0 + all - right + (b - a) / l;
        stands[k + 1] += q * l / 2.0 + right + (a - b) / l;
    }
    Over { most, stands }
}

/// The least of the largest moments of a beam `long` mm in the ways it may be reckoned: what holds
/// it up in each of them, or in part so and in part so.
fn least(ways: &[(Vec<f64>, Over)], long: f64, q: f64, loads: &[(f64, f64)]) -> f64 {
    let [(on, a), (and_top, b)] = ways else {
        return ways.iter().map(|w| w.1.most).fold(f64::MAX, f64::min);
    };
    const PLACES: u32 = 96;
    const SHARES: u32 = 16;
    let places = (0..=PLACES).map(|i| long * f64::from(i) / f64::from(PLACES));
    let bends = |on: &[f64], o: &Over, x: f64| {
        let up = |(t, p): (&f64, &f64)| p * (x - t).max(0.0);
        let down = |(t, p): &(f64, f64)| p * (x - t).max(0.0);
        let held: f64 = on.iter().zip(&o.stands).map(up).sum();
        held - q * x * x / 2.0 - loads.iter().map(down).sum::<f64>()
    };
    let all = places.chain(on.iter().copied());
    let all: Vec<[f64; 2]> = all
        .map(|x| [bends(on, a, x), bends(and_top, b, x)])
        .collect();
    let most = |k: f64| {
        all.iter()
            .map(|m| (m[0] * (1.0 - k) + m[1] * k).abs())
            .fold(0.0, f64::max)
    };
    (0..=SHARES)
        .map(|i| most(f64::from(i) / f64::from(SHARES)))
        .fold(f64::MAX, f64::min)
}

impl<'a> Judge<'a> {
    fn members(&self, kinds: &[PartKind]) -> Vec<(&'a Member, &'a Part)> {
        let of = |m: &'a Member| Some((m, *self.parts.get(m.mark.as_str())?));
        let all = self.frame.members.iter().filter_map(of);
        all.filter(|(_, p)| kinds.contains(&p.kind)).collect()
    }

    /// The members of `kinds`, the two pieces of one that bends put together; those of a level
    /// beam meet on a post, each of them a beam of its own.
    fn whole(&self, kinds: &[PartKind]) -> Vec<Whole<'a>> {
        let all = self.members(kinds);
        let tan = |m: &Member| {
            let long = Way::new(flat(m.a), flat(m.b)).long;
            (m.b[2] - m.a[2]) as f64 / long
        };
        let goes_on = |low: &Member, up: &Member| {
            low.b[2] > low.a[2] && !std::ptr::eq(low, up) && near(low.b, up.a)
        };
        let begins = |m: &Member| !all.iter().any(|(o, _)| goes_on(o, m));
        let mut out = Vec::new();
        for (m, part) in all.iter().filter(|(m, _)| begins(m)) {
            let up = all.iter().find(|(o, _)| goes_on(m, o)).map(|(o, _)| *o);
            let end = up.unwrap_or(m);
            let both = [tan(m), tan(end)];
            out.push(Whole {
                part,
                z: m.a[2] as f64,
                way: Way::new(flat(m.a), flat(end.b)),
                tan: both[0].max(both[1]),
                bend: (Way::new(flat(m.a), flat(m.b)).long, both),
            });
        }
        out
    }

    /// The feet of a kind.
    fn feet(&self, kind: FootKind) -> Vec<P2> {
        let all = self.frame.feet.iter().filter(|f| f.kind == kind);
        all.map(|f| flat(f.at)).collect()
    }

    /// The design load by the square metre of plan on a slope, with the share of the strength
    /// of timber that is left under it: with snow, and with the men who mend it.
    fn loads(&self, tan: f64) -> [(f64, f64); 2] {
        let n = numbers();
        let steep = (1.0 + tan * tan).sqrt();
        let own: f64 = self
            .frame
            .parts
            .iter()
            .filter(|p| matches!(p.kind, PartKind::Rafter | PartKind::Jack | PartKind::Edge))
            .map(|p| p.kg * G / 1000.0)
            .sum();
        let area = measure(&slopes_of(self.roof)).plan_mm2 / 1e6;
        let dead = n.covering * self.covering() * steep + n.own * own / area;
        let a = &self.above;
        [
            (dead + a.gamma[0] * a.most, n.snow_share),
            (dead + a.gamma[1] * a.men, n.short_share),
        ]
    }

    /// What a section carries in bending, N mm, with all the strength of its timber.
    fn carries(&self, m: &Made) -> f64 {
        let n = numbers();
        let count = f64::from(m.n);
        if m.t_mm.is_some_and(|t| t >= m.b_mm) {
            // A flat bar on its edge.
            return count * m.b_mm * m.h_mm * m.h_mm / 6.0 * n.steel;
        }
        if m.t_mm.is_some() {
            let w = m.name.as_ref().and_then(|k| n.profiles.get(k));
            return count * w.copied().unwrap_or(0.0) * n.steel;
        }
        let strong = match m.b_mm {
            b if b > 130.0 => n.bend[2],
            b if b >= 110.0 => n.bend[1],
            _ => n.bend[0],
        };
        let hot = if self.frame.given.hot { n.hot } else { 1.0 };
        count * m.b_mm * m.h_mm * m.h_mm / 6.0 * strong * hot
    }

    /// How much of its strength a member needs whose moment under a kilopascal is `m`.
    fn needs(&self, made: &Made, tan: f64, m: f64) -> f64 {
        let has = self.carries(made).max(1.0);
        let one = |(q, share): (f64, f64)| {
            let left = match self.frame.material {
                RafterKind::Timber => share,
                RafterKind::Steel => 1.0,
            };
            q * m / (has * left)
        };
        self.loads(tan).map(one).into_iter().fold(0.0, f64::max)
    }

    /// How near a support has to be to the top of a member for that to be no more than pinned:
    /// one of steel is welded there all the same.
    fn lever(&self) -> f64 {
        match self.frame.material {
            RafterKind::Timber => numbers().lever,
            RafterKind::Steel => 0.0,
        }
    }

    /// Where a rafter rests: its foot, on the wall or at the side of a valley, the beams and
    /// purlins it crosses, its top.
    fn rests(&self, r: &Whole, purlins: &[Whole], feet: &[P2], leans: bool) -> Vec<Vec<f64>> {
        let mut on: Vec<f64> = feet.iter().filter_map(|q| r.way.at(*q)).collect();
        on.extend(purlins.iter().filter_map(|p| r.way.crossed(&p.way)));
        if self.hangs(r) {
            on.push(0.0);
        }
        if leans {
            return with_top(on, r.way.long, self.lever());
        }
        vec![sorted(on)]
    }

    /// Whether a rafter begins at the side of a valley inside the walls: it has no foot on them.
    fn hangs(&self, r: &Whole) -> bool {
        let walls = self.feet(FootKind::Plate);
        r.part.kind == PartKind::Jack && !walls.iter().any(|q| r.way.at(*q).is_some())
    }

    /// The members that need too much of their strength: the mark and how much.
    fn weak(&self) -> Vec<(String, f64)> {
        let step = self.frame.spacing_mm as f64;
        let mut feet = self.feet(FootKind::Plate);
        feet.extend(self.feet(FootKind::Beam));
        let purlins = self.whole(&[PartKind::Purlin]);
        let hips = self.whole(&[PartKind::Hip, PartKind::Valley]);
        let valleys_there = hips.iter().any(|h| h.part.kind == PartKind::Valley);
        let rafters = self.whole(&[PartKind::Rafter, PartKind::Edge, PartKind::Jack]);
        let posts: Vec<P2> = self.feet(FootKind::Post);
        let shed = self.roof.kind == RoofKind::Shed;
        let mut out = Vec::new();
        let mut told = |mark: &str, used: f64| {
            if used > OVER {
                out.push((mark.to_string(), used));
            }
        };
        // The strip over a rafter; at a gable its eaves too, as far as they go.
        let points = || self.roof.planes.iter().flat_map(|p| &p.points);
        let ends = |k: usize| {
            let v = points().map(|q| if k == 0 { q.0 .0 } else { q.1 .0 } as f64);
            let (lo, hi) = (
                v.clone().fold(f64::MAX, f64::min),
                v.fold(f64::MIN, f64::max),
            );
            [lo, hi]
        };
        // Half of the way to the next one of the slope on each side of it, by the drawing; beyond
        // the last one by a hip as much as on its other side. With each where along this one that
        // one begins and ends.
        let bays = |r: &Whole| {
            let mut both = [(f64::MAX, 0.0, 0.0); 2];
            for o in &rafters {
                let v = [o.way.a[0] - r.way.a[0], o.way.a[1] - r.way.a[1]];
                let along = v[0] * r.way.u[0] + v[1] * r.way.u[1];
                let aside = v[1] * r.way.u[0] - v[0] * r.way.u[1];
                let same = o.way.u[0] * r.way.u[0] + o.way.u[1] * r.way.u[1] > 0.99;
                // Of one that begins farther in, at a valley, the foot is as high as the other
                // one is there.
                let higher = if along > 0.0 {
                    r.height(along) - o.z
                } else {
                    o.height(-along) - r.z
                };
                let flat = along.abs() < ON_LINE_MM || higher.abs() < ON_LINE_MM && valleys_there;
                if same && flat && aside.abs() > ON_LINE_MM {
                    let k = usize::from(aside > 0.0);
                    if aside.abs() < both[k].0 {
                        both[k] = (aside.abs(), along, along + o.way.long);
                    }
                }
            }
            let one = both[0].0.min(both[1].0).min(step);
            both.map(|b| {
                if b.0 == f64::MAX {
                    (one, 0.0, r.way.long - one)
                } else {
                    b
                }
            })
        };
        // Past the end of a shorter one beside it the battens go from a rafter to the hip: half of
        // that way is ever less, up to nothing where it ends on the hip itself. So they do before
        // the foot of one that begins farther up a valley.
        let beside_hip = |r: &Whole| -> Vec<(f64, f64)> {
            const PARTS: u32 = 8;
            let less = bays(r).into_iter().flat_map(|(bay, begins, ends)| {
                let part = |i: u32| (f64::from(i) + 0.5) / f64::from(PARTS);
                let over = (ends < r.way.long - ON_LINE_MM).then_some(ends.max(0.0));
                let under = (begins > ON_LINE_MM).then_some(begins.min(r.way.long));
                let over = over.into_iter().flat_map(move |from| {
                    let long = r.way.long - from;
                    (0..PARTS).map(move |i| {
                        let by = bay / 2.0 * part(i) * long / f64::from(PARTS) * 1e-3;
                        (from + part(i) * long, -by)
                    })
                });
                let under = under.into_iter().flat_map(move |to| {
                    (0..PARTS).map(move |i| {
                        let by = bay / 2.0 * (1.0 - part(i)) * to / f64::from(PARTS) * 1e-3;
                        (part(i) * to, -by)
                    })
                });
                over.chain(under).collect::<Vec<_>>()
            });
            less.filter(|_| r.part.kind == PartKind::Jack).collect()
        };
        // How far the eaves go beyond a rafter at a gable, and how far in the boards that carry
        // them are held down.
        let rake = |r: &Whole| {
            let [a, b] = bays(r).map(|b| b.0);
            let k = usize::from(r.way.u[0].abs() > 0.5);
            let out = ends(k).map(|e| (e - r.way.a[k]).abs());
            let out = out[0].min(out[1]);
            let bay = a.min(b);
            (out, bay, bay * (out / bay).ceil().max(1.0))
        };
        let edges: Vec<&Whole> = rafters
            .iter()
            .filter(|r| r.part.kind == PartKind::Edge)
            .collect();
        let strip = |r: &Whole| {
            if r.part.kind == PartKind::Edge {
                let (out, bay, back) = rake(r);
                return bay / 2.0 + out * (1.0 + out / (2.0 * back));
            }
            let [a, b] = bays(r).map(|b| b.0);
            // The inner ends of those boards pull it up.
            let k = usize::from(r.way.u[0].abs() > 0.5);
            let up = edges
                .iter()
                .filter(|e| e.way.u[0] * r.way.u[0] + e.way.u[1] * r.way.u[1] > 0.99);
            let up = up.filter_map(|e| {
                let (out, _, back) = rake(e);
                let here = ((e.way.a[k] - r.way.a[k]).abs() - back).abs() < ON_LINE_MM;
                here.then_some(out * out / (2.0 * back))
            });
            (a + b) / 2.0 - up.sum::<f64>()
        };
        // Under a kilopascal: N and N mm.
        let lies: Vec<Vec<(Vec<f64>, Over)>> = rafters
            .iter()
            .map(|r| {
                let (q, less) = (strip(r) * 1e-3, beside_hip(r));
                let ways = self.rests(r, &purlins, &feet, !shed).into_iter();
                ways.map(|on| (on.clone(), over(&on, [0.0, r.way.long], q, &less)))
                    .collect()
            })
            .collect();
        let mut on_hips: Vec<(P2, f64)> = Vec::new();
        for (r, ways) in rafters.iter().zip(&lies) {
            let most = least(ways, r.way.long, strip(r) * 1e-3, &beside_hip(r));
            told(&r.part.mark, self.needs(&r.part.made, r.tan, most));
            // What it lays on its hip, where its top holds anything.
            let (on, o) = &ways[0];
            let top = on.last().is_some_and(|t| r.way.long - t < 1.0);
            if let (PartKind::Jack, true, Some(p)) = (r.part.kind, top, o.stands.last()) {
                let top = [0, 1].map(|k| r.way.a[k] + r.way.u[k] * r.way.long);
                on_hips.push((top, *p));
            }
            // And on its valley.
            if let (true, Some(p)) = (self.hangs(r), o.stands.first()) {
                on_hips.push((r.way.a, *p));
            }
        }
        for h in &hips {
            let mut on: Vec<f64> = feet
                .iter()
                .chain(&posts)
                .filter_map(|q| h.way.at(*q))
                .collect();
            // One between two ridges hangs at its lower end too.
            let walls = self.feet(FootKind::Plate);
            if !walls.iter().any(|q| h.way.at(*q).is_some()) {
                on.push(0.0);
            }
            // It goes in from the wall by its length over the root of two.
            let ways = with_top(on, h.way.long, self.lever() * 2f64.sqrt());
            // A jack rafter ends at the side of the hip.
            let half = f64::from(h.part.made.n) * h.part.made.b_mm;
            let loads: Vec<(f64, f64)> = on_hips
                .iter()
                .filter_map(|(q, p)| {
                    let v = [q[0] - h.way.a[0], q[1] - h.way.a[1]];
                    let t = v[0] * h.way.u[0] + v[1] * h.way.u[1];
                    let off = (v[0] * h.way.u[1] - v[1] * h.way.u[0]).abs();
                    (off < half + ON_LINE_MM && t < h.way.long).then_some((t, *p))
                })
                .collect();
            let of = |on: Vec<f64>| (on.clone(), over(&on, [0.0, h.way.long], 0.0, &loads));
            let ways: Vec<(Vec<f64>, Over)> = ways.into_iter().map(of).collect();
            let m = least(&ways, h.way.long, 0.0, &loads);
            // The hip is less steep than the slopes: the load is that of theirs.
            told(
                &h.part.mark,
                self.needs(&h.part.made, h.tan * 2f64.sqrt(), m),
            );
        }
        for p in &purlins {
            let on: Vec<f64> = posts.iter().filter_map(|q| p.way.at(*q)).collect();
            let mut loads = Vec::new();
            let mut tan = 0.0f64;
            for (r, ways) in rafters.iter().zip(&lies) {
                let (rests, o) = &ways[0];
                let Some(t) = p.way.crossed(&r.way) else {
                    continue;
                };
                let here = r.way.crossed(&p.way).unwrap_or(0.0);
                let Some(k) = rests.iter().position(|x| (x - here).abs() < 90.0) else {
                    continue;
                };
                tan = tan.max(r.tan);
                loads.push((t, o.stands[k]));
            }
            let m = over(&sorted(on), [0.0, p.way.long], 0.0, &loads).most;
            told(&p.part.mark, self.needs(&p.part.made, tan, m));
        }
        out.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.total_cmp(&a.1)));
        out.dedup_by(|a, b| a.0 == b.0);
        out
    }

    /// The straps over the rafters of a gable or a shed that need more than they have, by what
    /// the frame shows: on every slope, between each two lines they end on, those that rise the
    /// one way hold against what pushes that way, and the others against what pushes back. That
    /// is the wind on the walls under the slopes, as much of it as is nearer to those than to
    /// the ceiling, and a fiftieth of what the roof bears.
    fn slack(&self) -> Vec<(String, f64)> {
        const FACES: f64 = 1.3;
        const LEANS: f64 = 0.02;
        // Hips and valleys keep the rafters from falling over themselves.
        let hips = !self.members(&[PartKind::Hip]).is_empty();
        if !matches!(self.roof.kind, RoofKind::Gable | RoofKind::Shed) || hips {
            return Vec::new();
        }
        let rafters = self.members(&[PartKind::Rafter, PartKind::Edge]);
        let Some((m, _)) = rafters.first() else {
            return Vec::new();
        };
        // The axis along the ridge, and that up the slopes.
        let ridge = usize::from((m.b[0] - m.a[0]).abs() > (m.b[1] - m.a[1]).abs());
        let up = 1 - ridge;
        let of = |s: i64| {
            self.frame
                .braces
                .iter()
                .filter(move |b| (b.b[up] - b.a[up]) * s > 0)
        };
        let slopes: Vec<(i64, Vec<[f64; 2]>)> = [1, -1]
            .into_iter()
            .filter_map(|s| {
                let ends = of(s).flat_map(|b| [b.a, b.b]);
                let mut at: Vec<[f64; 2]> =
                    ends.map(|p| [(p[up] * s) as f64, p[2] as f64]).collect();
                at.sort_by(|a, b| a[0].total_cmp(&b[0]));
                at.dedup_by(|a, b| (a[0] - b[0]).abs() < 2.0);
                (at.len() > 1).then_some((s, at))
            })
            .collect();
        let shed = self.roof.kind == RoofKind::Shed;
        if slopes.len() != if shed { 1 } else { 2 } {
            return vec![(String::from("RX"), f64::INFINITY)];
        }
        let (mut area, mut slanted, mut level) = (0.0, 0.0, 0.0);
        for (_, at) in &slopes {
            for w in at.windows(2) {
                let d = [w[1][0] - w[0][0], w[1][1] - w[0][1]];
                area += d[0] * ((w[0][1] + w[1][1]) / 2.0 - at[0][1]) / 1e6;
                slanted += (d[0] * d[0] + d[1] * d[1]).sqrt();
                level += d[0];
            }
            if shed {
                slanted += at[at.len() - 1][1] - at[0][1];
            }
        }
        let n = numbers();
        let bears: f64 = self.frame.feet.iter().map(|f| f.most_kn).sum();
        let wind = FACES * n.wind * self.frame.loads.wind_kpa * area * slanted / (slanted + level);
        let force = (wind + LEANS * bears) / slopes.len() as f64;
        let mut out = Vec::new();
        for (s, at) in &slopes {
            for w in at.windows(2) {
                let here = |b: &&Brace| {
                    ((b.a[up] * s) as f64 - w[0][0]).abs() < 2.0
                        && ((b.b[up] * s) as f64 - w[1][0]).abs() < 2.0
                };
                for back in [1, -1] {
                    let own = of(*s).filter(here);
                    let own: Vec<&Brace> = own
                        .filter(|b| (b.b[ridge] - b.a[ridge]) * back > 0)
                        .collect();
                    let holds: f64 = own.iter().map(|b| self.pulled(b, ridge)).sum();
                    let mark = own
                        .first()
                        .map_or_else(|| "RX".to_string(), |b| b.mark.clone());
                    if force > OVER * holds {
                        out.push((mark, force / holds));
                    }
                }
            }
        }
        out
    }

    /// What a strap holds along the ridge, kN.
    fn pulled(&self, b: &Brace, ridge: usize) -> f64 {
        let Some(p) = self.parts.get(b.mark.as_str()) else {
            return 0.0;
        };
        let straps = numbers().straps.iter();
        let one = straps
            .filter(|s| s.0 == [p.made.b_mm, p.made.h_mm])
            .map(|s| s.1);
        let d = [0, 1, 2].map(|k| (b.b[k] - b.a[k]) as f64);
        let long = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        f64::from(p.made.n) * one.fold(0.0, f64::max) * d[ridge].abs() / long
    }

    /// The covering with its battens, kPa of the slope.
    fn covering(&self) -> f64 {
        let parts = self.frame.parts.iter();
        let battens = parts.filter(|p| p.kind == PartKind::Batten);
        let kg: f64 = battens.map(|p| p.kg).sum();
        let area = measure(&slopes_of(self.roof)).area_mm2 / 1e6;
        self.above.covering + kg * G / 1000.0 / area
    }

    /// The weight on the supports and that of the covering and the members, kN; the most with
    /// snow or men there, and the least that has to be.
    fn sums(&self) -> [f64; 4] {
        let m = measure(&slopes_of(self.roof));
        let borne =
            |p: &&Part| !matches!(p.kind, PartKind::Plate | PartKind::Batten | PartKind::Brace);
        // A part is bought by the piece it is cut from; what its ends lose does not lie there.
        let left = |p: &Part| {
            let one = self.frame.members.iter().find(|m| m.mark == p.mark);
            let [a, b] = one.map_or([[0; 3]; 2], |m| [m.a, m.b]);
            let way = [0, 1, 2].map(|k| (b[k] - a[k]) as f64);
            let long = way.iter().map(|v| v * v).sum::<f64>().sqrt();
            if long > 0.0 {
                (long / p.length_mm as f64).min(1.0)
            } else {
                1.0
            }
        };
        let own = self.frame.parts.iter().filter(borne);
        let own: f64 = own.map(|p| p.kg * left(p)).sum();
        let weight = m.area_mm2 / 1e6 * self.covering() + own * G / 1000.0;
        let more = self.above.fell.max(self.above.men) * m.plan_mm2 / 1e6;
        let feet = &self.frame.feet;
        [
            feet.iter().map(|f| f.weight_kn).sum(),
            weight,
            feet.iter().map(|f| f.most_kn).sum(),
            weight + more,
        ]
    }
}

/// The concrete under the roof, each piece with its outer corners: the beams it stands on, and
/// what goes up of the columns over the storey.
fn concrete(p: &Project) -> Vec<(String, P3, P3)> {
    let on = |id: &GrdId| {
        p.grid
            .iter()
            .find(|g| &g.id == id)
            .map(|g| g.pos_mm.0 as f64)
    };
    let of = |b: &Beam| {
        let level = p.levels.iter().find(|l| l.id == b.level)?;
        let s = p.lib.sections.iter().find(|s| s.id == b.section)?;
        let (a, c) = ([on(&b.a.x)?, on(&b.a.y)?], [on(&b.b.x)?, on(&b.b.y)?]);
        // As wide as it is, square to its own way.
        let half = s.b_mm.0 as f64 / 2.0;
        let more = if a[1] == c[1] {
            [0.0, half]
        } else {
            [half, 0.0]
        };
        let top = b.top(level).0 as f64;
        Some((
            b.id.to_string(),
            [
                a[0].min(c[0]) - more[0],
                a[1].min(c[1]) - more[1],
                top - s.h_mm.0 as f64,
            ],
            [a[0].max(c[0]) + more[0], a[1].max(c[1]) + more[1], top],
        ))
    };
    let storeys = p.levels.iter();
    let top = storeys.map(|l| l.elevation_mm.0 + l.height_mm.0).max();
    let post = |c: &Column| {
        let top = top.filter(|t| c.top_z_mm.0 > *t)?;
        let s = p.lib.sections.iter().find(|s| s.id == c.section)?;
        let at = [on(&c.node.x)?, on(&c.node.y)?];
        let sides = match c.rotation_deg % 180 {
            90 => [s.h_mm, s.b_mm],
            _ => [s.b_mm, s.h_mm],
        };
        let half = sides.map(|v| v.0 as f64 / 2.0);
        Some((
            c.id.to_string(),
            [at[0] - half[0], at[1] - half[1], top as f64],
            [at[0] + half[0], at[1] + half[1], c.top_z_mm.0 as f64],
        ))
    };
    let beams = p.structure.beams.iter();
    let beams = beams.filter(|b| b.kind == BeamKind::Roof).filter_map(of);
    let columns = p.structure.columns.iter().filter_map(post);
    beams.chain(columns).collect()
}

fn near(a: [i64; 3], b: [i64; 3]) -> bool {
    (0..3).all(|k| (a[k] - b[k]).abs() <= 60)
}

/// What is wrong with the frame `f` of the roof of a house; `rules` are the numbers a frame would
/// be made by now.
pub fn issues(model: &Project, f: &RoofFrame, rules: Option<&Sha256Hex>) -> Vec<Issue> {
    let now = roof_inputs_hash(model).ok();
    let fresh = now.as_ref() == Some(&f.made_for) && rules.is_none_or(|r| r == &f.rules);
    let roof = model.arch.roofs.iter().find(|r| r.id == f.roof);
    let (Some(roof), true) = (roof, fresh) else {
        return vec![Issue::new(Code::StaleRoof, Vec::new(), &[])];
    };
    let Some(above) = Above::of(model, roof) else {
        return Vec::new();
    };
    let judge = Judge {
        frame: f,
        roof,
        above,
        parts: f.parts.iter().map(|p| (p.mark.as_str(), p)).collect(),
    };
    let ids = || vec![roof.id.to_string()];
    let mut out = Vec::new();
    let [got, want, most, least] = judge.sums();
    let off = |a: f64, b: f64| (a - b).abs() > SUM_KN.max(b * SUM_OFF);
    if off(got, want) {
        let vars = [("got", num(got)), ("want", num(want))];
        let detail = [("detail", text("weight", &vars))];
        out.push(Issue::new(Code::EquilibriumError, ids(), &detail));
    }
    if most < least && off(most, least) {
        let vars = [("got", num(most)), ("want", num(least))];
        let detail = [("detail", text("snow", &vars))];
        out.push(Issue::new(Code::EquilibriumError, ids(), &detail));
    }
    for (mark, used) in judge.weak().into_iter().chain(judge.slack()) {
        let vars = [("mark", mark), ("used", num2(used))];
        let detail = [("detail", text("strength", &vars))];
        out.push(Issue::new(Code::UtilOver, ids(), &detail));
    }
    // As many pieces lie in the frame as its list has. The battens, the boards of the eaves and the
    // straps have no places of their own.
    let bare = |k: PartKind| {
        matches!(
            k,
            PartKind::Batten | PartKind::Lookout | PartKind::Barge | PartKind::Brace
        )
    };
    let marks = f.members.iter().map(|m| (m.mark.as_str(), 0));
    let mut want: BTreeMap<&str, u32> = marks.collect();
    let listed = f.parts.iter().filter(|p| !bare(p.kind));
    want.extend(listed.map(|p| (p.mark.as_str(), p.count)));
    for (mark, want) in want {
        let got = f.members.iter().filter(|m| m.mark == mark).count();
        if got != want as usize {
            let vars = [("mark", mark.to_string()), ("got", got.to_string())];
            let vars = vars.into_iter().chain([("want", want.to_string())]);
            let detail = [("detail", text("list", &vars.collect::<Vec<_>>()))];
            out.push(Issue::new(Code::DetailingViolation, ids(), &detail));
        }
    }
    // What cannot be built.
    let into = in_concrete(f, &concrete(model));
    for w in wrong(f).into_iter().chain(into) {
        let vars = [
            ("joint", joint_name(w.joint)),
            ("of", w.of.join(list_sep())),
        ];
        let far = w.far.unwrap_or_default().map(|v| num(v.round()));
        let [got, want] = far;
        let vars = vars.into_iter().chain([("got", got), ("want", want)]);
        let key = match (w.what, w.joint) {
            (Kind::Clash, None) => "clash",
            (Kind::Clash, _) => "joint_clash",
            (Kind::Near, _) => "bolt_near",
            (Kind::Loose, _) => "loose",
            (Kind::OnStud, _) => "on_stud",
            (Kind::Studs, _) => "studs_near",
            (Kind::Beyond, _) => "beyond",
        };
        let detail = [("detail", text(key, &vars.collect::<Vec<_>>()))];
        let mut found = Issue::new(Code::DetailingViolation, ids(), &detail);
        found.hint = text("build_hint", &[]);
        out.push(found);
    }
    // What the frame itself says is not enough.
    let over = f.parts.iter().map(|p| (p.mark.clone(), p.used));
    for (mark, used) in over.filter(|x| x.1 > 1.0) {
        let vars = [("mark", mark), ("used", num2(used))];
        let detail = [("detail", text("strength", &vars))];
        out.push(Issue::new(Code::UtilOver, ids(), &detail));
    }
    out
}

/// The check `rafters`.
pub struct RaftersCheck;

impl Check for RaftersCheck {
    fn id(&self) -> &'static str {
        RAFTERS
    }

    fn scope(&self) -> Scope {
        Scope::Design
    }

    fn codes(&self) -> Vec<Code> {
        vec![
            Code::StaleRoof,
            Code::EquilibriumError,
            Code::UtilOver,
            Code::DetailingViolation,
        ]
    }

    fn skip(&self, ctx: &CheckCtx) -> Option<&'static str> {
        let roofs = &ctx.model.arch.roofs;
        match ctx.rafters {
            Some(_) => None,
            None if roofs.iter().all(|r| r.kind == RoofKind::Flat) => Some(FLAT_ROOF),
            None => Some(NO_RAFTERS),
        }
    }

    fn run(&self, ctx: &CheckCtx) -> CheckReport {
        let mut stats = BTreeMap::new();
        let mut all = Vec::new();
        if let Some(f) = ctx.rafters {
            all = issues(ctx.model, f, ctx.rafters_rules);
            stats.insert("members".to_string(), f.members.len() as f64);
        }
        CheckReport {
            check: RAFTERS,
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

    /// The beams of a handbook: over two and three equal spans, with an end that hangs out,
    /// under a point in the middle.
    #[test]
    fn beams_over_supports() {
        let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-9 * b.abs().max(1.0), "{a} for {b}");
        // Two spans of 4 under 1: 16 / 8 over the middle, 3/8 and 10/8 of a span on them.
        let o = over(&[0.0, 4.0, 8.0], [0.0, 8.0], 1.0, &[]);
        near(o.most, 2.0);
        for (got, want) in o.stands.iter().zip([1.5, 5.0, 1.5]) {
            near(*got, want);
        }
        // Three of them: a tenth, and 0.4 and 1.1 of a span.
        let o = over(&[0.0, 4.0, 8.0, 12.0], [0.0, 12.0], 1.0, &[]);
        near(o.most, 1.6);
        for (got, want) in o.stands.iter().zip([1.6, 4.4, 4.4, 1.6]) {
            near(*got, want);
        }
        // One of 4 that goes 3 beyond its right support: 9 / 2 there, and it lifts off the left.
        let o = over(&[1.0, 5.0], [1.0, 8.0], 1.0, &[]);
        near(o.most, 4.5);
        near(o.stands[0], 2.0 - 4.5 / 4.0);
        near(o.stands[1], 5.0 + 4.5 / 4.0);
        // A point in the middle: P l / 4; of the first of two spans: 13 / 64 under it and 3 / 32
        // over the support.
        near(over(&[0.0, 4.0], [0.0, 4.0], 0.0, &[(2.0, 1.0)]).most, 1.0);
        let o = over(&[0.0, 4.0, 8.0], [0.0, 8.0], 0.0, &[(2.0, 1.0)]);
        near(o.most, 13.0 / 64.0 * 4.0);
        near(o.stands[2], -3.0 / 32.0);
        // One that hangs at the end of a beam.
        let o = over(&[0.0, 4.0], [0.0, 5.0], 0.0, &[(5.0, 1.0)]);
        near(o.most, 1.0);
        near(o.stands[1], 1.25);
    }
}
