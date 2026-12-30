// SPDX-License-Identifier: AGPL-3.0-or-later
//! The timber or steel frame of a pitched roof (`roof.run`, PR 5.7): what `roof.json` of a run
//! `runs/roof-<hash>/` holds. The model stays as it is; the drawing of the roof, its schedule
//! and its members in `model.ifc` are made from this file while it is of the roof that stands.
//!
//! Heights are those of the project, mm; forces are design ones, kN and kNm.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::solid::{sub, Solid, P3};
use crate::{content_hash, Project, RofId, Sha256Hex};

/// The file of a run and the beginning of its name.
pub const ROOF: &str = "roof.json";
pub const ROOF_PREFIX: &str = "roof-";

/// What the rafters are made of.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum RafterKind {
    Timber,
    Steel,
}

/// The frame of one roof.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoofFrame {
    pub roof: RofId,
    /// [`roof_inputs_hash`] of the project it was made for, and the hash of the numbers it was
    /// chosen by.
    pub made_for: Sha256Hex,
    pub rules: Sha256Hex,
    pub material: RafterKind,
    /// What the rafters of the country are of, where nobody asked for another thing and that
    /// does not hold this roof.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instead: Option<RafterKind>,
    pub spacing_mm: i64,
    /// What the place brings: with the numbers of now it has to be the same.
    pub given: RoofGiven,
    /// What it carries, kPa.
    pub loads: RoofLoads,
    /// How much higher it lies than the lines of the slopes in the model: on its plate, or on
    /// its shoes, a rafter clears the edge of the concrete.
    pub lift_mm: i64,
    /// From one batten to the next, along the slope.
    pub batten_step_mm: i64,
    pub parts: Vec<Part>,
    pub members: Vec<Member>,
    /// The straps that keep the rafters of a gable or a shed upright.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub braces: Vec<Brace>,
    pub joints: Vec<Joint>,
    /// What comes down to the concrete, by its places.
    pub feet: Vec<Foot>,
    /// What it does to the concrete at those places under each of its loads, sideways too (PR 5.4).
    #[serde(default, skip_serializing_if = "Brings::is_empty")]
    pub brings: Brings,
    /// What has to stand in the concrete before it is poured.
    pub sets: Vec<Set>,
    /// The joints as they are made, one of each kind.
    pub details: Vec<Detail>,
    pub summary: RoofSummary,
}

/// What the place of the house says of its roof.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoofGiven {
    /// The snow on the ground and the wind over open ground, kPa.
    pub snow_kpa: f64,
    pub wind_kpa: f64,
    /// Under the roofs of a country without snow it is hot and damp: timber is weaker there.
    pub hot: bool,
    /// Tiles lie on it, or sheets.
    pub tiles: bool,
}

/// The loads by the square metre: characteristic values.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoofLoads {
    /// The covering with its ceiling, by the slope: the heaviest, and the lightest one the
    /// wind may lift.
    pub heavy_kpa: f64,
    pub light_kpa: f64,
    /// By the plan: even snow, on the slope along the eaves too when that is another one, and
    /// the men who mend the roof.
    pub snow_kpa: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snow_edge_kpa: Option<f64>,
    pub repair_kpa: f64,
    /// The pressure of the wind at the ridge.
    pub wind_kpa: f64,
}

/// What a member is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PartKind {
    /// From the eaves to the ridge.
    Rafter,
    /// At the end of a gable: it carries the eaves of the gable too.
    Edge,
    /// From the eaves to a hip, or from a valley up.
    Jack,
    Hip,
    /// Under the line where two slopes fall to each other.
    Valley,
    Purlin,
    Ridge,
    Post,
    /// Under a post where no concrete is: from one concrete beam to the next.
    Girder,
    /// On the concrete, under the feet of the rafters.
    Plate,
    /// Across the rafters, under the covering.
    Batten,
    /// At a gable in the place of the battens: from a rafter inside over the last one to the
    /// edge of the roof.
    Lookout,
    /// Along the ends of those.
    Barge,
    /// A steel strap from the wall to the ridge over the rafters of a gable or a shed.
    Brace,
}

/// A section: so many boards or tubes side by side, or channels toe to toe, each so wide and so
/// high.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Made {
    pub n: u32,
    pub b_mm: f64,
    pub h_mm: f64,
    /// The thickness of a channel, or of the web of a rolled beam with that of its flanges, and
    /// its name in the shop; `glued` of a beam glued of boards.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub t_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flange_mm: Option<f64>,
    /// A steel tube with four flat sides.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub tube: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// A strap in the plane of a slope: from over the wall to the ridge, or to the line where the
/// slope bends, over the tops of the rafters.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Brace {
    pub mark: String,
    pub a: [i64; 3],
    pub b: [i64; 3],
}

/// Why a section is as large as it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    Bend,
    Shear,
    Sag,
    Crush,
    Slender,
    /// The least one there is, or the height of what leans on it.
    Least,
}

/// Members of one kind, section and length: a line of the schedule.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Part {
    pub mark: String,
    pub kind: PartKind,
    pub made: Made,
    /// The longest piece to cut it from; how far from its foot it is spliced, when it is longer
    /// than what the yard sells.
    pub length_mm: i64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub splices_mm: Vec<i64>,
    pub count: u32,
    /// How much of the strength, or of the sag allowed, the one used the most needs.
    pub used: f64,
    pub why: Why,
    /// Its largest moment, shear and thrust.
    pub m_knm: f64,
    pub v_kn: f64,
    pub n_kn: f64,
    /// All of them together.
    pub kg: f64,
}

/// A member in its place, from its lower end to the upper one, along its underside; its corners
/// are those of [`bodies`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Member {
    pub mark: String,
    pub a: [i64; 3],
    pub b: [i64; 3],
    #[serde(default, skip_serializing_if = "both_square")]
    pub ends: [End; 2],
    /// Of an upper end along the side of another member: so much of the sharp corner of the side
    /// that goes on farther is cut off, square to that end, where a third one is in its way.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tip_mm: Option<i64>,
    /// Where the roof bends its two pieces meet in a cut that leans: how much farther out than
    /// the lower edge of the member the upper one goes at each end, seen from above. Of a post
    /// under a hip: how much higher its head is on the side it is turned to than on the other.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lean_mm: Option<[i64; 2]>,
    /// The level cuts it rests by.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub seats: Vec<Seat>,
    /// Of a hip beyond the wall: as far in as it is cut up from below, and by how much.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tail_mm: Option<[i64; 2]>,
    /// Of a beam under a post: how far along from each of its ends and how deep there its upper
    /// corner is cut off, as steep as the battens that come down over the wall to it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub over_mm: Option<[[i64; 2]; 2]>,
    /// Of a post: which way its deeper side looks, degrees from X, an eighth of a turn at the
    /// least.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_deg: Option<i64>,
    /// The back of a channel, with the shoes the member is welded to, looks to its left; else to
    /// its right.
    #[serde(default, skip_serializing_if = "is_right")]
    pub back_left: bool,
}

