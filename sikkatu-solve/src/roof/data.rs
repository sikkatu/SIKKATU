// SPDX-License-Identifier: AGPL-3.0-or-later
//! The numbers of `data/rafters.json`: what rafters are made of, what acts on them and what
//! holds them together.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::Deserialize;
use sikkatu_model::rafters::{Made, PartKind, RafterKind};
use sikkatu_model::{sha256_hex, Sha256Hex};

const TEXT: &str = include_str!("../../../data/rafters.json");

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rules {
    #[allow(dead_code)]
    note: String,
    #[allow(dead_code)]
    documents: BTreeMap<String, String>,
    pub layout: Layout,
    pub loads: LoadRules,
    pub wind: Wind,
    sag: Sag,
    pub timber: Timber,
    pub steel: Steel,
    pub brace: Straps,
    pub price: Price,
    country: BTreeMap<String, RafterKind>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Layout {
    timber: Spacing,
    steel: Spacing,
    /// A support nearer to the top of a rafter or of a hip than this would pry the ridge up:
    /// the top is only pinned there.
    pub lever_mm: f64,
    /// The farthest between the posts under a purlin: the usual, then closer where that is not
    /// enough.
    pub post_step_mm: Vec<f64>,
    /// The longest piece a yard sells, and the longest glued one.
    pub stock_mm: f64,
    pub glued_mm: f64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spacing {
    /// How far apart rafters are: the usual, then closer where that is not enough.
    pub spacing_mm: Vec<f64>,
    /// A jack rafter shorter than this from the wall is left out.
    pub least_jack_mm: f64,
    /// The gap between a concrete beam and the rafters over it that a plate as high as that
    /// closes, or a shoe; over a larger one a purlin stands on posts. The usual, then a larger
    /// one where a post would be too short for its bolts.
    pub direct_gap_mm: Vec<f64>,
}

impl Layout {
    pub fn of(&self, k: RafterKind) -> &Spacing {
        match k {
            RafterKind::Timber => &self.timber,
            RafterKind::Steel => &self.steel,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LoadRules {
    pub covering_gamma: f64,
    /// Guards keep the snow on a slope steeper than this: it bears what lies on one of so many
    /// degrees.
    pub guards_deg: f64,
    /// The lightest covering with its battens: what is left to hold the roof down.
    pub light_kg_m2: f64,
    pub man_kn: f64,
    pub man_gamma: f64,
    pub own_gamma: f64,
    pub least_gamma: f64,
    /// The second of two short loads together.
    pub second_psi: f64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Wind {
    pub gamma: f64,
    w0_kpa: BTreeMap<String, f64>,
    other_kpa: f64,
    #[allow(dead_code)]
    regions_kpa: Vec<f64>,
    height_m: Vec<f64>,
    k: Vec<f64>,
    pulse: Vec<f64>,
    /// The pressure inside the attic, and that under the eaves on the side of the wind.
    pub inside: f64,
    pub under_eaves: f64,
    /// How many times as hard it pulls at less than a square metre.
    pub small: f64,
    slopes_deg: Vec<f64>,
    across: Across,
    shed_back: [f64; 2],
    along: Along,
}

/// The wind across the ridge: the zones of the slope it blows on by the least and the greatest
/// coefficient, those of the other one.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Across {
    f: Vec<[f64; 2]>,
    g: Vec<[f64; 2]>,
    h: Vec<[f64; 2]>,
    i: Vec<f64>,
    j: Vec<f64>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Along {
    f: Vec<f64>,
    g: Vec<f64>,
    h: Vec<f64>,
    i: Vec<f64>,
}

/// A place on a roof in the wind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zone {
    /// The slope the wind blows on: a corner of its lower edge, that edge, the rest.
    F,
    G,
    H,
    /// The slope behind the ridge, and the strip along the ridge there.
    I,
    J,
    /// The slopes the wind blows along.
    SideF,
    SideG,
    SideH,
    SideI,
    /// A shed the wind blows on from its high side: the strip along that edge, the rest.
    BackG,
    BackH,
}

/// The value at `x` of a line through the points `(xs, ys)`, level beyond them.
pub fn between(xs: &[f64], ys: impl Fn(usize) -> f64, x: f64) -> f64 {
    let n = xs.len();
    let k = xs.partition_point(|v| *v <= x);
    if k == 0 {
        return ys(0);
    }
    if k == n {
        return ys(n - 1);
    }
    let t = (x - xs[k - 1]) / (xs[k] - xs[k - 1]);
    ys(k - 1) + (ys(k) - ys(k - 1)) * t
}

impl Wind {
    /// How hard the wind lifts the eaves of a gable, by its pressure: off their top, and from
    /// below, where the wall turns it upwards.
    pub fn over_gable(&self, deg: f64) -> f64 {
        let off = [Zone::F, Zone::SideF, Zone::SideG].map(|z| -self.on(z, deg)[0]);
        off.into_iter().fold(0.0, f64::max) + self.under_eaves
    }

    /// The pressure of the wind in a country, kPa, where the user has not said it.
    pub fn of_country(&self, code: Option<&str>) -> f64 {
        let own = code.and_then(|c| self.w0_kpa.get(c));
        own.copied().unwrap_or(self.other_kpa)
    }

    /// The pressure at the height `z` m above the ground with its gusts, kPa.
    pub fn at(&self, w0: f64, z: f64) -> f64 {
        let k = between(&self.height_m, |i| self.k[i], z);
        let gust = between(&self.height_m, |i| self.pulse[i], z);
        w0 * k * (1.0 + gust)
    }

    /// The coefficient of a zone of a slope of `deg`: the least and the greatest.
    pub fn on(&self, zone: Zone, deg: f64) -> [f64; 2] {
        let two = |v: &[[f64; 2]]| [0, 1].map(|e| between(&self.slopes_deg, |i| v[i][e], deg));
        let one = |v: &[f64]| [between(&self.slopes_deg, |i| v[i], deg); 2];
        match zone {
            Zone::F => two(&self.across.f),
            Zone::G => two(&self.across.g),
            Zone::H => two(&self.across.h),
            Zone::I => one(&self.across.i),
            Zone::J => one(&self.across.j),
            Zone::SideF => one(&self.along.f),
            Zone::SideG => one(&self.along.g),
            Zone::SideH => one(&self.along.h),
            Zone::SideI => one(&self.along.i),
            Zone::BackG => [self.shed_back[0]; 2],
            Zone::BackH => [self.shed_back[1]; 2],
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Sag {
    spans_m: Vec<f64>,
    parts: Vec<f64>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Timber {
    pub bend_mpa: BendMpa,
    pub pull_mpa: f64,
    pub shear_mpa: f64,
    pub crush_across_mpa: f64,
    pub washer_mpa: f64,
    /// A notch over a support: how much of the height it may take, and the reaction by the
    /// whole section it may have then.
    pub notch_mpa: f64,
    pub notch_part: f64,
    pub e_mpa: f64,
    pub g_mpa: f64,
    pub density_kg_m3: f64,
    /// Under a roof in the tropics.
    pub hot: f64,
    pub lasts: Lasts,
    pub stable: Stable,
    slender: Slender,
    turns: Turns,
    pub gives_kn_mm: Gives,
    sections: BTreeMap<String, Vec<[u32; 3]>>,
    pub plate_mm: Vec<f64>,
    pub plate_wide_mm: f64,
    batten: BTreeMap<String, Battens<[u32; 3]>>,
    /// How wide boards may be that carry the eaves of a gable in the place of the battens.
    batten_wide_mm: Vec<u32>,
    barge: [u32; 3],
    pub bolts_mm: Vec<f64>,
    pub bolt: Bolt,
    pub nail: Nail,
    pub angles: Angles,
    pub screw: Screw,
    pub hanger: Hanger,
    /// The farthest from one stud under a plate to the next.
    pub step_mm: f64,
}

/// The strength in bending: of a board, of a beam 110 to 130 mm wide, of a wider one.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BendMpa {
    board: f64,
    beam: f64,
    thick: f64,
}

/// What it takes to push the foot of a rafter, or of a hip, along the wall by a millimetre, and
/// its top across it: nails give way in the wood, studs in their holes.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Gives {
    pub rafter: f64,
    pub hip: f64,
    pub rafter_top: f64,
    pub hip_top: f64,
    pub loose_top: f64,
    /// Of a rafter that begins on a valley, along itself there.
    pub hung: f64,
    /// Of a rafter along itself on a purlin.
    pub seat: f64,
}

impl Gives {
    /// The same with the feet and the tops that much softer.
    pub fn softer(self, part: f64) -> Gives {
        Gives {
            rafter: self.rafter * part,
            hip: self.hip * part,
            rafter_top: self.rafter_top * part,
            hip_top: self.hip_top * part,
            ..self
        }
    }
}

/// A high thin board that bends turns over: the share of its strength it keeps is `free` times
/// its width squared by its height and by the length its pressed edge is free; where the other
/// edge is held all along, that many times `held[0]` of the length by the height and `held[1]`
/// of the height by the length (SP 64, 6.14).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Turns {
    free: f64,
    held: [f64; 2],
}

/// A force on a bolt in wood: across the grain and along it.
pub type OnGrain = [f64; 2];

impl Timber {
    /// The share of its strength a bolt of `d` mm keeps under a force at an angle to the grain;
    /// `more` degrees more to that of the other piece.
    pub fn at_angle(&self, d: f64, [across, along]: OnGrain, more: f64) -> f64 {
        const STEP_DEG: [f64; 4] = [0.0, 30.0, 60.0, 90.0];
        let k = self.bolts_mm.iter().position(|x| *x == d).unwrap_or(0);
        let deg = libm::atan2(across.abs(), along.abs()) / core::f64::consts::PI * 180.0;
        between(
            &STEP_DEG,
            |i| self.bolt.across[k][i],
            (deg + more).min(90.0),
        )
    }

    /// The share of its strength in bending a board `b` by `h` keeps whose pressed edge is free
    /// over `l`; `held`: the other edge is held all along.
    pub fn turns(&self, b: f64, h: f64, l: f64, held: bool) -> f64 {
        let l = l.max(1.0);
        let k = match held {
            true => (self.turns.held[0] * l / h + self.turns.held[1] * h / l).max(1.0),
            false => 1.0,
        };
        (self.turns.free * b * b / (l * h) * k).min(1.0)
    }
}

/// How much of the strength is left by how long the load lasts.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lasts {
    pub always: f64,
    pub snow: f64,
    pub wind: f64,
    pub short: f64,
}

/// The buckling of timber: `1 - a (l / 100)^2` up to the limit, `big / l^2` above it.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stable {
    pub a: f64,
    pub limit: f64,
    pub big: f64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Slender {
    post: f64,
    other: f64,
}

/// A bolt: `own[0] d^2 + own[1] a^2`, at most `own[2] d^2`; `side c d` for the wood of two
/// boards side by side, `middle c d` and `outer a d` for that of a member between two others.
/// Kilonewtons and centimetres, one plane. By its diameter the share of that at 0, 30, 60 and
/// 90 degrees to the grain (SP 64, table 19).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bolt {
    pub own: [f64; 3],
    pub side: f64,
    pub middle: f64,
    pub outer: f64,
    across: Vec<[f64; 4]>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Nail {
    pub d_mm: f64,
    pub l_mm: f64,
    pub own: [f64; 3],
    pub side: f64,
    pub pull_mpa: f64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Angles {
    /// What is left of the strength their maker has found for the calculation, before the share
    /// for how long the load lasts.
    pub part: f64,
    /// Their nails: into a board of 50 mm from both its sides no deeper than two thirds of it.
    pub d_mm: f64,
    pub l_mm: f64,
    pub made: Vec<Angle>,
    /// The same with longer nails, for wood thick enough: what the wind tears off the rafters at
    /// the ends of a gable and of a shed is more than the short ones hold.
    pub long: LongNails,
    /// Those of a wide corner, 135 degrees, with no rib in it.
    pub open: Vec<Angle>,
}

/// Angles with nails so long: from both sides of a member no deeper than so much of it, and with so
/// much wood left behind them in what is under it.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LongNails {
    pub l_mm: f64,
    pub deep: f64,
    pub behind_mm: f64,
    pub made: Vec<Angle>,
}

impl LongNails {
    /// Whether they may go into a member `wide` that is nailed from both its sides, on wood `under`
    /// it.
    pub fn go_into(&self, m: &Angle, [wide, under]: [f64; 2]) -> bool {
        let into = self.l_mm - m.t_mm;
        into <= self.deep * wide && into + self.behind_mm <= under
    }
}

/// A steel angle, its legs and how wide it is, the nails through one leg and the other, and what
/// two of them take: off what is under them, and along it.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Angle {
    pub leg_mm: f64,
    pub wide_mm: f64,
    pub t_mm: f64,
    pub nails: [u32; 2],
    pub lift_kn: f64,
    pub slide_kn: f64,
}

/// The hangers of jack rafters: the screws of the plate behind one, how far they are from each
/// other along the grain and across it, how long its shelf is along the rafter, and the bolts
/// one of which goes through its cheeks.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hanger {
    pub screw: Screw,
    pub apart_mm: [f64; 2],
    pub shelf_mm: f64,
    pub bolts_mm: Vec<f64>,
}

/// A screw, with so much of its length in thread.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Screw {
    pub d_mm: f64,
    pub l_mm: f64,
    pub thread_mm: f64,
    pub pull_mpa: f64,
}

/// Studs that stand in the concrete: how thick with the area of each, what they take, how deep
/// they go and how wide the washers on the wood are.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Studs {
    pub made: Vec<[f64; 2]>,
    pub pull_mpa: f64,
    pub cut_mpa: f64,
    pub deep_mm: f64,
    pub washer_mm: f64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Steel {
    pub yield_mpa: f64,
    pub gamma_m: f64,
    pub gamma_c: f64,
    pub e_mpa: f64,
    pub g_mpa: f64,
    pub density_kg_m3: f64,
    slender: Slender,
    /// What a channel keeps of its strength at least when its lower flange is pressed and its
    /// upper one is held by the battens or the rafters welded to it.
    pub turns_held: f64,
    pub gives_kn_mm: Gives,
    pub profiles: Vec<Steelwork>,
    sections: BTreeMap<String, Vec<[u32; 2]>>,
    batten: BTreeMap<String, Battens<[u32; 2]>>,
    pub weld: Weld,
    pub foot: Shoe,
    pub cap: Cap,
    /// The legs of the short angles on purlins that rafters are welded to, and how thick they
    /// are, the small ones first.
    pub cleat: Vec<[f64; 2]>,
    pub embedded: Embedded,
    pub studs: Studs,
}

/// The battens under a covering: how far apart, and what they may be of, the cheap ones first.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Battens<T> {
    step_mm: f64,
    made: Vec<T>,
}

/// A channel bent of a sheet with lips, a rolled beam or a tube with flat sides.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Steelwork {
    pub name: String,
    pub h: f64,
    pub b: f64,
    pub t: f64,
    /// The thickness of the flanges of a rolled beam; a channel has one thickness all over.
    #[serde(default)]
    pub flange: Option<f64>,
    pub area: f64,
    pub ix: f64,
    pub iy: f64,
    /// From the back of the web to the middle of the section.
    pub cy: f64,
    #[serde(default)]
    pub tube: bool,
}

