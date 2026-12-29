// SPDX-License-Identifier: AGPL-3.0-or-later
//! The timber or steel frame of a pitched roof (`roof.run`, PR 5.7): its rafters, hips,
//! purlins and posts, chosen for snow, wind and the men who mend it, and what holds them
//! together.
//!
//! * [`shape`]: the slopes and the concrete under them;
//! * [`batten`]: what lies across the rafters, chosen before them;
//! * [`net`]: the members as bars in space, with what lies on them;
//! * [`size`]: their sections, by [`strength`], solved anew until they stand;
//! * [`lay`]: how they lie on the concrete and on each other;
//! * [`joints`]: bolts, screws, angles, shoes, studs and welds;
//! * [`place`]: every member as it is cut;
//! * [`detail`]: the joints as they are made, and what stands in the concrete for them;
//! * [`brace`]: the straps that keep the rafters of a gable upright;
//! * [`data`]: the numbers of `data/rafters.json`.
//!
//! The frame stands on every concrete beam the loads of the house were laid on (`loads.build`),
//! so that both say the same of the concrete. What is free is whether the ridge gets posts:
//! the cheaper way of the two is taken, with the thrust on the walls counted as what it costs.

mod batten;
mod brace;
pub mod data;
mod detail;
mod joints;
mod lay;
mod net;
mod place;
mod shape;
mod size;
mod star;
mod strength;
mod wings;

use std::collections::BTreeMap;
use std::f64::consts::SQRT_2;

use sikkatu_model::rafters::{
    roof_inputs_hash, Brings, Fix, Foot, FootKind, Joint, JointKind, Made, Member, Part, PartKind,
    RafterKind, RoofFrame, RoofGiven, RoofLoads, RoofSummary, Set, SetKind, Together, Told, Why,
};
use sikkatu_model::roof::{measure, slopes_of};
use sikkatu_model::{Project, Roof, RoofKind, Sha256Hex};

use batten::Batten;
use data::{rules, Profile};
use detail::Details;
use joints::{along, post_columns, post_plates, All, Joints, Splice, STUDS_APART};
use lay::{Lay, LEGS};
use net::{
    along_crease, at_valleys, beside_valleys, keep_clear, lines, under_hips, under_ridge, Net, On,
    Plan, Stop,
};
use place::{Cut, Place};
use shape::{shape_of, Rooms, Shape};
use size::{cases, own_kind, place_of, Cases, Sections, Sizing, Stands, PLACES};
use strength::{Lasts, Stuff};

pub use net::Fell;

/// What the frame of a roof is chosen for.
#[derive(Clone, Debug, PartialEq)]
pub struct Given {
    pub material: RafterKind,
    /// How far apart the rafters are; `None` as the rules say.
    pub spacing_mm: Option<i64>,
    pub place: RoofGiven,
    /// The covering with the ceiling under it but without the rafters, kPa of the slope.
    pub covering_kpa: f64,
    /// By the ways the snow lies, on each plane of the roof.
    pub snow: Vec<Vec<Fell>>,
    /// The men who mend it, kPa of the plan.
    pub repair_kpa: f64,
    /// The factors of the two.
    pub snow_gamma: f64,
    pub repair_gamma: f64,
    /// The hash of the norm package these numbers are from.
    pub norms: Sha256Hex,
}

/// What a beam goes on beyond its last joints at both its ends, and what the saw takes.
const BEYOND_MM: f64 = 400.0;

/// Why there is no frame.
#[derive(Clone, Debug, PartialEq)]
pub enum Refused {
    /// Flat, or its slopes are not alike or do not go up from walls along x and y.
    Shape,
    /// No section there is carries it: of this kind of member.
    Weak(PartKind),
    /// Nothing there is holds this joint.
    Joint(JointKind),
    /// One of two wings is only so many millimetres wider than the other: their ridges are in the
    /// way of each other.
    Alike(i64),
}

/// How much wider than the other one of two wings has to be at the least, if it is.
pub const WINGS_APART_MM: i64 = 200;

impl Refused {
    /// Whether more posts under the purlins and the ridge may help.
    fn is_of_posts(&self) -> bool {
        let part = |k: &PartKind| {
            matches!(
                k,
                PartKind::Post | PartKind::Purlin | PartKind::Ridge | PartKind::Girder
            )
        };
        let joint = |k: &JointKind| matches!(k, JointKind::PostTop | JointKind::PostFoot);
        match self {
            Refused::Shape | Refused::Alike(_) => false,
            Refused::Weak(k) => part(k),
            Refused::Joint(k) => joint(k),
        }
    }
}

/// A way to hold the roof, worked out.
struct Way {
    net: Net,
    cases: Cases,
    stands: Stands,
    lay: Lay,
    splices: Vec<Splice>,
    joints: All,
    price: f64,
}

fn stuff(g: &Given) -> Stuff {
    Stuff {
        kind: g.material,
        hot: g.place.hot,
    }
}

/// The numbers of the wind and of the material where the user has not said them.
pub fn usual(code: Option<&str>) -> (RafterKind, f64) {
    (rules().material(code), rules().wind.of_country(code))
}

/// The hash of the numbers a frame would be chosen by now, with those of the norm package.
pub fn rules_now(norms: &Sha256Hex) -> Sha256Hex {
    data::rules_hash(norms)
}

/// The slope the snow on one of `deg` degrees is reckoned for: guards keep it from sliding off
/// a steep one.
pub fn snow_held(deg: f64) -> f64 {
    deg.min(rules().loads.guards_deg)
}

/// Whether the shape of the roof `r` is one [`frame`] takes.
pub fn takes(p: &Project, r: &Roof) -> bool {
    shape_of(p, r).is_some()
}