/// How a member ends, as it is seen from above.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum End {
    /// Square to it as seen from above.
    #[default]
    Square,
    /// Along the side of another at forty-five degrees: as one looks from its lower end to the
    /// upper one, its left side goes on farther, or its right one.
    Left,
    Right,
    /// Two cuts that meet on its axis: into a corner.
    Point,
}

fn is_right(left: &bool) -> bool {
    !*left
}

fn both_square(e: &[End; 2]) -> bool {
    *e == [End::Square; 2]
}

/// A level cut in the underside of a member: its outer end so far from the lower end of the
/// member, seen from above, so long at the most, and how high it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Seat {
    pub at_mm: i64,
    pub long_mm: i64,
    pub z_mm: i64,
}

/// Where members meet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JointKind {
    /// Two rafters on each other at the ridge.
    Ridge,
    /// A rafter on the plate over the wall.
    Eaves,
    /// The plate to the concrete under it.
    Anchor,
    /// A rafter over a purlin on its way, or on a plate over a beam inside the house.
    Middle,
    Beam,
    /// The line where a member goes on at another slope.
    Break,
    /// Two pieces of a member longer than what the yard sells: between covers, or, of a timber
    /// beam on posts, on the head of one of them.
    Splice,
    /// A jack rafter at a hip or, `of` a valley, at that; the same of the two ends of a hip.
    Jack,
    HipFoot,
    HipTop,
    PostTop,
    /// A post on the concrete or, `of` a girder, on that beam of the roof.
    PostFoot,
    /// A batten over a rafter.
    Batten,
    /// The end of a strap on a rafter.
    Brace,
}

impl JointKind {
    /// The name of one that says itself what it is of: at a valley, and at a beam under a post.
    pub fn named(self, of: Option<PartKind>) -> Option<&'static str> {
        Some(match (self, of?) {
            (JointKind::Jack, PartKind::Valley) => "jack_valley",
            (JointKind::HipFoot, PartKind::Valley) => "valley_foot",
            (JointKind::HipTop, PartKind::Valley) => "valley_top",
            (JointKind::PostFoot, PartKind::Girder) => "post_girder",
            (JointKind::Beam, PartKind::Girder) => "girder_end",
            _ => return None,
        })
    }
}

/// A joint: the largest force of its kind, and what holds it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Joint {
    pub kind: JointKind,
    /// What meets there, where the kind does not tell it: the member that bends or is spliced, a
    /// valley, a beam of the roof under a post.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub of: Option<PartKind>,
    /// Its section.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub made: Option<Made>,
    /// The members above the place, by their marks, where not all of that kind and section are
    /// joined alike.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub marks: Vec<String>,
    pub count: u32,
    /// The largest forces there, kN: what presses its members together or on what is under
    /// them, what pulls them apart, what moves one along the other.
    pub press_kn: f64,
    pub pull_kn: f64,
    pub shear_kn: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub m_knm: Option<f64>,
    pub held: Vec<Fix>,
    pub used: f64,
}

/// What holds a joint.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Fix {
    /// Steel angles, so many of them, with a leg on each of the two members and `deg` between
    /// the legs; so many nails through one leg and through the other.
    Angles {
        n: u32,
        deg: u32,
        leg_mm: f64,
        wide_mm: f64,
        t_mm: f64,
        nails: [u32; 2],
        d_mm: f64,
        l_mm: f64,
    },
    /// Two boards, or two steel plates, on both sides of the joint, so high and so long, with
    /// bolts on each side of it; the ends of the two pieces under them may have to be fitted to
    /// each other, to press on each other.
    Covers {
        steel: bool,
        bolts: Bolted,
        t_mm: f64,
        high_mm: f64,
        long_mm: f64,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        fitted: bool,
    },
    /// Steel plates on both sides of a hip at its top, so high and so long along the hip from
    /// the point it ends in, with the bolts through it; they are welded to those of the hip
    /// beside it and to a pair on the ridge, so long, with bolts of its own. A shelf between
    /// them is what the hip lies on. At the top of a valley that, and all else that ends there,
    /// has such plates too.
    Bent {
        hip: Bolted,
        t_mm: f64,
        high_mm: f64,
        long_mm: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        shelf: Option<Shelf>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ridge: Option<OnRidge>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        short: Option<ShortHip>,
    },
    /// So many nails right through a batten into the rafter under it, or so many screws.
    Nails {
        n: u32,
        d_mm: f64,
        l_mm: f64,
    },
    Screws {
        n: u32,
        d_mm: f64,
        l_mm: f64,
    },
    /// A steel plate on the head of a post, so long along what it bears and so wide, with plates
    /// `side_mm` thick welded to it above and below and so many bolts through them into the post,
    /// and as many into what it bears.
    Cap {
        n: u32,
        d_mm: f64,
        long_mm: f64,
        wide_mm: f64,
        t_mm: f64,
        side_mm: f64,
    },
    /// A steel hanger welded of plates so thick for the end of a rafter at the side of a hip or of
    /// a valley. A plate so wide along that and so high is on its side with so many screws in
    /// `rows`, the lowest so far over the underside of the rafter, so far from the next along the
    /// one and upright. A shelf goes so far under the rafter, and on both sides of that stand
    /// cheeks, so long and so high over the shelf, with a bolt through them so far from its end.
    Hanger {
        t_mm: f64,
        wide_mm: f64,
        high_mm: f64,
        n: u32,
        rows: u32,
        d_mm: f64,
        l_mm: f64,
        low_mm: f64,
        apart_mm: [f64; 2],
        shelf_mm: f64,
        cheek_mm: [f64; 2],
        bolt_mm: f64,
        first_mm: f64,
        up_mm: f64,
    },
    /// Studs that stand in the concrete, one every so many millimetres, so deep, with washers so
    /// wide.
    Studs {
        d_mm: f64,
        step_mm: i64,
        deep_mm: f64,
        washer_mm: f64,
    },
    /// A steel shoe: a plate so long, so wide and so thick on so many studs in the concrete,
    /// plates `side_mm` thick welded upright to it, and so many bolts through them and the
    /// member; its seat so high over the concrete.
    Shoe {
        n: u32,
        d_mm: f64,
        long_mm: f64,
        wide_mm: f64,
        t_mm: f64,
        side_mm: f64,
        bolts: u32,
        bolt_mm: f64,
        high_mm: f64,
    },
    /// Such a shoe welded to a steel plate that is cast into the concrete, with so many bars
    /// welded to it, half of them along each of the two beams that meet there.
    Embedded {
        n: u32,
        d_mm: f64,
        bar_mm: f64,
        long_mm: f64,
        wide_mm: f64,
        t_mm: f64,
        side_mm: f64,
        bolts: u32,
        bolt_mm: f64,
        high_mm: f64,
    },
    /// A weld of this leg, at least so long.
    Weld {
        leg_mm: f64,
        long_mm: f64,
    },
    /// Steel plates so thick, so high and so long on both sides, welded all round.
    WeldPlates {
        leg_mm: f64,
        t_mm: f64,
        high_mm: f64,
        long_mm: f64,
        /// Under them the two ends are welded to each other through their whole thickness.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        butt: bool,
    },
}