/// The straps across the rafters of a gable, the narrow ones first: how wide and thick, mm, and
/// the section without its holes, mm2; what that takes by the square millimetre, and a nail in
/// the side of a timber rafter.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Straps {
    timber: Vec<[f64; 3]>,
    steel: Vec<[f64; 3]>,
    pub mpa: f64,
    pub nail: StrapNail,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StrapNail {
    pub d_mm: f64,
    pub l_mm: f64,
    pub newtons: f64,
}

impl Straps {
    pub fn made(&self, m: RafterKind) -> &[[f64; 3]] {
        match m {
            RafterKind::Timber => &self.timber,
            RafterKind::Steel => &self.steel,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Weld {
    pub leg_mm: f64,
    pub beta: f64,
    pub mpa: f64,
    pub least_mm: f64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
/// How thick the plate of a shoe on the concrete is, and those upright on it.
pub struct Shoe {
    pub thick_mm: f64,
    pub side_mm: f64,
    /// Of the welds between them.
    pub leg_mm: f64,
}

/// A steel plate on the head of a timber post, longer than the head: how long it may be along
/// what the post bears, and how thick at least.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cap {
    pub long_mm: Vec<f64>,
    pub least_mm: f64,
}

/// A plate cast into the corner of the concrete with bars along both beams there: their
/// strength, and how many of their diameters they go in.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Embedded {
    pub bars: u32,
    pub bars_mm: Vec<f64>,
    pub mpa: f64,
    pub long_d: f64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Price {
    pub timber_m3: f64,
    pub glued_m3: f64,
    pub steel_kg: f64,
    pub post: f64,
    pub line_m: f64,
    /// What a kilonewton of thrust at the foot of one rafter costs in anchors.
    pub push_kn: f64,
}

/// The rules, read once.
pub fn rules() -> &'static Rules {
    static R: OnceLock<Rules> = OnceLock::new();
    R.get_or_init(|| {
        serde_json::from_str(TEXT).expect("data/rafters.json holds the numbers of the rafters")
    })
}

/// The hash of the rules and of the norm package beside them: a frame chosen by others is
/// chosen anew.
pub fn rules_hash(norms: &Sha256Hex) -> Sha256Hex {
    static H: OnceLock<Sha256Hex> = OnceLock::new();
    let own = H.get_or_init(|| sha256_hex(TEXT.as_bytes()));
    sha256_hex(format!("{} {}", own.as_str(), norms.as_str()).as_bytes())
}

/// The highest beam that is sawn, not glued, and the name of a glued one.
const SAWN_MM: f64 = 250.0;
pub const GLUED: &str = "glued";

impl Rules {
    /// The longest piece of a section there is.
    pub fn stock(&self, made: &Made) -> f64 {
        match &made.name {
            Some(n) if n == GLUED => self.layout.glued_mm,
            _ => self.layout.stock_mm,
        }
    }

    /// The strength of steel in bending, MPa.
    pub fn steel(&self) -> f64 {
        self.steel.yield_mpa / self.steel.gamma_m * self.steel.gamma_c
    }

    /// The longest plate there is on the head of a post.
    pub fn cap(&self) -> f64 {
        self.steel.cap.long_mm.iter().copied().fold(0.0, f64::max)
    }

    /// How the feet give way.
    pub fn gives(&self, m: RafterKind) -> Gives {
        match m {
            RafterKind::Timber => self.timber.gives_kn_mm,
            RafterKind::Steel => self.steel.gives_kn_mm,
        }
    }

    /// What the rafters are made of in a country where the user has not said it.
    pub fn material(&self, code: Option<&str>) -> RafterKind {
        let own = code.and_then(|c| self.country.get(c));
        *own.unwrap_or_else(|| &self.country["other"])
    }

    /// The part of a span of `l` mm a member may sag.
    pub fn sag(&self, l: f64) -> f64 {
        l / between(&self.sag.spans_m, |i| self.sag.parts[i], l / 1000.0)
    }

    /// The most slender a member may be.
    pub fn slender(&self, m: RafterKind, kind: PartKind) -> f64 {
        let s = match m {
            RafterKind::Timber => &self.timber.slender,
            RafterKind::Steel => &self.steel.slender,
        };
        if kind == PartKind::Post {
            s.post
        } else {
            s.other
        }
    }

    /// The sections a kind of member may have, the cheap ones first.
    pub fn sections(&self, m: RafterKind, kind: PartKind) -> Vec<Profile> {
        let key = match kind {
            PartKind::Edge => "edge",
            PartKind::Hip => "hip",
            PartKind::Valley => "valley",
            PartKind::Purlin => "purlin",
            PartKind::Ridge => "ridge",
            PartKind::Post => "post",
            PartKind::Girder => "girder",
            _ => "rafter",
        };
        match m {
            RafterKind::Timber => {
                let rows = &self.timber.sections[key];
                rows.iter().map(|r| self.board(*r)).collect()
            }
            RafterKind::Steel => {
                let rows = &self.steel.sections[key];
                rows.iter().map(|r| self.steelwork(*r)).collect()
            }
        }
    }

    /// A plate so high that lies on the concrete under the rafters.
    pub fn plate(&self, high: f64) -> Profile {
        let wide = self.timber.plate_wide_mm as u32;
        let mut p = self.board([1, wide, high.round().max(1.0) as u32]);
        p.made.name = None;
        p
    }

    /// The battens for tiles, or for sheets: how far apart they are and what they may be of.
    pub fn battens(&self, m: RafterKind, tiles: bool) -> (f64, Vec<Profile>) {
        let key = if tiles { "tile" } else { "sheet" };
        match m {
            RafterKind::Timber => {
                let b = &self.timber.batten[key];
                (b.step_mm, b.made.iter().map(|r| self.board(*r)).collect())
            }
            RafterKind::Steel => {
                let b = &self.steel.batten[key];
                (
                    b.step_mm,
                    b.made.iter().map(|r| self.steelwork(*r)).collect(),
                )
            }
        }
    }

    /// The board along the edge of a gable; of steel it is of the battens.
    pub fn barge(&self, m: RafterKind, p: &Profile) -> Profile {
        match m {
            RafterKind::Timber => self.board(self.timber.barge),
            RafterKind::Steel => p.clone(),
        }
    }

    /// What lies in the place of a batten where the roof goes out beyond a gable, as high as
    /// it: wider boards, from the narrowest; of steel two of them side by side.
    pub fn wider(&self, m: RafterKind, p: &Profile) -> Vec<Profile> {
        if m == RafterKind::Steel {
            let own = |c: &Steelwork| p.made.name.as_ref() == Some(&c.name);
            let k = self.steel.profiles.iter().position(own);
            return k
                .map(|k| self.steelwork([2, k as u32]))
                .into_iter()
                .collect();
        }
        let of = |b: &u32| self.board([1, *b, p.high.round() as u32]);
        let all = self.timber.batten_wide_mm.iter();
        all.filter(|b| f64::from(**b) > p.side).map(of).collect()
    }

    fn board(&self, [n, b, h]: [u32; 3]) -> Profile {
        let (count, b, h) = (f64::from(n), f64::from(b), f64::from(h));
        let wide = count * b;
        let t = &self.timber;
        // Boards side by side are boards; a beam is as strong as it is thick.
        let bend = match b {
            b if b > 130.0 => t.bend_mpa.thick,
            b if b >= 110.0 => t.bend_mpa.beam,
            _ => t.bend_mpa.board,
        };
        Profile {
            made: Made {
                n,
                b_mm: b,
                h_mm: h,
                t_mm: None,
                flange_mm: None,
                tube: false,
                // No tree gives a beam higher than this: it is glued of boards.
                name: (h > SAWN_MM).then(|| GLUED.to_string()),
            },
            area: wide * h,
            iy: wide * h * h * h / 12.0,
            iz: count * h * b * b * b / 12.0,
            wy: wide * h * h / 6.0,
            wz: count * h * b * b / 6.0,
            web: wide * h / 1.5,
            it: count * crate::scheme::torsion_constant(b, h),
            side: wide,
            high: h,
            strong: bend,
        }
    }

    fn steelwork(&self, [n, k]: [u32; 2]) -> Profile {
        let c = &self.steel.profiles[k as usize];
        let (count, two) = (f64::from(n), n > 1);
        // Two channels stand toe to toe and make a box.
        let off = c.b - c.cy;
        let iz = if two {
            2.0 * (c.iy + c.area * off * off)
        } else {
            c.iy
        };
        let far = if two { c.b } else { c.b - c.cy };
        let it = match c.flange {
            // SP 16, annex Zh: 1.29 thirds of the sum over the plates.
            Some(f) => 1.29 / 3.0 * (2.0 * c.b * f * f * f + (c.h - 2.0 * f) * c.t * c.t * c.t),
            None if two || c.tube => {
                let wide = if two { 2.0 * c.b } else { c.b };
                let (w, h) = (wide - c.t, c.h - c.t);
                4.0 * (w * h) * (w * h) * c.t / (2.0 * (w + h))
            }
            None => c.area * c.t * c.t / 3.0,
        };
        Profile {
            made: Made {
                n,
                b_mm: c.b,
                h_mm: c.h,
                t_mm: Some(c.t),
                flange_mm: c.flange,
                tube: c.tube,
                name: Some(c.name.clone()),
            },
            area: count * c.area,
            iy: count * c.ix,
            iz,
            wy: count * c.ix / (c.h / 2.0),
            wz: iz / far,
            web: count * if c.tube { 2.0 } else { 1.0 } * c.h * c.t,
            it,
            side: count * c.b,
            high: c.h,
            strong: self.steel(),
        }
    }
}

/// A section worked out, mm.
#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    pub made: Made,
    pub area: f64,
    /// About the level axis and about the upright one.
    pub iy: f64,
    pub iz: f64,
    pub wy: f64,
    pub wz: f64,
    /// The area the shear is reckoned over.
    pub web: f64,
    pub it: f64,
    pub side: f64,
    pub high: f64,
    /// Its strength in bending, MPa: of timber before the share by how long the load lasts.
    pub strong: f64,
}

impl Profile {
    /// One board of those that stand side by side.
    pub fn one(&self) -> Profile {
        let n = f64::from(self.made.n);
        Profile {
            made: Made {
                n: 1,
                ..self.made.clone()
            },
            area: self.area / n,
            iy: self.iy / n,
            iz: self.iz / n,
            wy: self.wy / n,
            wz: self.wz / n,
            web: self.web / n,
            it: self.it / n,
            side: self.side / n,
            ..self.clone()
        }
    }