/// The frame of the roof `r` of `p` for `g`.
pub fn frame(p: &Project, r: &Roof, g: &Given) -> Result<RoofFrame, Refused> {
    let mut s = shape_of(p, r).ok_or(Refused::Shape)?;
    if g.snow.iter().any(|w| w.len() != r.planes.len()) {
        return Err(Refused::Shape);
    }
    // Of timber the plates of a joint need more room between the ridges of two wings.
    let apart = apart(&s).filter(|v| *v < WINGS_APART_MM);
    if let (RafterKind::Timber, Some(v)) = (g.material, apart) {
        return Err(Refused::Alike(v));
    }
    let l = rules().layout.of(g.material);
    let ridges = s.ridges.iter().map(|t| t.z).reduce(f64::max);
    let top = ridges.unwrap_or(s.faces[0].z + s.faces[0].rise(s.faces[0].deep));
    let bare = On {
        heavy: g.covering_kpa,
        light: rules().loads.light_kg_m2 * 9.806_65 / 1000.0,
        repair: g.repair_kpa,
        // The floor stands half a metre above the ground.
        wind: rules()
            .wind
            .at(g.place.wind_kpa, (top - s.floor) / 1000.0 + 0.5),
        snow: g.snow.clone(),
        boards: [0.0; 2],
    };
    // The usual spacing, then closer ones, until some way holds the roof; the cheapest one of
    // that spacing.
    let steps = match g.spacing_mm {
        Some(v) => vec![v as f64],
        None => l.spacing_mm.clone(),
    };
    let gaps = l.direct_gap_mm.iter();
    let ways = steps
        .iter()
        .flat_map(|step| gaps.clone().map(move |gap| (*step, *gap)));
    let ways = ways.flat_map(|(step, gap)| (0..Rooms::ALL.len()).map(move |k| (step, gap, k)));
    // How many frames are worked out over a house with wings before it is told that nothing holds
    // its roof: there is much to each of them.
    const MOST_TRIED: usize = 24;
    let mut tried = Tried::default();
    let mut found = Err(Refused::Shape);
    let made_for = roof_inputs_hash(p).map_err(|_| Refused::Shape)?;
    for (spacing, direct, room) in ways {
        // Of the wider gaps only posts that are too short are a reason.
        let short = matches!(found, Err(Refused::Joint(JointKind::PostFoot)));
        if direct > l.direct_gap_mm[0] && !short {
            continue;
        }
        // The rafters are farther from the tops of valleys and hips only for more bolts there.
        if room > 0 && !tried.at_tops {
            continue;
        }
        tried = Tried {
            at_tops: false,
            more: room + 1 < Rooms::ALL.len() && g.material == RafterKind::Timber && !s.whole,
            ..tried
        };
        keep_clear(&mut s, g.material, direct, Rooms::ALL[room]);
        // The battens lie on the rafters: what they weigh is part of the covering.
        let tiles = g.place.tiles;
        let stuff = stuff(g);
        let Some(batten) = Batten::choose(
            &s,
            stuff,
            &bare,
            tiles,
            g.snow_gamma,
            spacing,
            l.least_jack_mm,
        ) else {
            found = Err(Refused::Weak(PartKind::Batten));
            continue;
        };
        let on = On {
            heavy: bare.heavy + batten.kpa(stuff.density()),
            boards: {
                let of = |e: &Option<batten::Ends>| e.as_ref().map_or(0.0, |e| e.more);
                let (ends, corner) = (of(&batten.ends), of(&batten.corner));
                // Without gables the first are those at the hips.
                let gable = s.faces.iter().any(|f| f.rake > 0.0);
                [ends, if gable { corner } else { ends }]
            },
            ..bare.clone()
        };
        let plan = Plan {
            lines: lines(&s, direct, g.material),
            hips: under_hips(&s, direct, g.material),
            direct,
            ridge_posts: Vec::new(),
            hip_clear: 0.0,
            whole: (g.material == RafterKind::Timber)
                .then_some(rules().layout.stock_mm - BEYOND_MM),
            spacing,
            least_jack: l.least_jack_mm,
            post_step: 0.0,
            gives: rules().gives(g.material),
        };
        found = cheapest(&s, &plan, g, &on, &batten, &mut tried).and_then(|way| {
            let tale = Tale {
                s: &s,
                area: match s.whole {
                    true => area(&s),
                    false => measure(&slopes_of(r)).area_mm2 / 1e6,
                },
                way: &way,
                g,
                on: &on,
                batten: &batten,
                spacing,
            };
            let f = tale.frame(r, made_for.clone());
            // Where two shoes stand at one place there is another way.
            let apart = studs_apart(&f.sets);
            apart.then_some(f).ok_or(Refused::Joint(JointKind::Beam))
        });
        if found.is_ok() || tried.frames >= MOST_TRIED && !s.whole {
            break;
        }
    }
    found
}

/// Whether no two studs in the concrete, of two shoes side by side, are nearer to each other than
/// each of them needs.
fn studs_apart(sets: &[Set]) -> bool {
    let studs: Vec<&Set> = sets.iter().filter(|s| s.kind == SetKind::Stud).collect();
    studs.iter().enumerate().all(|(i, u)| {
        studs[i + 1..].iter().all(|v| {
            let far = [0, 1].map(|k| (u.at[k] - v.at[k]) as f64);
            let least = STUDS_APART * u.size_mm.max(v.size_mm) - 1.0;
            far[0] * far[0] + far[1] * far[1] >= least * least
        })
    })
}

/// What has been tried so far.
#[derive(Clone, Copy, Debug, Default)]
struct Tried {
    /// How many frames have been worked out.
    frames: usize,
    /// Whether there may be more room for bolts at the tops of valleys and hips, and whether one
    /// of the last ways has failed for want of it.
    more: bool,
    at_tops: bool,
}

/// The cheaper of the ways to hold the roof with rafters as far apart as `plan` says: with
/// posts under the ridge or without. The posts under purlins, and those on a beam that runs
/// under the ridge, stand closer where the usual ones are not enough.
fn cheapest(
    s: &Shape,
    plan: &Plan,
    g: &Given,
    on: &On,
    batten: &Batten,
    tried: &mut Tried,
) -> Result<Way, Refused> {
    let steps = &rules().layout.post_step_mm;
    let mut best: Option<Way> = None;
    let mut failed = None;
    // What stands under the tops of the valleys; where nothing is enough with that, under every
    // end of a ridge.
    let [valleys, ends] = [false, true].map(|all| at_valleys(s, plan, all));
    let ways = [
        (false, &valleys),
        (true, &valleys),
        (false, &ends),
        (true, &ends),
    ];
    let more = !valleys.is_empty() && ends.len() > valleys.len();
    let ways = &ways[..if more { 4 } else { 2 }];
    for (i, &(under, valleys)) in ways.iter().enumerate() {
        if i == 2 && best.is_some() {
            break;
        }
        let mut before = None;
        for &post_step in steps {
            let mut ridge_posts = match under {
                true => under_ridge(s, post_step, plan),
                false => Vec::new(),
            };
            // Closer posts are another way only where there is something for them to bear.
            let same = plan.lines.iter().all(|l| l.direct) && before.as_ref() == Some(&ridge_posts);
            if under && ridge_posts.is_empty() || same {
                break;
            }
            before = Some(ridge_posts.clone());
            if !valleys.is_empty() {
                ridge_posts = beside_valleys(s, plan, &ridge_posts, valleys);
                ridge_posts.extend(valleys.iter().copied());
            }
            let plan = Plan {
                ridge_posts,
                post_step,
                ..plan.clone()
            };
            match clear_of_bend(s, &plan, g, on, batten, tried) {
                Ok(w) => {
                    if best.as_ref().is_none_or(|b| w.price < b.price) {
                        best = Some(w);
                    }
                    break;
                }
                Err(e) => {
                    let again = e.is_of_posts();
                    failed = Some(e);
                    if !again {
                        break;
                    }
                }
            }
        }
    }
    best.ok_or(failed.unwrap_or(Refused::Shape))
}

/// One way; where the covers at the bend of a hip have no room beside a post, without that one.
fn clear_of_bend(
    s: &Shape,
    plan: &Plan,
    g: &Given,
    on: &On,
    batten: &Batten,
    tried: &mut Tried,
) -> Result<Way, Refused> {
    /// As far as such covers reach, along a side of the house.
    const COVERS_MM: f64 = 650.0;
    let out = work_out(s, plan, g, on, batten, tried);
    let stuck = matches!(out, Err(Refused::Joint(JointKind::Break)));
    if !stuck || !plan.posts_by_bend(s, COVERS_MM) {
        return out;
    }
    let plan = Plan {
        hip_clear: COVERS_MM,
        ..plan.clone()
    };
    work_out(s, &plan, g, on, batten, tried)
}