/// Bolts in so many rows along a member, the outer ones `rows_mm` from each other, the first
/// column so far from the joint, `apart_mm` from column to column.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bolted {
    pub n: u32,
    pub rows: u32,
    pub d_mm: f64,
    pub first_mm: f64,
    pub apart_mm: f64,
    pub rows_mm: f64,
}

/// The plates on both sides of the end of a ridge, or of the whole of a short one, from hip to
/// hip.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OnRidge {
    pub bolts: Bolted,
    pub long_mm: f64,
    /// Over the end of the ridge: by it the plates with the hips in them hang on that; or under
    /// it, where it hangs on them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shelf: Option<Shelf>,
}

/// The steel plates on both sides of a hip that goes up from the top of a valley to a higher ridge
/// and is too short for bolts at both its ends: so thick, so high and so long along it from the
/// place its lower end comes to, to that of its upper one, welded to the others at both. A shelf
/// between them is what the wood lies on, and so many bolts, one over another so far up along it,
/// go through that where it is long enough for them. Without a shelf there is no wood there.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShortHip {
    pub t_mm: f64,
    pub high_mm: f64,
    pub long_mm: f64,
    pub n: u32,
    pub d_mm: f64,
    pub at_mm: f64,
    pub rows_mm: f64,
    pub shelf: Shelf,
}

/// A plate welded across between two others, or over them: so thick and so long along the
/// member it presses.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shelf {
    pub t_mm: f64,
    pub long_mm: f64,
    /// The ridge hangs on the hips: it is over the hip then, and under the ridge.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub on_hips: bool,
}

/// Something that stands in the concrete before it is poured, at its place on the top of it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Set {
    pub at: [i64; 3],
    pub kind: SetKind,
    /// Of a stud its thickness, of a plate its side.
    pub size_mm: f64,
    /// How far down a stud goes into the concrete (PR 5.4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deep_mm: Option<f64>,
    /// The bars welded to a plate from below.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bars: Vec<CastBar>,
}

/// A bar under a plate cast into the concrete: its middle in the house, with sharp corners.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CastBar {
    pub d_mm: f64,
    pub line: Vec<P3>,
}

impl Set {
    /// All of it that goes down into the concrete, where the bars of that lie: the middles of
    /// round bodies and how thick each is.
    pub fn in_concrete(&self) -> Vec<CastBar> {
        let top = self.at.map(|v| v as f64);
        let stud = self.deep_mm.filter(|_| self.kind == SetKind::Stud);
        let stud = stud.map(|deep| CastBar {
            d_mm: self.size_mm,
            line: vec![top, [top[0], top[1], top[2] - deep]],
        });
        stud.into_iter().chain(self.bars.iter().cloned()).collect()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SetKind {
    Stud,
    Plate,
}

/// A joint as it is made. Its places are told from the point `at`: X along the way `turn_deg`
/// in plan, Y to the left of that, Z up; a tenth of a millimetre is the least that is told.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Detail {
    pub kind: JointKind,
    /// The member and its section, where [`Joint`] tells them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub of: Option<PartKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub made: Option<Made>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub marks: Vec<String>,
    pub at: [i64; 3],
    pub turn_deg: i64,
    /// How much around the point is drawn: along X before it and beyond it, to each side of it,
    /// and down from it; a member that goes on is broken off there.
    pub reach_mm: [i64; 4],
    /// The members that are drawn, by their places in the frame.
    pub members: Vec<usize>,
    pub things: Vec<Thing>,
    pub pins: Vec<Pin>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub seams: Vec<Seam>,
}

impl Detail {
    /// Whether it shows that joint.
    pub fn is_of(&self, j: &Joint) -> bool {
        self.kind == j.kind && self.of == j.of && self.made == j.made && self.marks == j.marks
    }

    /// A point of the house in the axes of the joint.
    pub fn local(&self, p: P3) -> P3 {
        let [u, v] = turned(self.turn_deg);
        let d = [0, 1, 2].map(|k| p[k] - self.at[k] as f64);
        [d[0] * u + d[1] * v, d[1] * u - d[0] * v, d[2]]
    }
}

/// What there is at a joint beside its members: an outline pushed through space.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Thing {
    pub what: What,
    /// How thick it is, where that has to be told.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub t_mm: Option<f64>,
    pub face: Vec<P3>,
    pub by: P3,
    /// It belongs to a joint of this kind beside this one, that is drawn with it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<JointKind>,
}