    /// Its weight, N/mm.
    pub fn weight(&self, density: f64) -> f64 {
        self.area * density * 9.806_65 * 1e-9
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_numbers_of_the_rafters() {
        let r = rules();
        assert_eq!(r.material(Some("th")), RafterKind::Steel);
        assert_eq!(r.material(Some("fr")), RafterKind::Timber);
        // SP 20, table D.1, rooms up to 6 m high: 1/150 of 3 m, 1/200 of 6 m, 1/250 of 12 m,
        // between them on a line.
        assert_eq!(r.sag(3000.0), 20.0);
        assert!((r.sag(4500.0) - 4500.0 / 175.0).abs() < 1e-9);
        assert_eq!(r.sag(9000.0), 40.0);
        // 0.38 kPa over a town, 5 m up: 0.38 * 0.5 * 2.22.
        assert!((r.wind.at(0.38, 4.0) - 0.4218).abs() < 1e-9);
        assert!((r.wind.at(0.38, 7.5) - 0.38 * 0.575 * 2.14).abs() < 1e-9);
        assert_eq!(r.wind.on(Zone::G, 15.0), [-0.8, 0.2]);
        // A bolt of 16 mm at 0, 45 and 90 degrees to the grain.
        let k = [[0.0, 5.0], [5.0, -5.0], [5.0, 0.0]].map(|f| r.timber.at_angle(16.0, f, 0.0));
        assert!((k[0] - 1.0).abs() + (k[1] - 0.8).abs() + (k[2] - 0.65).abs() < 1e-9);
        assert!((r.wind.on(Zone::H, 22.5)[0] + 0.25).abs() < 1e-9);
        // Sections from the cheap ones up, each with its numbers.
        for m in [RafterKind::Timber, RafterKind::Steel] {
            for k in [
                PartKind::Rafter,
                PartKind::Hip,
                PartKind::Purlin,
                PartKind::Ridge,
                PartKind::Post,
                PartKind::Valley,
                PartKind::Girder,
            ] {
                let all = r.sections(m, k);
                assert!(all.windows(2).all(|w| w[0].area <= w[1].area * 1.35));
            }
        }
        let b = r.board([2, 50, 200]);
        assert!((b.wy - 666_666.7).abs() < 0.1 && (b.iy - 66_666_666.7).abs() < 0.1);
        // Two channels 100x50x20x3.2 toe to toe: 2 (24.5 + 7.007 * 3.14^2) cm4.
        let c = r.steelwork([2, 2]);
        assert!((c.iz / 1e4 - 187.2).abs() < 0.1, "{}", c.iz);
        // Every profile by its plates: the area within 3 % of the sheet it is bent of, or of
        // the web and the flanges with their roundings; a tube by its four sides, rounded at
        // the corners by twice their thickness.
        for p in &r.steel.profiles {
            let area = match p.flange {
                Some(f) => 2.0 * p.b * f + (p.h - 2.0 * f) * p.t,
                None if p.tube => {
                    let of = |b: f64, h: f64| b * h * h * h / 12.0;
                    let (b, h) = (p.b - 2.0 * p.t, p.h - 2.0 * p.t);
                    let (ix, iy) = (of(p.b, p.h) - of(b, h), of(p.h, p.b) - of(h, b));
                    assert!((p.ix / ix - 1.0).abs() < 0.09, "{}", p.name);
                    assert!((p.iy / iy - 1.0).abs() < 0.09, "{}", p.name);
                    2.0 * (p.b + p.h - 2.0 * p.t) * p.t - 2.576 * p.t * p.t
                }
                None => {
                    let lip = if p.b < 50.0 { 15.0 } else { 20.0 };
                    (p.h + 2.0 * p.b + 2.0 * lip - 8.0 * p.t) * p.t
                }
            };
            assert!((p.area / area - 1.0).abs() < 0.035, "{} {area}", p.name);
        }
    }
}