/// The sections, the joints and the price of one way. Where what holds the feet and the tops
/// would have to take more than it can, it gives way earlier: the members then have to bear
/// what it lets go of. A frame in balance that way stands: nails and bolts bend before they
/// break, if no farther than [`FAR_MM`].
fn work_out(
    s: &Shape,
    plan: &Plan,
    g: &Given,
    on: &On,
    batten: &Batten,
    tried: &mut Tried,
) -> Result<Way, Refused> {
    /// The parts of their stiffness that are tried one after another.
    const SOFTER: [f64; 3] = [1.0, 0.3, 0.1];
    /// So far a joint with nails or bolts is torn at the most before it is told to have failed
    /// (EN 26891).
    const FAR_MM: f64 = 15.0;
    let mut out = Err(Refused::Shape);
    for part in SOFTER {
        let plan = Plan {
            gives: plan.gives.softer(part),
            ..plan.clone()
        };
        tried.frames += 1;
        let made = stands(s, &plan, g, on, batten);
        let far = |w: &Way| {
            let z = Sizing {
                net: &w.net,
                shape: s,
                cases: &w.cases,
                stuff: stuff(g),
            };
            z.shifts(&w.stands) > FAR_MM
        };
        if part < 1.0 && made.as_ref().is_ok_and(far) {
            break;
        }
        out = made;
        if tried.more && matches!(&out, Err(Refused::Joint(JointKind::HipTop))) {
            tried.at_tops = true;
            break;
        }
        // What joins a member to itself between them takes what bends it, and that stays.
        let of_itself = |k: &JointKind| matches!(k, JointKind::Break | JointKind::Splice);
        if !matches!(&out, Err(Refused::Joint(k)) if !of_itself(k)) {
            break;
        }
    }
    out
}

/// One way with the stiffness of its joints as `plan` says. Where a member cannot be spliced,
/// or joined where it bends or at the ridge, it is taken larger.
fn stands(s: &Shape, plan: &Plan, g: &Given, on: &On, batten: &Batten) -> Result<Way, Refused> {
    let net = Net::new(s, plan);
    let cases = cases(&net, s, on, [g.snow_gamma, g.repair_gamma]);
    let z = Sizing {
        net: &net,
        shape: s,
        cases: &cases,
        stuff: stuff(g),
    };
    let lifts = net.lifts(s, on.wind);
    let battens = batten.crossing(s, on, lifts, g.snow_gamma, plan.spacing);
    /// So many times a member may be taken larger for its joints alone: beyond that they need
    /// another frame.
    const MOST: usize = 5;
    /// A plate as thick as that is no weaker than its studs.
    const THICK_MM: f64 = 150.0;
    let mut plate = 0.0;
    let mut grown: BTreeMap<PartKind, usize> = BTreeMap::new();
    let mut floor = BTreeMap::new();
    if g.material == RafterKind::Timber {
        let least = |k: PartKind, does: &dyn Fn(&Profile) -> bool| {
            let all = rules().sections(g.material, k);
            all.iter().position(does).unwrap_or(all.len() - 1)
        };
        if s.at_ridge.on.is_some() {
            // A plate on the concrete.
        } else if s.leans() && net.ridge_stands() {
            // Two rafters lie on it side by side, with an angle beside each.
            const LEAST_MM: f64 = 100.0;
            floor.insert(
                PartKind::Ridge,
                least(PartKind::Ridge, &|p| p.side >= LEAST_MM),
            );
        } else if s.at_ridge.by.is_none() {
            // A lower board only where covers under it have to go over a plate.
            const LEAST_MM: f64 = 150.0;
            floor.insert(
                PartKind::Ridge,
                least(PartKind::Ridge, &|p| p.high >= LEAST_MM),
            );
        }
        // From post to post farther than a tree is long it is glued.
        for k in [PartKind::Purlin, PartKind::Ridge, PartKind::Girder] {
            let own = net
                .sticks
                .iter()
                .filter(|x| x.kind == k)
                .filter(|x| k == PartKind::Girder || x.stops.contains(&Stop::Post));
            let long = own
                .map(|x| x.at[x.at.len() - 1] - x.at[0])
                .fold(0.0, f64::max);
            if long > plan.whole.unwrap_or(f64::MAX) {
                let glued = least(k, &|p| p.made.name.is_some());
                let own = floor.entry(k).or_insert(0);
                *own = glued.max(*own);
            }
        }
    }
    // What was chosen for the last floor; and which of the places of its splices are tried.
    let mut sized: Option<(BTreeMap<PartKind, usize>, Stands)> = None;
    // Over an outline of several wings there is much to solve: it goes on from the last one.
    let mut last: Option<Sections> = None;
    let mut tried: BTreeMap<PartKind, usize> = BTreeMap::new();
    // Hangers are welded for the short rafters where no larger ones with angles are enough: how
    // thick the bolts of these are.
    let mut hangers: Option<f64> = None;
    let (stands, lay, splices, joints, price) = loop {
        let same = sized.take().filter(|s| s.0 == floor).map(|s| s.1);
        let mut stands = same
            .map_or_else(|| z.size(&floor, last.as_ref(), hangers.is_some()), Ok)
            .map_err(Refused::Weak)?;
        last = (!s.whole).then(|| stands.sections.clone());
        if let Some(i) = deeper(g.material, s, &net, &stands) {
            floor.insert(PartKind::Ridge, i);
            continue;
        }
        if let Some((k, i)) = as_wide(g.material, s, &stands) {
            floor.insert(k, i);
            continue;
        }
        if let Some(v) = apart(s).filter(|v| crowded(*v, g.material, &stands)) {
            return Err(Refused::Alike(v));
        }
        if let Some((k, next)) = z.leaned_on(&stands) {
            floor.insert(k, next.ok_or(Refused::Weak(k))?);
            continue;
        }
        sized = Some((floor.clone(), stands.clone()));
        let splices = splices(&z, &stands, &tried);
        let lay = Lay::of(s, &stands.sections, stands.seat(), g.material, plate);
        if let Some(high) = lay.on_ridge {
            stands.sections.insert(PartKind::Ridge, rules().plate(high));
        }
        if let Some(k) = lay.sunk(s.faces[0].tan_at(-1.0)) {
            return Err(Refused::Weak(k));
        }
        let j = Joints {
            z: &z,
            s: &stands,
            lay: &lay,
            spacing: plan.spacing,
            battens,
            splices: &splices,
            hangers,
            alone: &[],
        };
        match j.all_of() {
            Ok(all) if short_posts(&z, &stands, &lay, &splices, &all.joints) => {
                return Err(Refused::Joint(JointKind::PostFoot));
            }
            Ok(all) if in_columns(&z, &stands, &lay, &splices, &all.joints) => {
                return Err(Refused::Joint(JointKind::PostFoot));
            }
            Ok(all) if low_legs(&z, &stands, &lay, &splices, &all.joints) => {
                return Err(Refused::Weak(PartKind::Girder));
            }
            Ok(joints) => {
                let push = j.thrust() / 1000.0 * rules().price.push_kn;
                let price = z.price(&stands) + push;
                break (stands, lay, splices, joints, price);
            }
            Err((JointKind::Anchor, _)) if lay.plate > 0.0 && lay.plate < THICK_MM => {
                // The wood around a stud gives way: a thicker plate has more of it.
                plate = lay.plate + 1.0;
            }
            Err((JointKind::Splice, Some(k)))
                if tried.get(&k).is_none_or(|n| n + 1 < AWAY_MM.len()) =>
            {
                *tried.entry(k).or_insert(0) += 1;
            }
            Err((kind, of)) => {
                // A larger member has room for more bolts, or for a larger angle.
                let Some(k) = of.or(rafter_of(kind, g.material)).map(own_kind) else {
                    return Err(Refused::Joint(kind));
                };
                let Some(own) = stands.sections.get(&k) else {
                    return Err(Refused::Joint(kind));
                };
                let (at, all) = place_of(g.material, k, own);
                let more = grown.entry(k).or_insert(0);
                // The next one that would hold it under the same loads, if there is any.
                let list = rules().sections(g.material, k);
                let last = all.min(at + 1 + MOST - *more);
                let would = |i: &usize| {
                    let other = stands.with(k, &list[*i]);
                    let lay = Lay::of(s, &other.sections, other.seat(), g.material, plate);
                    let j = Joints {
                        s: &other,
                        lay: &lay,
                        ..j
                    };
                    j.all_of().err() != Some((kind, of))
                };
                let Some(i) = (at + 1..last).find(would) else {
                    // Long nails want more wood under them than a thin plate has.
                    let on_plate = matches!(kind, JointKind::Eaves | JointKind::Beam);
                    if on_plate && lay.plate > 0.0 && lay.plate < THICK_MM {
                        plate = lay.plate + 1.0;
                        continue;
                    }
                    if kind != JointKind::Jack {
                        return Err(Refused::Joint(kind));
                    }
                    let bolts = &rules().timber.hanger.bolts_mm;
                    if let Some(d) = bolts.iter().find(|d| hangers.is_none_or(|h| **d > h)) {
                        // One hanger for all of them, so they are as thick as each other.
                        (hangers, sized) = (Some(*d), None);
                        continue;
                    }
                    // Under snow a hip hangs on the short rafters that go on over a purlin, and
                    // short ones hang on a valley: a stiffer one leaves less of that to each, and
                    // a higher one has more room at its side.
                    let leg = match of {
                        None => PartKind::Hip,
                        Some(leg) if LEGS.contains(&leg) => leg,
                        Some(_) => PartKind::Valley,
                    };
                    let own = stands.sections.get(&leg);
                    let own = own.map(|p| place_of(g.material, leg, p));
                    let more = grown.entry(leg).or_insert(0);
                    match own.filter(|(at, all)| at + 1 < *all && *more < MOST) {
                        Some((at, _)) => floor.insert(leg, at + 1),
                        None => return Err(Refused::Joint(kind)),
                    };
                    *more += 1;
                    tried.clear();
                    continue;
                };
                *more += i - at;
                floor.insert(k, i);
                tried.clear();
            }
        }
    };
    Ok(Way {
        net,
        cases,
        stands,
        lay,
        splices,
        joints,
        price,
    })
}