impl Thing {
    pub fn body(&self) -> Solid {
        Solid::pushed(&self.face, self.by)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
    Concrete,
    /// A steel angle with nails.
    Angle,
    /// A board over a joint, a steel plate over it.
    Board,
    Cover,
    /// Of a shoe: the plate on the concrete, those upright on it, the seat; of a hanger the
    /// plate behind it and its cheeks.
    Base,
    Side,
    Seat,
    Back,
    /// The plate on the head of a post.
    Cap,
    /// Across a gusset, under the member that stands on that.
    Rib,
    /// A plate welded at an angle to the one on the next member, and one across between two such
    /// that a member lies on, or that they hang by.
    Bent,
    Shelf,
    /// A plate that stands in the plane of what is welded to it, a short angle on a purlin.
    Gusset,
    Cleat,
    /// What carries the eaves of a gable, and the board along their ends; the battens that end
    /// where those begin.
    Lookout,
    Barge,
    Batten,
    Washer,
    Nut,
    /// The plate cast into the concrete.
    Cast,
}

/// What goes through: from its head to its point.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pin {
    pub what: PinKind,
    pub d_mm: f64,
    pub a: P3,
    pub b: P3,
}

impl Pin {
    pub fn long(&self) -> f64 {
        let d = [0, 1, 2].map(|i| self.b[i] - self.a[i]);
        (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
    }

    /// The straight parts of every bent bar, one after another.
    pub fn bars(all: &[Pin]) -> Vec<Vec<Pin>> {
        let mut out: Vec<Vec<Pin>> = Vec::new();
        for p in all.iter().filter(|p| p.what == PinKind::Bar) {
            let on = |bar: &&mut Vec<Pin>| bar.last().is_some_and(|q| q.b == p.a);
            match out.iter_mut().find(on) {
                Some(bar) => bar.push(*p),
                None => out.push(vec![*p]),
            }
        }
        out
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PinKind {
    Bolt,
    Nail,
    Screw,
    /// Up out of the concrete, with a nut on its upper end.
    Stud,
    /// A straight part of a bar in the concrete: where one ends the next one of a bent bar begins.
    Bar,
}

/// A weld along an edge.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Seam {
    pub leg_mm: f64,
    pub a: P3,
    pub b: P3,
}

/// A place where the roof stands on the concrete.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Foot {
    pub at: [i64; 3],
    pub kind: FootKind,
    /// Characteristic: the weight alone, and the most with snow or men.
    pub weight_kn: f64,
    pub most_kn: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FootKind {
    Plate,
    Beam,
    Post,
}

/// The forces of a roof on the concrete under it, by the cases of its loads, and how those cases
/// come together.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Brings {
    /// Of each case the forces on the concrete at each of the feet, kN along X, Y and Z: without
    /// factors, below zero along Z where the roof presses.
    pub cases: Vec<Vec<[f64; 3]>>,
    pub sums: Vec<Together>,
}

impl Brings {
    pub fn is_empty(&self) -> bool {
        self.sums.is_empty()
    }
}

/// Cases of a roof that are there together.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Together {
    /// Which they are, with the factors of their loads.
    pub parts: Vec<(usize, f64)>,
    /// What always lies on the roof, and nothing else.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub lasts: bool,
    /// The wind lifts the roof, and that weighs as little as it may.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub lifts: bool,
}

/// The few numbers to say first.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoofSummary {
    /// The parts by kind: how many, their section and the mark used the most.
    pub rafters: Told,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hips: Option<Told>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub valleys: Option<Told>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub purlins: Option<Told>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub posts: Option<Told>,
    pub kg: f64,
    /// The timber, m³.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub m3: Option<f64>,
    pub pieces: u32,
    pub used: f64,
    /// How high the top of its battens is at the ridge, by the zero of the house.
    pub top_mm: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Told {
    pub count: u32,
    pub made: Made,
    pub used: f64,
}

/// The hash of what the frame of a roof is made from: the roof, the walls and the storeys under
/// it, the concrete beams it stands on, the snow and what the user has said of its material and
/// of the wind.
pub fn roof_inputs_hash(p: &Project) -> Result<Sha256Hex, serde_json::Error> {
    let beams: Vec<Value> = p
        .structure
        .beams
        .iter()
        .filter(|b| b.kind == crate::BeamKind::Roof)
        .map(|b| {
            let of = p.lib.sections.iter().find(|s| s.id == b.section);
            let size = of.map(|s| [s.b_mm.0, s.h_mm.0]);
            let at = [&b.a, &b.b];
            serde_json::json!({"at": at, "level": b.level, "top": b.top_z_mm, "size": size})
        })
        .collect();
    content_hash(&serde_json::json!({
        "roofs": p.arch.roofs,
        "levels": p.levels,
        "grid": p.grid,
        "beams": beams,
        "snow": p.site.snow.as_ref().map(|s| &s.value),
        "country": p.design_settings.country,
        "rafters": p.design_settings.rafters,
        "norms": p.meta.norm_package,
    }))
}

/// The outlines of a section: the corners of each board, channel or beam of it, how far to the
/// left of its middle and how high over its underside.
pub fn outlines(made: &Made) -> Vec<Vec<[f64; 2]>> {
    let (b, h) = (made.b_mm, made.h_mm);
    let wide = f64::from(made.n) * b;
    let board = |i: u32| {
        let y = -wide / 2.0 + f64::from(i) * b;
        vec![[y, 0.0], [y + b, 0.0], [y + b, h], [y, h]]
    };
    // A flat is as thick as it is wide.
    let Some(t) = made.t_mm.filter(|t| *t < b) else {
        return (0..made.n).map(board).collect();
    };
    if let Some(f) = made.flange_mm {
        let (y, half) = (b / 2.0, t / 2.0);
        return vec![vec![
            [-y, 0.0],
            [y, 0.0],
            [y, f],
            [half, f],
            [half, h - f],
            [y, h - f],
            [y, h],
            [-y, h],
            [-y, h - f],
            [-half, h - f],
            [-half, f],
            [-y, f],
        ]];
    }
    if made.tube {
        // Each of them in two halves, that meet in its middle.
        let half = |i: u32, k: f64| -> Vec<[f64; 2]> {
            let mid = -wide / 2.0 + (f64::from(i) + 0.5) * b;
            let ring = [
                [0.0, 0.0],
                [b / 2.0, 0.0],
                [b / 2.0, h],
                [0.0, h],
                [0.0, h - t],
                [b / 2.0 - t, h - t],
                [b / 2.0 - t, t],
                [0.0, t],
            ];
            ring.map(|[y, z]| [mid + k * y, z]).to_vec()
        };
        return (0..made.n)
            .flat_map(|i| [half(i, -1.0), half(i, 1.0)])
            .collect();
    }
    // The back of a channel is on the right of its middle, where one looks at a joint from; of
    // two they are on both sides, toe to toe.
    let lip = lip(h);
    let one = |back: f64, way: f64| {
        let ring = [
            [0.0, 0.0],
            [b, 0.0],
            [b, lip],
            [b - t, lip],
            [b - t, t],
            [t, t],
            [t, h - t],
            [b - t, h - t],
            [b - t, h - lip],
            [b, h - lip],
            [b, h],
            [0.0, h],
        ];
        ring.map(|[y, z]| [back + way * y, z]).to_vec()
    };
    match made.n {
        1 => vec![one(-b / 2.0, 1.0)],
        _ => vec![one(b, -1.0), one(-b, 1.0)],
    }
}