/// Whether a beam under a post is too deep for the hip or the valley over it.
fn low_legs(z: &Sizing, s: &Stands, lay: &Lay, splices: &[Splice], joints: &[Joint]) -> bool {
    let place = Place {
        s: z.shape,
        net: z.net,
        z,
        stands: s,
        lay,
        joints,
        splices,
    };
    place.under_legs()
}

/// Whether a post would stand in a concrete column that goes up beside it: one under a gable goes
/// up to the slope, and a ridge near its line is no place for posts.
fn in_columns(z: &Sizing, s: &Stands, lay: &Lay, splices: &[Splice], joints: &[Joint]) -> bool {
    const BESIDE_MM: f64 = 5.0;
    let place = Place {
        s: z.shape,
        net: z.net,
        z,
        stands: s,
        lay,
        joints,
        splices,
    };
    let Some(post) = s.sections.get(&PartKind::Post) else {
        return false;
    };
    let half = post.side.max(post.high) / 2.0 + BESIDE_MM;
    let posts = (0..z.net.sticks.len()).filter(|i| z.net.sticks[*i].kind == PartKind::Post);
    posts.filter_map(|i| place.post(i)).any(|m| {
        let foot = m.a.map(|v| v as f64);
        z.shape.columns.iter().any(|c| {
            let near = |k: usize| (foot[k] - c.at[k]).abs() < c.half[k] + half;
            near(0) && near(1) && c.top > foot[2] + 1.0
        })
    })
}

/// Whether a timber post is too short for the bolts at both its ends: seven diameters from each
/// end of it to the last of them, and those of the head go across those of the foot; whether
/// one of steel is hardly there.
fn short_posts(z: &Sizing, s: &Stands, lay: &Lay, splices: &[Splice], joints: &[Joint]) -> bool {
    const CROSS_MM: f64 = 40.0;
    let place = Place {
        s: z.shape,
        net: z.net,
        z,
        stands: s,
        lay,
        joints,
        splices,
    };
    let Some(post) = s.sections.get(&PartKind::Post) else {
        return false;
    };
    if !place.timber() {
        // Steel is welded at both ends.
        const LEAST_MM: i64 = 40;
        let posts = (0..z.net.sticks.len()).filter(|i| z.net.sticks[*i].kind == PartKind::Post);
        return posts
            .filter_map(|i| place.post(i))
            .any(|m| m.b[2] - m.a[2] < LEAST_MM);
    }
    let own = |n: u32, d: f64, wide: f64| along(d) * f64::from(n / post_columns(n, d, wide));
    // How far up the bolts of its shoe go, and how thick they are.
    let foot = |i: usize, askew: bool| {
        let held = if z.net.on_girders.contains_key(&i) {
            place.held(JointKind::PostFoot, Some(PartKind::Girder))
        } else {
            place.foot(askew)
        };
        let mut of = held.iter().filter_map(|f| match f {
            Fix::Shoe {
                bolts,
                bolt_mm,
                wide_mm,
                ..
            } => {
                let wide = post_plates(post, *wide_mm, askew);
                Some((own(*bolts, *bolt_mm, wide), *bolt_mm))
            }
            Fix::Cap { n, d_mm, .. } => Some((own(*n, *d_mm, post.high), *d_mm)),
            _ => None,
        });
        of.next()
    };
    (0..z.net.sticks.len()).any(|i| {
        let Some((on, _, _)) = z
            .net
            .borne(i)
            .filter(|_| z.net.sticks[i].kind == PartKind::Post)
        else {
            return false;
        };
        let Some(m) = place.post(i) else { return false };
        let askew = matches!(on, PartKind::Hip | PartKind::Valley);
        let foot = foot(i, askew);
        let long = (m.b[2] - m.a[2]) as f64;
        let kind = if z.net.joins(i) {
            JointKind::Splice
        } else {
            JointKind::PostTop
        };
        let top = place.held(kind, Some(on)).iter().find_map(|f| match f {
            Fix::Cap { n, d_mm, .. } => Some((own(*n, *d_mm, post.high), *d_mm)),
            _ => None,
        });
        let head = top.map_or(0.0, |(deep, d)| deep + along(d));
        let own = foot.map_or(0.0, |(deep, d)| deep + along(d));
        let mut short = long < own.max(head);
        if let (Some((foot, d)), Some((deep, e))) = (foot, top) {
            // Every one of the head from every one of the foot.
            let of = |deep: f64, d: f64| {
                let rows = (deep / along(d)).round() as u32;
                (1..=rows).map(move |k| along(d) * f64::from(k))
            };
            short |= of(foot, d).any(|a| of(deep, e).any(|b| (long - b - a).abs() < CROSS_MM));
        }
        short
    })
}

/// The hip or the valley of timber that is narrower than the other one: they meet at the top of
/// that, and the plates on their sides close around the end of a ridge only where both are alike.
/// With the place in the list of the first section as wide as the other's, or of just that one.
fn as_wide(m: RafterKind, s: &Shape, stands: &Stands) -> Option<(PartKind, usize)> {
    let all = [PartKind::Hip, PartKind::Valley];
    let [hip, valley] = all.map(|k| stands.sections.get(&k));
    let (hip, valley) = (hip?, valley?);
    if m != RafterKind::Timber || s.whole || (hip.side - valley.side).abs() < 1.0 {
        return None;
    }
    let at = |k: PartKind, p: &Profile| place_of(m, k, p).0;
    let (h, v) = (at(PartKind::Hip, hip), at(PartKind::Valley, valley));
    let (k, own, other) = if h < v {
        (PartKind::Hip, h, valley)
    } else {
        (PartKind::Valley, v, hip)
    };
    let all = rules().sections(m, k);
    let alike = |i: &usize| (all[*i].side - other.side).abs() < 1.0;
    let next = (own + 1..all.len()).find(alike)?;
    Some((k, next))
}

/// How much wider one of two wings is than the other, where it is: a short hip goes on from the
/// top of the valley to the higher ridge.
fn apart(s: &Shape) -> Option<i64> {
    let valleys = s.creases.iter().filter(|c| c.valley);
    let mut short = valleys.filter_map(|c| place::short_hip(s, along_crease(c, c.to)));
    short.next().map(|long| (2.0 * long).round() as i64)
}

/// Whether two ridges of steel over wings one of which is `wider` by so much are in the way of
/// each other, or leave no room for the hip between them.
fn crowded(wider: i64, m: RafterKind, stands: &Stands) -> bool {
    const LEAST_MM: f64 = 20.0;
    let side = |k: PartKind| stands.sections.get(&k).map_or(0.0, |p| p.side);
    let ridge = side(PartKind::Ridge) / 2.0;
    let leg = side(PartKind::Hip).max(side(PartKind::Valley)) / 2.0;
    let need = ridge.max(leg * SQRT_2 - ridge + LEAST_MM);
    m == RafterKind::Steel && wider as f64 / 2.0 < need
}

/// The place in the list of the first ridge as deep as the ends of the rafters at its sides where
/// the one of `stands` is not: under it are the heads of its posts, all along it those of steel, and
/// of timber the one between the rafters of a gable, where it is wider than the ridge.
fn deeper(m: RafterKind, s: &Shape, net: &Net, stands: &Stands) -> Option<usize> {
    let (ridge, rafter) = (
        stands.sections.get(&PartKind::Ridge)?,
        stands.sections.get(&PartKind::Rafter)?,
    );
    let tan = s.faces[0].tan;
    let post = stands.sections.get(&PartKind::Post).map_or(0.0, |p| p.side);
    let out = (post.max(ridge.side) - ridge.side) / 2.0;
    let (asked, out) = match m {
        // The plate on the head goes out beyond the side of the ridge, under the rafters there.
        RafterKind::Steel => (net.ridge_stands(), out + 10.0),
        RafterKind::Timber => {
            let gables = s.faces.iter().any(|f| f.rake > 0.0);
            (s.hipped() && gables && out > 0.0, out)
        }
    };
    let need = rafter.high * (1.0 + tan * tan).sqrt() + out * tan;
    if !asked || ridge.high >= need {
        return None;
    }
    let (at, _) = place_of(m, PartKind::Ridge, ridge);
    let all = rules().sections(m, PartKind::Ridge);
    (at + 1..all.len()).find(|i| all[*i].high >= need)
}

/// Whether it is the rafter that has to be larger where nothing holds such a joint: the angles
/// and the bolts are on its sides.
fn rafter_of(kind: JointKind, m: RafterKind) -> Option<PartKind> {
    let on = matches!(
        kind,
        JointKind::Eaves | JointKind::Beam | JointKind::Middle | JointKind::Ridge | JointKind::Jack
    );
    (on && m == RafterKind::Timber).then_some(PartKind::Rafter)
}

/// A piece of a member between the places where the roof bends: from joint to joint, how far
/// from the foot of the member it starts, and how long it is there.
#[derive(Clone, Copy, Debug)]
struct Piece {
    stick: usize,
    from: usize,
    to: usize,
    start: f64,
    long: f64,
}

fn pieces(net: &Net, stick: usize) -> Vec<Piece> {
    let x = &net.sticks[stick];
    let mut out = Vec::new();
    let (mut from, mut start, mut long) = (0, 0.0, 0.0);
    for (k, bar) in x.bars.iter().enumerate() {
        long += net.length(*bar);
        if x.bends.contains(&(k + 1)) || k + 1 == x.bars.len() {
            out.push(Piece {
                stick,
                from,
                to: k + 1,
                start,
                long,
            });
            (from, start, long) = (k + 1, start + long, 0.0);
        }
    }
    out
}

/// How far from the lower end of a piece it rests on something.
fn rests(net: &Net, q: &Piece) -> Vec<f64> {
    let x = &net.sticks[q.stick];
    let mut at = 0.0;
    let mut out = Vec::new();
    for k in q.from..=q.to {
        if x.stops[k].holds() {
            out.push(at);
        }
        if k < q.to {
            at += net.length(x.bars[k]);
        }
    }
    out
}

/// How far from the lower end of a piece of a hip, or of a ridge, others end at its sides.
fn ends_at(net: &Net, q: &Piece) -> Vec<f64> {
    let x = &net.sticks[q.stick];
    let mut at = 0.0;
    let mut out = Vec::new();
    for k in q.from..=q.to {
        let here = |y: &net::Stick| {
            let link = [0, 1].map(|end| y.links[end].map(|b| net.bars[b].0[end]));
            y.face.is_some() && link.contains(&Some(x.nodes[k]))
        };
        let of = matches!(x.kind, PartKind::Hip | PartKind::Valley | PartKind::Ridge);
        if of && net.sticks.iter().any(here) {
            out.push(at);
        }
        if k < q.to {
            at += net.length(x.bars[k]);
        }
    }
    out
}

/// How far a splice of a timber member stands from what that rests on, one after another where the
/// covers have no room for bolts enough: as far as covers reach, with the head of a post beside
/// them. The covers of a steel one are shorter.
const AWAY_MM: [f64; 5] = [640.0, 700.0, 780.0, 860.0, 560.0];