/// The corners of half of a tube ([`outlines`]) where the other half is.
const SEAM: [usize; 4] = [0, 3, 4, 7];

/// The body between one of the outlines of a section at one end and the same at the other;
/// where the two halves of a tube meet there is no line.
pub fn between(made: &Made, a: &[P3], b: &[P3]) -> Solid {
    let s = Solid::between(a, b);
    let whole = |p: &[P3]| p.len() > SEAM[3];
    if !made.tube || !whole(a) || !whole(b) {
        return s;
    }
    let seam = SEAM.map(|i| [a[i], b[i]]);
    s.joined(|p| seam.as_flattened().contains(&p))
}

/// How far down from the upper edge of a section the flange with its lips goes: under that there
/// are only webs.
pub fn crest(made: &Made) -> f64 {
    match (made.t_mm, made.flange_mm) {
        (None, _) => 0.0,
        (_, Some(flange)) => flange,
        (Some(t), _) if made.tube => t,
        _ => lip(made.h_mm),
    }
}

/// The lips of a channel are a fifth of its depth, 20 mm at the most.
fn lip(high: f64) -> f64 {
    (high / 5.0).min(20.0)
}

/// The body of one of the outlines of a level steel beam that has its upper corner cut off at
/// its ends: so far along and so deep, deeper than its [`crest`].
fn bevelled(made: &Made, w: &Way, ring: &[[f64; 2]], over: [[i64; 2]; 2]) -> Solid {
    let over = over.map(|c| c.map(|v| v as f64));
    let n = ring.len();
    // Where the cut begins: on the upper edge or under it.
    let level = |end: usize| made.h_mm - over[end][1];
    let at = |end: usize, [y, z]: [f64; 2]| {
        let [long, deep] = over[end];
        let off = if deep > 0.0 {
            (z - level(end)).max(0.0) / deep * long
        } else {
            0.0
        };
        w.at(if end == 0 { off } else { w.long - off }, y, z)
    };
    // The side after a corner goes through that level there.
    let bend = |end: usize, i: usize| {
        let (p, q) = (ring[i], ring[(i + 1) % n]);
        let (a, b) = (p[1] - level(end), q[1] - level(end));
        let here = over[end][1] > 0.0 && a * b < 0.0;
        here.then(|| at(end, [p[0] + (q[0] - p[0]) * a / (a - b), level(end)]))
    };
    let mut out = Solid::default();
    for end in [0, 1] {
        for upper in [false, true] {
            let mut cap = Vec::new();
            for (i, p) in ring.iter().enumerate() {
                if (over[end][1] > 0.0 && p[1] > level(end)) == upper {
                    cap.push(at(end, *p));
                }
                cap.extend(bend(end, i));
            }
            if end == 0 {
                cap.reverse();
            }
            if cap.len() > 2 {
                out.faces.push(cap);
            }
        }
        let bends: Vec<P3> = (0..n).filter_map(|i| bend(end, i)).collect();
        out.edges.extend(bends.as_chunks::<2>().0);
    }
    for i in 0..n {
        let j = (i + 1) % n;
        let ends = [0, 1].map(|end| {
            let first = [Some(at(end, ring[i])), bend(end, i), Some(at(end, ring[j]))];
            first.into_iter().flatten().collect::<Vec<P3>>()
        });
        for line in &ends {
            out.edges.extend(line.windows(2).map(|p| [p[0], p[1]]));
        }
        out.edges.push([ends[0][0], ends[1][0]]);
        let [first, last] = ends;
        out.faces
            .push(first.into_iter().chain(last.into_iter().rev()).collect());
    }
    if !made.tube {
        return out;
    }
    let seam = SEAM.map(|i| [at(0, ring[i]), at(1, ring[i])]);
    out.joined(|p| seam.as_flattened().contains(&p))
}

/// How far from the lower end of a rafter each of its battens begins, `wide` along the slope:
/// the first at the eaves, one at the upper end.
pub fn batten_places(long: f64, step: f64, wide: f64) -> Vec<f64> {
    let mut at: Vec<f64> = (0..)
        .map(|k| f64::from(k) * step)
        .take_while(|s| *s < long - wide)
        .collect();
    at.push((long - wide - 30.0).max(0.0));
    at.sort_by(f64::total_cmp);
    // No two of them closer than their own width at the ridge.
    at.dedup_by(|b, a| *b - *a < 2.0 * wide);
    at
}

/// The way `deg` from X in plan: along an axis, or between two.
pub fn turned(deg: i64) -> [f64; 2] {
    let half = core::f64::consts::FRAC_1_SQRT_2;
    match (deg.rem_euclid(360) + 22) / 45 % 8 {
        0 => [1.0, 0.0],
        1 => [half, half],
        2 => [0.0, 1.0],
        3 => [-half, half],
        4 => [-1.0, 0.0],
        5 => [-half, -half],
        6 => [0.0, -1.0],
        _ => [half, -half],
    }
}

/// A member as it lies in the house: its lower end, the way it goes in plan, how long it is
/// there and how steep.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Way {
    pub a: P3,
    pub along: [f64; 2],
    pub long: f64,
    pub tan: f64,
}

impl Way {
    pub fn of(m: &Member) -> Way {
        let [a, b] = [m.a, m.b].map(|p| p.map(|v| v as f64));
        let d = [b[0] - a[0], b[1] - a[1]];
        let long = (d[0] * d[0] + d[1] * d[1]).sqrt();
        let (along, tan) = if long > 0.0 {
            (d.map(|v| v / long), (b[2] - a[2]) / long)
        } else {
            (turned(m.turn_deg.unwrap_or(0)), 0.0)
        };
        Way {
            a,
            along,
            long,
            tan,
        }
    }

    /// The point so far along it, so far to its left and so high over its lower end.
    pub fn at(&self, x: f64, y: f64, z: f64) -> P3 {
        let [u, v] = self.along;
        [
            self.a[0] + u * x - v * y,
            self.a[1] + v * x + u * y,
            self.a[2] + z,
        ]
    }

    /// How much taller it stands upright than it is thick.
    pub fn steep(&self) -> f64 {
        (1.0 + self.tan * self.tan).sqrt()
    }
}

/// How far a cut goes beyond the end of the axis, so far to the left of it.
fn beyond(e: End, y: f64) -> f64 {
    match e {
        End::Square => 0.0,
        End::Left => y,
        End::Right => -y,
        End::Point => -y.abs(),
    }
}

/// Where the sharp corner of the upper end of a member is cut off, `half` of it wide: a point of
/// that cut, from the lower end along it and to its left, and which side it is on.
pub fn tip(m: &Member, half: f64) -> Option<([f64; 2], f64)> {
    let left = match m.ends[1] {
        End::Left => 1.0,
        End::Right => -1.0,
        _ => return None,
    };
    let less = m.tip_mm? as f64 * std::f64::consts::FRAC_1_SQRT_2;
    let far = Way::of(m).long + half - less;
    Some(([far, left * (half - less)], left))
}

/// The underside of a member, that is `y` to the left of its axis there: its corners from the
/// lower end to the upper one, along it in plan and up from its lower end. `half` is half of its
/// width: a seat that comes out of its upper end on one side only is told so on both.
fn underside(m: &Member, w: &Way, y: f64, half: f64) -> Vec<[f64; 2]> {
    let own = |x: f64| x * w.tan;
    let from = -beyond(m.ends[0], y);
    let to = w.long + beyond(m.ends[1], y);
    let nearer = w.long + beyond(m.ends[1], half).min(beyond(m.ends[1], -half));
    let mut out = Vec::new();
    match m.tail_mm {
        Some([x, up]) => {
            let (x, up) = (x as f64, up as f64);
            out.extend([[from, own(from) + up], [x, own(x) + up]]);
            // The first seat may begin right there.
            if !m.seats.iter().any(|s| s.at_mm as f64 == x) {
                out.push([x, own(x)]);
            }
        }
        None => out.push([from, own(from)]),
    }
    for s in &m.seats {
        let (x, z) = ((s.at_mm as f64).min(to), s.z_mm as f64 - w.a[2]);
        if m.tail_mm.is_none_or(|t| t[0] != s.at_mm) {
            out.push([x, own(x)]);
        }
        // It ends where it comes out of the member.
        let end = if w.tan > 0.0 {
            (x + s.long_mm as f64).min((z / w.tan).max(x))
        } else {
            x + s.long_mm as f64
        };
        out.push([x, z]);
        if end > nearer - 0.5 {
            // As far as its upper end: nothing is left under that.
            out.push([to, z]);
            return out;
        }
        out.extend([[end, z], [end, own(end)]]);
    }
    out.push([to, own(to)]);
    out
}

/// The body of a member: one for each of its boards or channels, two halves of one that ends in
/// a point.
pub fn bodies(m: &Member, made: &Made) -> Vec<Solid> {
    let mut all = whole(m, made);
    if let Some(([x, y], left)) = tip(m, f64::from(made.n) * made.b_mm / 2.0) {
        let w = Way::of(m);
        let k = std::f64::consts::FRAC_1_SQRT_2;
        let out = sub(w.at(k, left * k, 0.0), w.a);
        for s in &mut all {
            *s = s.inside(w.at(x, y, 0.0), out);
        }
    }
    all
}