/// Where the pieces longer than what the yard sells are spliced: where that asks the least of the
/// joint, with neither part of them too long, clear of what they rest on and of their ends, and
/// not beyond the wall; pieces of one length at one place.
fn splices(z: &Sizing, s: &Stands, tried: &BTreeMap<PartKind, usize>) -> Vec<Splice> {
    let timber = z.stuff.kind == RafterKind::Timber;
    // What the cuts at the ends take: upright ones, those along the side of a hip, and what goes
    // beyond the last posts of a beam.
    let cuts = |x: &net::Stick| {
        const SAW_MM: f64 = 10.0;
        const BEYOND_MM: f64 = 150.0;
        let own = &s.sections[&own_kind(x.kind)];
        let tan = z.shape.faces[x.face.unwrap_or(0)].tan;
        let aside = if matches!(x.kind, PartKind::Jack | PartKind::Hip | PartKind::Valley) {
            own.side
        } else {
            0.0
        };
        match x.kind {
            PartKind::Purlin | PartKind::Ridge => BEYOND_MM,
            _ => own.high * tan + aside * place::steep(tan) + SAW_MM,
        }
    };
    let mut long: BTreeMap<(PartKind, i64), Vec<Piece>> = BTreeMap::new();
    for (n, x) in z.net.sticks.iter().enumerate() {
        // A board that only parts the rafters at the ridge ends on one of them; a timber beam on
        // posts ends on those.
        let stands = x.stops.contains(&Stop::Post);
        let whole = match x.kind {
            PartKind::Post => true,
            PartKind::Purlin => timber,
            PartKind::Ridge if stands => timber,
            PartKind::Ridge => !z.shape.hipped(),
            PartKind::Girder => true,
            _ => false,
        };
        if whole {
            continue;
        }
        let whole = rules().stock(&s.sections[&own_kind(x.kind)].made) - cuts(x);
        for q in pieces(z.net, n).into_iter().filter(|q| q.long > whole) {
            let key = (own_kind(x.kind), (q.long / 10.0).round() as i64);
            long.entry(key).or_default().push(q);
        }
    }
    let mut out = Vec::new();
    for ((kind, _), all) in &long {
        let away_mm =
            AWAY_MM[tried.get(kind).copied().unwrap_or(0)] * if timber { 1.0 } else { 0.6 };
        let made = &s.sections[kind].made;
        let part = rules().stock(made) - cuts(&z.net.sticks[all[0].stick]);
        let l = all[0].long;
        // The places of the first of them, and what any of them asks of a joint there.
        let places: Vec<(f64, f64)> = places(z.net, &all[0])
            .map(|x| {
                let at = x.at - all[0].start;
                // What the bolts on one side of it get, about their middle.
                const ARM_MM: f64 = 250.0;
                let one = |q: &Piece| {
                    let Some(x) = nearest(z.net, q, at) else {
                        return f64::MAX;
                    };
                    let forces = z.sums(s).map(|(w, sum)| z.force_between(s, w, sum, &x));
                    forces
                        .map(|f| f.my.abs() + ARM_MM * f.v.abs())
                        .fold(0.0, f64::max)
                };
                (at, all.iter().map(one).fold(0.0, f64::max))
            })
            .collect();
        // Those of one length may stand on different posts.
        let mut on: Vec<f64> = all.iter().flat_map(|q| rests(z.net, q)).collect();
        on.sort_by(f64::total_cmp);
        // Only the lowest piece has a part beyond the wall.
        let low = all.iter().any(|q| q.from == 0);
        // What ends at the sides of a hip, or of a ridge, leaves the covers half of a bay.
        let beside = ends_at(z.net, &all[0]);
        // Where not all of that can be had the middles of the bays go first, then a part of the
        // way to what it rests on.
        // What it is held by at its upper end takes room there too.
        let head = match kind {
            PartKind::Hip | PartKind::Valley => 600.0,
            _ => 320.0,
        };
        let covers = if timber { 300.0 } else { 200.0 };
        let clear = |at: f64, how: usize| {
            let part: f64 = if how < 2 { 1.0 } else { 0.6 };
            let (away_mm, top) = (part * away_mm, (part * away_mm).max(head + part * covers));
            let away = on.iter().all(|r| (at - r).abs() >= away_mm);
            let out = low && on.first().is_some_and(|r| at < *r);
            let within = |w: &[f64]| {
                let mid = (w[0] + w[1]) / 2.0;
                w[0] < at && at < w[1] && (mid - at).abs() < 0.1 * (w[1] - w[0])
            };
            let mid = how > 0 || beside.is_empty() || beside.windows(2).any(within);
            away && !out && mid && at >= away_mm && at <= l - top
        };
        // The best place of each of so many joints, and whether there is room at all of them.
        let joints = |more: usize| {
            let mut at: Vec<f64> = Vec::new();
            let mut room = true;
            for i in 1..=more {
                let from = at.last().map_or(0.0, |p| p + 2.0 * away_mm);
                let lo = (l - (more - i + 1) as f64 * part).max(from);
                let hi = at.last().copied().unwrap_or(0.0) + part;
                let within = |p: &&(f64, f64)| p.0 >= lo && p.0 <= hi;
                let any = |how: &usize| places.iter().filter(within).any(|p| clear(p.0, *how));
                let how = (0..3).find(any);
                room &= how.is_some();
                let fits = |p: &&(f64, f64)| how.is_none_or(|how| clear(p.0, how));
                let fits = places.iter().filter(within).filter(fits);
                let best = fits.fold(None::<&(f64, f64)>, |b, p| match b {
                    Some(b) if p.1 >= b.1 - 1.0 => Some(b),
                    _ => Some(p),
                });
                at.extend(best.map(|p| p.0));
            }
            (room, at)
        };
        // Two whole boards may leave no room for their joint: three do then.
        let least = (l / part).ceil() as usize - 1;
        let more = [least, least + 1]
            .into_iter()
            .map(joints)
            .find(|(room, _)| *room);
        let (_, at) = more.unwrap_or_else(|| joints(least));
        for at in at {
            out.extend(all.iter().filter_map(|q| nearest(z.net, q, at)));
        }
    }
    out
}

/// The places of a piece a joint of it may stand at, from its lower end: as many between two of
/// those the forces of a bar are read at as `FINE`.
fn places<'a>(net: &'a Net, q: &'a Piece) -> impl Iterator<Item = Splice> + 'a {
    const FINE: usize = 4;
    const PARTS: usize = FINE * (PLACES - 1);
    let x = &net.sticks[q.stick];
    let mut from = q.start;
    (q.from..q.to).flat_map(move |k| {
        let bar = x.bars[k];
        let (long, start) = (net.length(bar), from);
        from += long;
        (0..=PARTS).map(move |p| {
            let place = (p / FINE).min(PLACES - 2);
            Splice {
                stick: q.stick,
                at: start + long * p as f64 / PARTS as f64,
                bar,
                place,
                part: (p - place * FINE) as f64 / FINE as f64,
            }
        })
    })
}

/// The place of another piece nearest to the one so far from its lower end.
fn nearest(net: &Net, q: &Piece, at: f64) -> Option<Splice> {
    let far = |p: &Splice| (p.at - q.start - at).abs();
    places(net, q).min_by(|a, b| far(a).total_cmp(&far(b)))
}

/// What is told of a way.
struct Tale<'a> {
    s: &'a Shape,
    /// The square metres of its slopes with their eaves.
    area: f64,
    way: &'a Way,
    g: &'a Given,
    on: &'a On,
    batten: &'a Batten,
    spacing: f64,
}

/// The square metres of the slopes over a rectangle with their eaves.
fn area(s: &Shape) -> f64 {
    let one = |f: &shape::Face| {
        // Rows across the slope: a hip ends them on both sides.
        const ROWS: usize = 64;
        let beyond = if s.kind == RoofKind::Shed {
            f.eaves
        } else {
            0.0
        };
        let (lo, hi) = (-f.eaves, f.deep + beyond);
        let step = (hi - lo) / ROWS as f64;
        (0..ROWS)
            .map(|i| {
                let t = lo + (i as f64 + 0.5) * step;
                let long = f.to - f.from + 2.0 * f.rake;
                let long = if f.hips() { long - 2.0 * t } else { long };
                let tan = f.tan_at(t);
                long.max(0.0) * step * (1.0 + tan * tan).sqrt()
            })
            .sum::<f64>()
    };
    s.faces.iter().map(one).sum::<f64>() / 1e6
}

/// Millimetres of a drawing.
fn mm(v: [f64; 3]) -> [i64; 3] {
    v.map(|x| x.round() as i64)
}

/// The letters of a mark. The first one is that of a roof: no part of the concrete house has
/// letters like these in any language (`marks` in `data/texts_*.json`).
fn letters(k: PartKind) -> &'static str {
    match k {
        PartKind::Rafter => "RA",
        PartKind::Edge => "RE",
        PartKind::Jack => "RJ",
        PartKind::Hip => "RH",
        PartKind::Valley => "RV",
        PartKind::Purlin => "RP",
        PartKind::Ridge => "RK",
        PartKind::Post => "RS",
        PartKind::Girder => "RT",
        PartKind::Plate => "RM",
        PartKind::Batten => "RL",
        PartKind::Lookout => "RG",
        PartKind::Barge => "RB",
        PartKind::Brace => "RX",
    }
}