/// The same with its sharp corners.
fn whole(m: &Member, made: &Made) -> Vec<Solid> {
    let w = Way::of(m);
    let mut rings = outlines(made);
    let channel = made.t_mm.is_some() && !made.tube && made.flange_mm.is_none();
    if m.back_left && channel && made.n == 1 {
        for ring in &mut rings {
            ring.reverse();
            ring.iter_mut().for_each(|q| q[0] = -q[0]);
        }
    }
    if w.long <= 0.0 {
        let high = (m.b[2] - m.a[2]) as f64;
        let lean = m.lean_mm.unwrap_or_default()[1] as f64;
        // Its deeper side looks along the way it is turned.
        let post = |ring: &Vec<[f64; 2]>| {
            let at = |up: bool| -> Vec<P3> {
                let one = |[y, z]: &[f64; 2]| {
                    let x = z - made.h_mm / 2.0;
                    let head = if up { high + lean * x / made.h_mm } else { 0.0 };
                    w.at(x, *y, head)
                };
                ring.iter().map(one).collect()
            };
            between(made, &at(false), &at(true))
        };
        return rings.iter().map(post).collect();
    }
    let steep = w.steep();
    let lean = m.lean_mm.unwrap_or_default().map(|v| v as f64);
    if let (Some(_), Some(over)) = (made.t_mm, m.over_mm) {
        return rings.iter().map(|r| bevelled(made, &w, r, over)).collect();
    }
    if made.t_mm.is_some() {
        let cut = |ring: &[[f64; 2]], up: bool| -> Vec<P3> {
            let at = |[y, z]: [f64; 2]| {
                let x = if up {
                    w.long + beyond(m.ends[1], y) + lean[1] * z / made.h_mm
                } else {
                    -beyond(m.ends[0], y) - lean[0] * z / made.h_mm
                };
                w.at(x, y, x * w.tan + z * steep)
            };
            ring.iter().map(|q| at(*q)).collect()
        };
        let one = |r: &Vec<[f64; 2]>| between(made, &cut(r, false), &cut(r, true));
        return rings.iter().map(one).collect();
    }
    let half = f64::from(made.n) * made.b_mm / 2.0;
    let side = |y: f64| -> Vec<P3> {
        let mut out = underside(m, &w, y, half);
        let over = |x: f64| [x, x * w.tan + made.h_mm * steep];
        let (from, to) = (out[0][0], out[out.len() - 1][0]);
        let [first, last] = m.over_mm.unwrap_or_default().map(|c| c.map(|v| v as f64));
        let less = |[x, z]: [f64; 2], down: f64| [x, z - down];
        if last[1] > 0.0 {
            out.extend([less(over(to), last[1]), over(to - last[0])]);
        } else {
            out.push(over(to + lean[1]));
        }
        if first[1] > 0.0 {
            out.extend([over(from + first[0]), less(over(from), first[1])]);
        } else {
            out.push(over(from - lean[0]));
        }
        out.iter().map(|[x, z]| w.at(*x, y, *z)).collect()
    };
    let point = m.ends.contains(&End::Point);
    let mut out = Vec::new();
    for ring in &rings {
        let (lo, hi) = (ring[0][0], ring[1][0]);
        if !point || lo > -1.0 || hi < 1.0 {
            out.push(Solid::between(&side(lo), &side(hi)));
            continue;
        }
        for (a, b) in [(lo, 0.0), (0.0, hi)] {
            let mut half = Solid::between(&side(a), &side(b));
            // The halves are one: only the tips are edges in the plane between them.
            let middle = |p: P3| {
                let d = [p[0] - w.a[0], p[1] - w.a[1]];
                (d[1] * w.along[0] - d[0] * w.along[1]).abs() < 1e-3
            };
            half.edges.retain(|[p, q]| {
                let tip = (p[0] - q[0]).abs() + (p[1] - q[1]).abs() < 1e-3;
                tip || !(middle(*p) && middle(*q))
            });
            out.push(half);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn made(n: u32, b: f64, h: f64) -> Made {
        Made {
            n,
            b_mm: b,
            h_mm: h,
            t_mm: None,
            flange_mm: None,
            tube: false,
            name: None,
        }
    }

    fn member(a: [i64; 3], b: [i64; 3]) -> Member {
        Member {
            mark: "RA1".into(),
            a,
            b,
            ends: [End::Square; 2],
            tip_mm: None,
            lean_mm: None,
            seats: Vec::new(),
            tail_mm: None,
            over_mm: None,
            turn_deg: None,
            back_left: false,
        }
    }

    fn volume(m: &Member, of: &Made) -> f64 {
        bodies(m, of).iter().map(Solid::volume).sum()
    }

    #[test]
    fn a_seat_comes_out_of_an_end_cut_askew() {
        // A short rafter 50 mm wide ends on a hip: on its left 25 mm nearer than on its axis, on
        // its right as much farther. The seat ends in between.
        let mut m = member([0, 0, 1_000], [1_000, 0, 1_500]);
        m.ends[1] = End::Right;
        let b = made(1, 50.0, 200.0);
        for long in [60, 90, 110, 140] {
            let at = 900;
            let seat = Seat {
                at_mm: at,
                long_mm: long,
                z_mm: 1_500,
            };
            m.seats = vec![seat];
            let left = volume(&m, &b);
            m.seats.clear();
            let cut = volume(&m, &b) - left;
            assert!(cut > 0.0 && cut < 200_000.0, "{long}: {cut}");
        }
    }

    #[test]
    fn a_rafter_with_its_seat() {
        // 4 m in plan at 3 in 4: 5 m along it. The seat of 100 mm takes a triangle of
        // 100 x 75 / 2 off its side.
        let mut m = member([0, 0, 1_000], [4_000, 0, 4_000]);
        let b = made(1, 50.0, 200.0);
        let whole = 5_000.0 * 200.0 * 50.0;
        assert!((volume(&m, &b) - whole).abs() < 1.0);
        m.seats.push(Seat {
            at_mm: 600,
            long_mm: 500,
            z_mm: 1_000 + 450 + 75,
        });
        let cut = whole - 100.0 * 75.0 / 2.0 * 50.0;
        assert!((volume(&m, &b) - cut).abs() < 1.0, "{}", volume(&m, &b));
        // No longer than it is told: the rest of the triangle stays.
        m.seats[0].long_mm = 60;
        let less = (75.0 + 75.0 - 45.0) / 2.0 * 60.0 * 50.0;
        assert!((volume(&m, &b) - (whole - less)).abs() < 1.0);
    }

    #[test]
    fn ends_along_a_hip_and_into_a_corner() {
        let b = made(2, 50.0, 200.0);
        let mut m = member([0, 0, 0], [0, 2_000, 0]);
        let whole = volume(&m, &b);
        // What one side is longer by the other is shorter by.
        m.ends[1] = End::Left;
        assert!((volume(&m, &b) - whole).abs() < 1.0);
        let left = bodies(&m, &b)
            .iter()
            .map(|s| s.reach().1[1])
            .fold(0.0, f64::max);
        assert!((left - 2_050.0).abs() < 1e-6, "{left}");
        // A point takes a triangle off each side: 100 mm wide, 50 mm long.
        m.ends[1] = End::Point;
        let cut = whole - 100.0 * 50.0 / 2.0 * 200.0;
        assert!((volume(&m, &b) - cut).abs() < 1.0);
        // One wide board is two halves, with no line along its middle but at the tip.
        let one = bodies(&m, &made(1, 100.0, 200.0));
        let sum: f64 = one.iter().map(Solid::volume).sum();
        assert!((sum - cut).abs() < 1.0);
        let middle = |e: &&[P3; 2]| e[0][0].abs() < 1e-6 && e[1][0].abs() < 1e-6;
        let on: usize = one
            .iter()
            .map(|s| s.edges.iter().filter(middle).count())
            .sum();
        assert_eq!(on, 4);
    }

    #[test]
    fn channels_and_posts() {
        // C150x65x20x3.2: 956.7 mm2 with its round corners.
        let mut c = made(1, 65.0, 150.0);
        c.t_mm = Some(3.2);
        let m = member([0, 0, 0], [3_000, 0, 0]);
        let area = volume(&m, &c) / 3_000.0;
        assert!((area - 956.7).abs() < 40.0, "{area}");
        c.n = 2;
        assert_eq!(bodies(&m, &c).len(), 2);
        assert!((volume(&m, &c) / 3_000.0 - 2.0 * area).abs() < 1e-6);
        // RHS250x150x6 is told in two halves with no line between them; into a point it is cut
        // through its middle.
        let mut t = made(1, 150.0, 250.0);
        (t.t_mm, t.tube) = (Some(6.0), true);
        let halves = bodies(&m, &t);
        assert_eq!(halves.len(), 2);
        let area = volume(&m, &t) / 3_000.0;
        assert!(
            (area - (150.0 * 250.0 - 138.0 * 238.0)).abs() < 1.0,
            "{area}"
        );
        let middle = |e: &&[P3; 2]| e.iter().all(|p| p[1].abs() < 1e-6);
        assert_eq!(
            halves.iter().flat_map(|s| &s.edges).filter(middle).count(),
            0
        );
        let mut pointed = m.clone();
        pointed.ends[1] = End::Point;
        assert!(volume(&pointed, &t) < volume(&m, &t) - 1e4);
        // Of a sharp corner its first 40 mm are a triangle: of a board, and of a wall of the tube
        // with what is over and under that.
        let mut sharp = m.clone();
        for (end, left) in [(End::Left, 1.0), (End::Right, -1.0)] {
            sharp.ends[1] = end;
            sharp.tip_mm = None;
            let [whole, tube] = [&made(1, 150.0, 250.0), &t].map(|of| volume(&sharp, of));
            sharp.tip_mm = Some(40);
            let less = whole - volume(&sharp, &made(1, 150.0, 250.0));
            assert!((less - 40.0 * 40.0 / 2.0 * 250.0).abs() < 1.0, "{less}");
            let inner = 40.0 - 6.0 * std::f64::consts::SQRT_2;
            let less = tube - volume(&sharp, &t);
            let hollow = inner * inner / 2.0 * 238.0;
            assert!((less - (200_000.0 - hollow)).abs() < 1.0, "{less}");
            // Where the outline is told to be cut there are its corners.
            let ([x, y], side) = tip(&sharp, 75.0).unwrap();
            assert_eq!(side, left);
            let corners = bodies(&sharp, &t).into_iter().flat_map(|s| s.faces);
            let here = |p: P3| (p[0] - x).abs() + (p[1] - y).abs() < 1e-6;
            assert!(corners.flatten().any(here));
        }
        // A post turned by a right angle: its deeper side along Y.
        let mut p = member([500, 500, 0], [500, 500, 1_200]);
        p.turn_deg = Some(90);
        let s = &bodies(&p, &made(1, 100.0, 150.0))[0];
        let (lo, hi) = s.reach();
        assert!((lo[0] - 450.0).abs() < 1e-6 && (hi[1] - 575.0).abs() < 1e-6);
        // Its head is cut along a hip: 30 mm higher on the side it is turned to.
        p.lean_mm = Some([0, 30]);
        let (_, hi) = bodies(&p, &made(1, 100.0, 150.0))[0].reach();
        assert!((hi[2] - 1_215.0).abs() < 1e-6);
        let whole = 100.0 * 150.0 * 1_200.0;
        assert!((volume(&p, &made(1, 100.0, 150.0)) - whole).abs() < 1.0);
    }

    #[test]
    fn a_beam_has_its_upper_corner_cut_off() {
        let mut m = member([0, 0, 0], [3_000, 0, 0]);
        let steel = |n, b, h, t, flange, tube| Made {
            t_mm: Some(t),
            flange_mm: flange,
            tube,
            ..made(n, b, h)
        };
        // How wide each is from one height to another.
        let kinds: [(Made, Vec<[f64; 3]>); 4] = [
            (made(2, 100.0, 250.0), vec![[0.0, 250.0, 200.0]]),
            (
                steel(2, 75.0, 200.0, 4.5, None, false),
                vec![
                    [0.0, 4.5, 150.0],
                    [4.5, 195.5, 9.0],
                    [4.5, 20.0, 9.0],
                    [180.0, 195.5, 9.0],
                    [195.5, 200.0, 150.0],
                ],
            ),
            (
                steel(1, 150.0, 250.0, 6.0, None, true),
                vec![[0.0, 6.0, 150.0], [6.0, 244.0, 12.0], [244.0, 250.0, 150.0]],
            ),
            (
                steel(1, 100.0, 200.0, 5.5, Some(8.0), false),
                vec![[0.0, 8.0, 100.0], [8.0, 192.0, 5.5], [192.0, 200.0, 100.0]],
            ),
        ];
        for (made, wide) in &kinds {
            m.over_mm = None;
            let area: f64 = wide.iter().map(|[a, b, w]| (b - a) * w).sum();
            assert!((volume(&m, made) - area * 3_000.0).abs() < 1.0, "{made:?}");
            for over in [[[260, 45], [0, 0]], [[0, 0], [110, 25]], [[260, 45]; 2]] {
                m.over_mm = Some(over);
                let less = |[long, deep]: [i64; 2]| -> f64 {
                    if deep == 0 {
                        return 0.0;
                    }
                    let (long, deep) = (long as f64, deep as f64);
                    let from = made.h_mm - deep;
                    let of = |[a, b, w]: &[f64; 3]| {
                        let [a, b] = [a, b].map(|z| (z - from).max(0.0));
                        (b * b - a * a) / 2.0 * w
                    };
                    wide.iter().map(of).sum::<f64>() * long / deep
                };
                let left = area * 3_000.0 - less(over[0]) - less(over[1]);
                let got = volume(&m, made);
                assert!((got - left).abs() < 1.0, "{made:?} {over:?}: {got} {left}");
                // Every side of a face is that of one more, the other way round.
                for s in bodies(&m, made) {
                    let sides = s.faces.iter().flat_map(|f| {
                        let next = f.iter().cycle().skip(1);
                        f.iter().zip(next).map(|(p, q)| [*p, *q])
                    });
                    let sides: Vec<[P3; 2]> = sides.collect();
                    let back = |[p, q]: &[P3; 2]| sides.iter().filter(|s| **s == [*q, *p]).count();
                    assert!(sides.iter().all(|s| back(s) == 1), "{made:?} {over:?}");
                }
            }
        }
    }

    #[test]
    fn a_bent_bar_is_one() {
        let bar = |a: P3, b: P3| Pin {
            what: PinKind::Bar,
            d_mm: 16.0,
            a,
            b,
        };
        let (down, up) = ([0.0, 0.0, -60.0], [90.0, 0.0, -60.0]);
        let all = [
            bar([0.0; 3], down),
            bar(down, [0.0, 640.0, -60.0]),
            Pin {
                what: PinKind::Bolt,
                ..bar([0.0; 3], down)
            },
            bar([90.0, 0.0, 0.0], up),
            bar(up, [90.0, -640.0, -60.0]),
        ];
        let bars = Pin::bars(&all);
        assert_eq!(bars.len(), 2);
        for one in bars {
            assert_eq!(one.iter().map(Pin::long).sum::<f64>(), 700.0);
        }
    }
}