impl Tale<'_> {
    fn sizing(&self) -> Sizing<'_> {
        Sizing {
            net: &self.way.net,
            shape: self.s,
            cases: &self.way.cases,
            stuff: stuff(self.g),
        }
    }

    fn profile(&self, k: PartKind) -> &Profile {
        &self.way.stands.sections[&own_kind(k)]
    }

    fn place<'b>(&'b self, z: &'b Sizing<'b>) -> Place<'b> {
        Place {
            s: self.s,
            net: &self.way.net,
            z,
            stands: &self.way.stands,
            lay: &self.way.lay,
            joints: &self.way.joints.joints,
            splices: &self.way.splices,
        }
    }

    /// How much of its strength a piece needs, and its largest moment, shear and thrust.
    fn works(&self, z: &Sizing, c: &Cut) -> ((f64, Why), [f64; 3]) {
        let (Some(n), Some(q)) = (c.stick, c.piece) else {
            return ((0.0, Why::Least), [0.0; 3]);
        };
        let mut force = [0.0f64; 3];
        for (w, sum) in z.sums(&self.way.stands) {
            for bar in &self.way.net.sticks[n].bars[q.from..q.to] {
                for at in 0..PLACES {
                    let f = z.force_at(&self.way.stands, w, sum, *bar, at);
                    for (m, v) in force.iter_mut().zip([f.my, f.v, f.n]) {
                        *m = m.max(v.abs());
                    }
                }
            }
        }
        let made = &c.made;
        if made.t_mm.is_some_and(|t| t >= made.b_mm) {
            // A flat between two joints it is welded to: what goes across it bends it too.
            let area = made.b_mm * made.h_mm;
            let [m, v, n] = force;
            let bends = (m + v * c.long as f64) / (area * made.h_mm / 6.0) + n / area;
            let shears = 1.5 * v / area / 0.58;
            let used = [(bends, Why::Bend), (shears, Why::Shear)];
            let most = used.map(|(s, why)| (s / rules().steel(), why));
            let most = if most[0].0 >= most[1].0 {
                most[0]
            } else {
                most[1]
            };
            return (most, force);
        }
        (z.used(&self.way.stands, n), force)
    }

    fn frame(&self, r: &Roof, made_for: Sha256Hex) -> RoofFrame {
        let z = self.sizing();
        let density = z.stuff.density();
        let place = self.place(&z);
        let mut cuts = place.cuts();
        cuts.extend(place.plates());
        let works: Vec<_> = cuts.iter().map(|c| self.works(&z, c)).collect();
        // The marks: by kind, the long ones first. What is cut in another way, or has the holes
        // of another joint, has a mark of its own.
        type Key = (PartKind, i64, Vec<i64>, String, Vec<usize>);
        let key = |c: &Cut| -> Key {
            let made = format!("{:?}", c.made);
            let only = self.way.joints.only.iter();
            let bored = only.filter(|(_, on)| c.stick.is_some_and(|n| on.contains(&n)));
            let bored = bored.map(|(i, _)| *i).collect();
            (c.kind, -c.long, c.splices.clone(), made, bored)
        };
        let mut groups: BTreeMap<Key, Vec<Vec<usize>>> = BTreeMap::new();
        for (i, c) in cuts.iter().enumerate() {
            let own = groups.entry(key(c)).or_default();
            match own.iter_mut().find(|g| cuts[g[0]].alike(c)) {
                Some(g) => g.push(i),
                None => own.push(vec![i]),
            }
        }
        let mut parts = Vec::new();
        let mut members: Vec<Member> = Vec::new();
        let mut order = vec![0; cuts.len()];
        let mut marks = vec![String::new(); cuts.len()];
        let mut numbers: BTreeMap<PartKind, u32> = BTreeMap::new();
        let kn = |v: f64| (v / 10.0).round() / 100.0;
        for all in groups.values().flatten() {
            let c = &cuts[all[0]];
            let n = numbers.entry(c.kind).or_insert(0);
            *n += 1;
            let mark = format!("{}{n}", letters(c.kind));
            let most = |k: usize| all.iter().map(|i| works[*i].1[k]).fold(0.0, f64::max);
            let worst = all
                .iter()
                .map(|i| works[*i].0)
                .fold((0.0, Why::Least), |a, b| if b.0 > a.0 { b } else { a });
            let area = match (c.kind, c.made.t_mm) {
                (_, Some(t)) if t < c.made.b_mm => self.profile(c.kind).area,
                _ => f64::from(c.made.n) * c.made.b_mm * c.made.h_mm,
            };
            parts.push(Part {
                mark: mark.clone(),
                kind: c.kind,
                made: c.made.clone(),
                length_mm: c.long,
                splices_mm: c.splices.clone(),
                count: all.len() as u32,
                used: (worst.0 * 1000.0).ceil() / 1000.0,
                why: worst.1,
                m_knm: (most(0) / 1e4).round() / 100.0,
                v_kn: kn(most(1)),
                n_kn: kn(most(2)),
                kg: (area * c.long as f64 * 1e-9 * density * all.len() as f64 * 10.0).round()
                    / 10.0,
            });
            for i in all {
                marks[*i] = mark.clone();
                order[*i] = members.len();
                members.push(Member {
                    mark: mark.clone(),
                    ..cuts[*i].member.clone()
                });
            }
        }
        parts.extend(self.battens(density));
        let feet = self.feet(&z);
        let brings = self.brings(&z);
        let braces = self.braces(&feet);
        parts.extend(braces.parts);
        // Which members a joint is of that is not of all of its kind: by those above the bend.
        let above = |on: &Vec<usize>| -> Vec<String> {
            let mut out: Vec<String> = cuts
                .iter()
                .zip(&marks)
                .filter(|(c, _)| c.stick.is_some_and(|n| on.contains(&n)))
                .filter(|(c, _)| c.member.lean_mm.is_some_and(|l| l[0] != 0))
                .map(|(_, m)| m.clone())
                .collect();
            out.sort_by_key(|m| (m.len(), m.clone()));
            out.dedup();
            out
        };
        let mut joints = self.way.joints.joints.clone();
        for (i, on) in &self.way.joints.only {
            joints[*i].marks = above(on);
        }
        joints.extend(braces.joint);
        let details = Details {
            place: &place,
            batten: self.batten,
            cuts: &cuts,
            order,
            joints: &joints,
            only: &self.way.joints.only,
        };
        // Whole members, though one that bends is cut in two; of the section most of them have.
        let told = |kinds: &[PartKind]| -> Option<Told> {
            let of = || parts.iter().filter(|p| kinds.contains(&p.kind));
            let alike = |made: &Made| -> u32 {
                let same = of().filter(|p| p.made == *made);
                same.map(|p| p.count).sum()
            };
            let most = of().rev().max_by_key(|p| alike(&p.made))?;
            let sticks = self.way.net.sticks.iter();
            Some(Told {
                count: sticks.filter(|x| kinds.contains(&x.kind)).count() as u32,
                made: most.made.clone(),
                used: of().map(|p| p.used).fold(0.0, f64::max),
            })
        };
        let kg: f64 = parts.iter().map(|p| p.kg).sum();
        let used = parts
            .iter()
            .map(|p| p.used)
            .chain(joints.iter().map(|j| j.used));
        let summary = RoofSummary {
            rafters: told(&[PartKind::Rafter, PartKind::Edge, PartKind::Jack]).unwrap_or(Told {
                count: 0,
                made: self.profile(PartKind::Rafter).made.clone(),
                used: 0.0,
            }),
            hips: told(&[PartKind::Hip]),
            valleys: told(&[PartKind::Valley]),
            purlins: told(&[PartKind::Purlin]),
            posts: told(&[PartKind::Post]),
            kg: kg.round(),
            m3: (self.g.material == RafterKind::Timber).then(|| {
                let wood = parts.iter().filter(|p| p.kind != PartKind::Brace);
                (wood.map(|p| p.kg).sum::<f64>() / density * 100.0).round() / 100.0
            }),
            pieces: parts.iter().map(|p| p.count).sum(),
            used: used.fold(0.0, f64::max),
            top_mm: self.top(&place),
        };
        let r2 = |v: f64| (v * 100.0).round() / 100.0;
        // As it falls: on the band along the eaves, and above it.
        let snow = |k: usize| {
            let fell = self.on.snow.first();
            r2(fell.map_or(0.0, |w| w[self.s.faces[0].planes[k]].kpa))
        };
        RoofFrame {
            roof: r.id.clone(),
            made_for,
            rules: data::rules_hash(&self.g.norms),
            material: self.g.material,
            instead: None,
            spacing_mm: self.spacing.round() as i64,
            given: self.g.place,
            loads: RoofLoads {
                heavy_kpa: r2(self.on.heavy),
                light_kpa: r2(self.on.light),
                snow_kpa: snow(1),
                snow_edge_kpa: self.s.faces[0].band.map(|_| snow(0)),
                repair_kpa: r2(self.on.repair),
                wind_kpa: r2(self.on.wind),
            },
            lift_mm: self.way.lay.lift.round() as i64,
            batten_step_mm: self.batten.step.round() as i64,
            parts,
            members,
            braces: braces.all,
            feet,
            brings,
            sets: details.sets(),
            details: details.all(),
            joints,
            summary,
        }
    }

    /// The straps over the rafters of a gable.
    fn braces(&self, feet: &[Foot]) -> brace::Braces {
        let high = self.profile(PartKind::Rafter).high;
        let over = |f: &shape::Face, t: f64| self.way.lay.lift + high * place::steep(f.tan_at(t));
        brace::braces(self.s, &self.way.net, self.on, self.g.material, &over, feet)
    }

    /// The top of the battens at the highest place of the roof.
    fn top(&self, place: &Place) -> i64 {
        let by = |a: &&shape::Face, b: &&shape::Face| b.deep.total_cmp(&a.deep);
        let f = self.s.faces.iter().min_by(by).unwrap_or(&self.s.faces[0]);
        let high = self.profile(PartKind::Rafter).high + self.batten.of.high;
        let steep = (1.0 + f.tan * f.tan).sqrt();
        let on = if self.s.kind == RoofKind::Shed {
            f.eaves
        } else {
            0.0
        };
        (place.under(f, f.deep + on) + high * steep).round() as i64
    }

    /// The battens; at a gable the boards that lie in their place there, and the one along its
    /// edge.
    fn battens(&self, density: f64) -> Vec<Part> {
        let b = self.batten;
        let stock = rules().layout.stock_mm;
        let kg =
            |of: &Profile, metres: f64| (metres * of.area * 1e-6 * density * 10.0).round() / 10.0;
        let part = |kind: PartKind, of: &Profile, used: (f64, Why), long: f64, count: f64| Part {
            mark: format!("{}1", letters(kind)),
            kind,
            made: of.made.clone(),
            length_mm: long.round() as i64,
            splices_mm: Vec::new(),
            count: count as u32,
            used: (used.0 * 1000.0).ceil() / 1000.0,
            why: used.1,
            m_knm: 0.0,
            v_kn: 0.0,
            n_kn: 0.0,
            kg: kg(of, count * long / 1000.0),
        };
        let mut area = self.area * 1e6;
        let mut out = Vec::new();
        if let Some(e) = &b.ends {
            if b.wider() {
                area -= e.count as f64 * b.step * e.long;
                let long = (e.long / 10.0).ceil() * 10.0;
                out.push(part(PartKind::Lookout, &e.of, e.used, long, e.count as f64));
            }
            if let Some(c) = &b.corner {
                area -= c.count as f64 * b.step * c.long;
                let long = (c.long / 10.0).ceil() * 10.0;
                let mut own = part(PartKind::Lookout, &c.of, c.used, long, c.count as f64);
                // After those of the gables, where there are any.
                own.mark = format!("{}{}", letters(PartKind::Lookout), out.len() + 1);
                out.push(own);
            }
            if let Some(barge) = &e.barge {
                // Along each edge of a gable.
                let edges = self
                    .way
                    .net
                    .sticks
                    .iter()
                    .filter(|x| x.kind == PartKind::Edge);
                let long = |x: &net::Stick| -> f64 {
                    x.bars.iter().map(|b| self.way.net.length(*b)).sum()
                };
                let long: Vec<f64> = edges.map(long).collect();
                let most = long.iter().copied().fold(0.0, f64::max);
                let most = (most / 10.0).ceil() * 10.0;
                let count = long.len() as f64;
                out.push(part(PartKind::Barge, barge, (0.0, Why::Least), most, count));
            }
        }
        let count = (area / b.step / stock).ceil();
        out.insert(0, part(PartKind::Batten, &b.of, b.used, stock, count));
        out
    }

    /// The joints of the scheme on the concrete, one after another.
    fn on_concrete(&self) -> Vec<(FootKind, usize)> {
        let mut out = Vec::new();
        for x in &self.way.net.sticks {
            for (k, stop) in x.stops.iter().enumerate() {
                let kind = match (x.kind, stop) {
                    (PartKind::Post, Stop::Plate) => FootKind::Post,
                    (PartKind::Post, _) => continue,
                    (_, Stop::Plate) => FootKind::Plate,
                    (_, Stop::Beam) => FootKind::Beam,
                    _ => continue,
                };
                out.push((kind, x.nodes[k]));
            }
        }
        out
    }

    fn feet(&self, z: &Sizing) -> Vec<Foot> {
        let of = |(kind, j): (FootKind, usize)| {
            let (weight, most) = z.stands_on(&self.way.stands, j);
            let r = |v: f64| (v * 100.0).round() / 100.0;
            Foot {
                at: mm(self.way.net.joints[j]),
                kind,
                weight_kn: r(weight),
                most_kn: r(most),
            }
        };
        self.on_concrete().into_iter().map(of).collect()
    }

    /// What each case of its loads does to the concrete at the feet, where these give way as what
    /// holds them does, and the combinations its members were chosen for.
    fn brings(&self, z: &Sizing) -> Brings {
        let at = self.on_concrete();
        let on = |case: usize| -> Vec<[f64; 3]> {
            let of = |(_, j): &(FootKind, usize)| {
                let held = z.held(&self.way.stands, case, *j);
                held.map(|v| (-v / 10.0).round() / 100.0 + 0.0)
            };
            at.iter().map(of).collect()
        };
        let sums = self.way.cases.sums.iter().filter(|x| !x.sag);
        let sums = sums.map(|x| Together {
            parts: x.parts.clone(),
            lasts: x.lasts == Lasts::Always,
            lifts: x.lifts,
        });
        Brings {
            cases: (0..self.way.cases.puts.len()).map(on).collect(),
            sums: sums.collect(),
        }
    }
}
