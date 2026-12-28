// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the frame of a roof is made of, in lists: its members, what holds them together, what
//! stands in the concrete; and the same as `rafters.csv` for any program that opens a table.

use std::collections::BTreeMap;

use sikkatu_model::lang::num2;
use sikkatu_model::rafters::{
    Brace, Fix, Joint, JointKind, Made, Member, Part, PartKind, Pin, PinKind, RafterKind,
    RoofFrame, SetKind, Thing, What,
};

use super::joint::{bolt_length, by_size, cleat_size, plate_size};
use super::words::{mm, words, Words};
use crate::sheet::fill;

/// The nails boards of one member are held together by: how thick and long, and how far apart
/// in a row, mm.
pub const STITCH: (f64, f64, f64) = (4.0, 100.0, 300.0);
/// In a valley: how far on each side of its line boards lie under the gutter, how much of that its
/// pieces lie on each other, and how far over it the covering comes, mm (SP 17, 6.4.1.2 and
/// 6.4.4.9).
const VALLEY: (f64, f64, f64) = (350.0, 150.0, 150.0);
/// How thick a plate that closes the end of a tube is, mm.
const CAP_MM: f64 = 4.0;
/// The nails through a strap into each rafter on its way.
const BY_STRAP: u32 = 2;
/// Over a nut, and the washer under one of a shoe, mm.
const OVER_MM: f64 = 12.0;
const WASHER_MM: f64 = 6.0;

pub const COLUMNS: [&str; 9] = [
    "mark", "name", "section", "length", "count", "total", "kg", "splice", "used",
];
const JOINT_COLUMNS: [&str; 5] = ["joint", "count", "held", "forces", "used"];
const THING_COLUMNS: [&str; 3] = ["thing", "count", "total"];
/// Of the steel of the joints.
pub const PIECE_COLUMNS: [&str; 6] = ["joint", "piece", "size", "each", "all", "kg"];
/// The mass of a cubic millimetre of steel, kg.
const STEEL_KG_MM3: f64 = 7.85e-6;

/// The rows of the schedule of the members.
pub fn members(w: &Words, f: &RoofFrame) -> Vec<Vec<String>> {
    let row = |p: &Part| {
        let long = p.length_mm as f64 * f64::from(p.count) / 1000.0;
        let splices: Vec<String> = p.splices_mm.iter().map(i64::to_string).collect();
        let used = if p.used > 0.0 {
            mm(p.used * 100.0)
        } else {
            String::new()
        };
        vec![
            p.mark.clone(),
            w.part(p.kind, f.material),
            w.of_stock(p.kind, &p.made),
            p.length_mm.to_string(),
            p.count.to_string(),
            num2(long),
            mm(p.kg),
            splices.join(" / "),
            used,
        ]
    };
    f.parts.iter().map(row).collect()
}

/// How much of each section the whole roof takes: its length, and its volume of timber or its
/// mass of steel. A level plate is cut of what the yard sells.
pub fn materials(w: &Words, f: &RoofFrame) -> Vec<Vec<String>> {
    let mut all: Vec<(Made, f64, f64)> = Vec::new();
    let each = f.parts.iter().flat_map(|p| {
        let of = w.stock(p.kind, &p.made).into_iter();
        // The mass is told of steel, that is never made of more than one.
        of.map(move |m| (p, Made { n: 1, ..m }))
    });
    for (p, one) in each {
        let long = p.length_mm as f64 * f64::from(p.count) * f64::from(p.made.n) / 1000.0;
        match all.iter_mut().find(|a| a.0 == one) {
            Some(a) => {
                a.1 += long;
                a.2 += p.kg;
            }
            None => all.push((one, long, p.kg)),
        }
    }
    let row = |(made, long, kg): &(Made, f64, f64)| {
        let timber = made.t_mm.is_none();
        let volume = num2(made.b_mm * made.h_mm * long * 1e-6);
        let [volume, kg] = if timber {
            [volume, String::new()]
        } else {
            [String::new(), mm(*kg)]
        };
        vec![w.made(made), num2(*long), volume, kg]
    };
    all.iter().map(row).collect()
}

fn joints(w: &Words, f: &RoofFrame) -> Vec<Vec<String>> {
    let row = |j: &Joint| {
        let held: Vec<String> = j.held.iter().map(|x| w.fix_of(x, j.of)).collect();
        vec![
            w.joint_of(j, f.material),
            j.count.to_string(),
            held.join("; "),
            w.forces(j),
            mm(j.used * 100.0),
        ]
    };
    f.joints.iter().map(row).collect()
}

/// How wide a member of a kind is, and how high.
fn size(f: &RoofFrame, k: PartKind) -> [f64; 2] {
    let of = f.parts.iter().filter(|p| p.kind == k);
    let sizes = of.map(|p| [f64::from(p.made.n) * p.made.b_mm, p.made.h_mm]);
    sizes.fold([0.0; 2], |a, s| [a[0].max(s[0]), a[1].max(s[1])])
}

fn nut(d: f64) -> f64 {
    (0.85 * d).round()
}

/// A stud that stands so deep and goes through so much, by tens of millimetres.
fn stud(d: f64, deep: f64, through: f64) -> f64 {
    ((deep + through + nut(d) + OVER_MM) / 10.0).ceil() * 10.0
}

/// How many studs go up through the plates on the concrete, by how high those are.
fn through_plates(f: &RoofFrame) -> BTreeMap<i64, u32> {
    let plates: Vec<(&Member, &Made)> = f
        .members
        .iter()
        .filter_map(|m| {
            let part = f.parts.iter().find(|p| p.mark == m.mark)?;
            (part.kind == PartKind::Plate).then_some((m, &part.made))
        })
        .collect();
    let mut out: BTreeMap<i64, u32> = BTreeMap::new();
    for s in f.sets.iter().filter(|s| s.kind == SetKind::Stud) {
        let on = plates.iter().find(|(m, made)| {
            let along = usize::from(m.a[0] == m.b[0]);
            let (lo, hi) = (m.a[along].min(m.b[along]), m.a[along].max(m.b[along]));
            let aside = (s.at[1 - along] - m.a[1 - along]).abs() as f64;
            // On its own concrete: another plate may lie right over it.
            let here = (s.at[2] - m.a[2]).abs() <= 1;
            here && (lo..=hi).contains(&s.at[along]) && aside < made.b_mm / 2.0
        });
        if let Some((_, made)) = on {
            *out.entry(made.h_mm.round() as i64).or_default() += 1;
        }
    }
    out
}

const THINGS: [&str; 13] = [
    "studs",
    "embedded",
    "angles",
    "open",
    "boards",
    "bolts",
    "nails",
    "sharp",
    "screws",
    "butt",
    "weld",
    "valley_board",
    "valley_gutter",
];

/// Things to buy with their sizes, how many, and how many metres where they are long.
struct List<'a> {
    w: &'a Words,
    all: BTreeMap<(usize, Vec<i64>), (String, u32, f64)>,
}

impl List<'_> {
    fn put(&mut self, k: &str, sizes: &[(&str, f64)], pieces: u32, metres: f64) {
        if pieces == 0 && metres <= 0.0 {
            return;
        }
        let at = THINGS.iter().position(|x| *x == k).unwrap_or(THINGS.len());
        let by = sizes.iter().map(|s| (s.1 * 10.0).round() as i64).collect();
        let vars: Vec<(&str, String)> = sizes
            .iter()
            .map(|s| (s.0, sikkatu_model::lang::num(s.1)))
            .collect();
        let name = || (fill(&self.w.buy(k), &vars), 0, 0.0);
        let row = self.all.entry((at, by)).or_insert_with(name);
        row.1 += pieces;
        row.2 += metres;
    }

    fn bolts(&mut self, d: f64, joins: f64, n: u32) {
        let long = bolt_length(joins, d) as f64;
        self.put("bolts", &[("d", d), ("l", long)], n, 0.0);
    }
}

fn kind_of(f: &RoofFrame, m: &Member) -> Option<PartKind> {
    f.parts.iter().find(|p| p.mark == m.mark).map(|p| p.kind)
}

/// Where hips end at their tops over a house with a valley: how many of them do, and at how many
/// places. One at the other end of a short hip is drawn with the top of the valley that comes
/// from, and counted there.
fn tops(f: &RoofFrame) -> Option<[u32; 2]> {
    const NEAR_MM: i64 = 60;
    let near = |p: [i64; 3], q: [i64; 3], far: i64| {
        (p[0] - q[0]).abs() <= far && (p[1] - q[1]).abs() <= far
    };
    let of = |k: PartKind| {
        let own = f.members.iter().filter(move |m| kind_of(f, m) == Some(k));
        own.collect::<Vec<_>>()
    };
    let (hips, valleys) = (of(PartKind::Hip), of(PartKind::Valley));
    let star = |j: &&Joint| j.kind == JointKind::HipTop && j.of == Some(PartKind::Valley);
    let held = f.joints.iter().find(star).map(|j| &j.held)?;
    let short = held
        .iter()
        .any(|x| matches!(x, Fix::Bent { short: Some(_), .. }));
    let tops = hips
        .iter()
        .filter(|m| !hips.iter().any(|o| near(o.a, m.b, 2)));
    let mut places: Vec<([i64; 3], u32)> = Vec::new();
    for m in tops {
        match places.iter_mut().find(|p| near(p.0, m.b, NEAR_MM)) {
            Some(p) => p.1 += 1,
            None => places.push((m.b, 1)),
        }
    }
    if short {
        // Where the hips end that begin where a valley does end.
        let from = |m: &&&Member| valleys.iter().any(|v| near(v.b, m.a, 4 * NEAR_MM));
        let ends: Vec<[i64; 3]> = hips.iter().filter(from).map(|m| m.b).collect();
        places.retain(|p| !ends.iter().any(|e| near(p.0, *e, NEAR_MM)));
    }
    Some([places.iter().map(|p| p.1).sum(), places.len() as u32])
}

/// The valleys: how long all of them are from the eaves up, metres.
fn valleys(f: &RoofFrame) -> f64 {
    let own = f
        .members
        .iter()
        .filter(|m| kind_of(f, m) == Some(PartKind::Valley));
    let long = own.map(|m| {
        let d = [0, 1, 2].map(|k| (m.b[k] - m.a[k]) as f64);
        (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
    });
    long.sum::<f64>() / 1000.0
}

/// How often the straps over a roof cross a rafter between their ends.
fn crossed(f: &RoofFrame) -> u32 {
    let own = |m: &&Member| matches!(kind_of(f, m), Some(PartKind::Rafter | PartKind::Edge));
    let rafters: Vec<&Member> = f.members.iter().filter(own).collect();
    let over = |b: &Brace, m: &Member| {
        // Along the ridge, and up the slope.
        let k = usize::from((m.b[0] - m.a[0]).abs() > (m.b[1] - m.a[1]).abs());
        let part = (m.a[k] - b.a[k]) as f64 / (b.b[k] - b.a[k]) as f64;
        let up = b.a[1 - k] as f64 + part * (b.b[1 - k] - b.a[1 - k]) as f64;
        let (lo, hi) = (m.a[1 - k].min(m.b[1 - k]), m.a[1 - k].max(m.b[1 - k]));
        (0.01..0.99).contains(&part) && lo as f64 <= up && up <= hi as f64
    };
    let of = |b: &Brace| rafters.iter().filter(|m| over(b, m)).count();
    f.braces.iter().map(of).sum::<usize>() as u32
}

/// A piece of steel that is cut for the joints of one kind.
pub struct Piece<'a> {
    pub joint: &'a Joint,
    /// The joint that shows it, by its place among those of the frame.
    pub shown: usize,
    pub what: What,
    /// How thick it is, how wide and how long: what it is cut of. Of an angle, how wide its legs
    /// are.
    pub size: [i64; 3],
    /// How many of them one joint has, and all of them.
    pub each: u32,
    pub all: u32,
}

impl Piece<'_> {
    fn sizes(&self) -> String {
        let [t, wide, long] = self.size;
        if self.what == What::Cleat {
            format!("{wide}\u{d7}{wide}\u{d7}{t}, L = {long}")
        } else {
            format!("{t}\u{d7}{wide}\u{d7}{long}")
        }
    }

    pub fn kg(&self) -> f64 {
        let [t, wide, long] = self.size.map(|v| v as f64);
        let across = if self.what == What::Cleat {
            2.0 * wide - t
        } else {
            wide
        };
        t * across * long * STEEL_KG_MM3 * f64::from(self.all)
    }
}

/// All steel that is cut for the joints, joint by joint. Angles for nails are bought as they
/// are, and a plate that is cast in comes with its bars.
pub fn pieces(f: &RoofFrame) -> Vec<Piece<'_>> {
    const CUT: [What; 11] = [
        What::Base,
        What::Back,
        What::Side,
        What::Seat,
        What::Gusset,
        What::Rib,
        What::Cap,
        What::Cleat,
        What::Cover,
        What::Bent,
        What::Shelf,
    ];
    let mut out = Vec::new();
    for j in &f.joints {
        // The head of a post under a purlin is drawn with the rafter over it.
        let beside = |t: &Thing| t.next == Some(j.kind) && j.of == Some(PartKind::Purlin);
        let own = f.details.iter().position(|d| d.is_of(j));
        let next = || f.details.iter().position(|d| d.things.iter().any(beside));
        let Some(shown) = own.or_else(next) else {
            continue;
        };
        // Two hips are drawn at each end of the ridge, all four where there is none; at the top of
        // a valley all there is.
        let together = j.held.iter().find_map(|x| match x {
            Fix::Bent { .. } if j.of == Some(PartKind::Valley) => Some(1),
            Fix::Bent { ridge, .. } => Some(if ridge.is_some() { 2 } else { 4 }),
            _ => None,
        });
        let count = match (together, tops(f)) {
            (Some(2), Some([_, places])) => places,
            _ => j.count.div_ceil(together.unwrap_or(1)),
        };
        let cast = j.held.iter().any(|x| matches!(x, Fix::Embedded { .. }));
        for what in CUT {
            if what == What::Base && cast {
                continue;
            }
            let all = f.details[shown].things.iter().filter(|t| {
                let here = if own.is_some() {
                    t.next.is_none()
                } else {
                    beside(t)
                };
                here && t.what == what && t.t_mm.is_some_and(|t| t > 0.0)
            });
            let by = if what == What::Cleat {
                // Its two legs are told, the upright one first.
                let one = all.step_by(2).map(|t| {
                    let [wide, long] = cleat_size(t).map(|v| v.round() as i64);
                    [t.t_mm.unwrap_or(0.0).round() as i64, wide, long]
                });
                one.fold(BTreeMap::new(), |mut by, size| {
                    *by.entry(size).or_default() += 1;
                    by
                })
            } else {
                by_size(all)
            };
            out.extend(by.into_iter().map(|(size, each)| Piece {
                joint: j,
                shown,
                what,
                size,
                each,
                all: each * count,
            }));
        }
    }
    out
}

/// The rows of the steel of the joints: each joint by its number on the sheets, or by its name.
pub fn piece_rows(w: &Words, f: &RoofFrame, numbers: Option<&[String]>) -> Vec<Vec<String>> {
    let all = pieces(f);
    let row = |p: &Piece| {
        let joint = match numbers {
            Some(n) => n[p.shown].clone(),
            None => w.joint_of(p.joint, f.material),
        };
        vec![
            joint,
            w.piece(p.what),
            p.sizes(),
            p.each.to_string(),
            p.all.to_string(),
            sikkatu_model::lang::num((p.kg() * 10.0).round() / 10.0),
        ]
    };
    let mut rows: Vec<(usize, Vec<String>)> = all
        .iter()
        .map(|p| {
            let r = row(p);
            // By the number of the joint.
            (numbers.map_or(0, |_| r[0].parse().unwrap_or(0)), r)
        })
        .collect();
    rows.sort_by_key(|r| r.0);
    let mut rows: Vec<Vec<String>> = rows.into_iter().map(|r| r.1).collect();
    if rows.len() > 1 {
        let kg: f64 = all.iter().map(Piece::kg).sum();
        let mut sum = vec![String::new(); PIECE_COLUMNS.len()];
        sum[1] = w.column("sum");
        sum[5] = mm(kg);
        rows.push(sum);
    }
    rows
}

/// What holds the whole roof together, to be bought: how many pieces of each thing, and how
/// many metres where it is long.
pub fn things(w: &Words, f: &RoofFrame) -> Vec<Vec<String>> {
    let mut l = List {
        w,
        all: BTreeMap::new(),
    };
    // The boards of a member, in two rows.
    let boards = f.parts.iter().filter(|p| p.made.t_mm.is_none());
    for p in boards.filter(|p| p.made.n > 1) {
        let along = (p.length_mm as f64 / STITCH.2).ceil() as u32;
        let n = 2 * (p.made.n - 1) * along * p.count;
        l.put("nails", &[("d", STITCH.0), ("l", STITCH.1)], n, 0.0);
    }
    let wide = |k: PartKind| size(f, k)[0];
    for j in &f.joints {
        let c = j.count;
        let own = j.made.as_ref().map(|m| f64::from(m.n) * m.b_mm);
        let kind = if j.of == Some(PartKind::Edge) {
            PartKind::Edge
        } else {
            PartKind::Rafter
        };
        let own = own.unwrap_or_else(|| wide(kind));
        // The covers as they are drawn: at the ridge they go on over the board there.
        let drawn = f.details.iter().find(|d| d.is_of(j));
        let mut covers = drawn.into_iter().flat_map(|d| &d.things);
        let cover = covers.find(|t| {
            matches!(t.what, What::Board | What::Cover) && t.t_mm.is_some_and(|t| t > 0.0)
        });
        let cover = |high: f64, long: f64| {
            let [high, long] = cover.map_or([high, long], plate_size);
            [("high", high.round()), ("long", long.round())]
        };
        for x in &j.held {
            match *x {
                Fix::Angles {
                    n,
                    deg,
                    leg_mm,
                    wide_mm,
                    t_mm,
                    nails,
                    d_mm,
                    l_mm,
                } => {
                    let sizes = [("leg", leg_mm), ("wide", wide_mm), ("t", t_mm)];
                    // A pair of rafters has them on both sides of the ridge it ends at.
                    let two = j.kind == JointKind::Ridge && j.held.len() == 1;
                    let c = if two { 2 * c } else { c };
                    let k = if deg == 90 { "angles" } else { "open" };
                    l.put(k, &sizes, n * c, 0.0);
                    let all = n * (nails[0] + nails[1]) * c;
                    l.put("sharp", &[("d", d_mm), ("l", l_mm)], all, 0.0);
                }
                Fix::Covers {
                    steel,
                    bolts,
                    t_mm,
                    high_mm,
                    long_mm,
                    ..
                } => {
                    l.bolts(bolts.d_mm, own + 2.0 * t_mm, 2 * bolts.n * c);
                    if !steel {
                        let [high, long] = cover(high_mm, long_mm);
                        l.put("boards", &[("t", t_mm), high, long], 2 * c, 0.0);
                    }
                }
                // As they are drawn: what meets there is of many kinds.
                Fix::Bent { .. } if j.of == Some(PartKind::Valley) => {
                    let pins = drawn.into_iter().flat_map(|d| &d.pins);
                    for p in pins.filter(|p| p.what == PinKind::Bolt) {
                        l.bolts(p.d_mm, p.long(), c);
                    }
                }
                Fix::Bent {
                    hip, t_mm, ridge, ..
                } => {
                    // Two hips meet at each end of the ridge.
                    let [hips, ends] = tops(f).unwrap_or([c, c.div_ceil(2)]);
                    let through = wide(PartKind::Hip) + 2.0 * t_mm;
                    l.bolts(hip.d_mm, through, hip.n * hips);
                    if let Some(r) = ridge {
                        let across = wide(PartKind::Ridge) + 2.0 * t_mm;
                        l.bolts(r.bolts.d_mm, across, r.bolts.n * ends);
                    }
                }
                Fix::Nails { n, d_mm, l_mm } => {
                    l.put("nails", &[("d", d_mm), ("l", l_mm)], n * c, 0.0);
                }
                Fix::Screws { n, d_mm, l_mm } => {
                    l.put("screws", &[("d", d_mm), ("l", l_mm)], n * c, 0.0);
                }
                Fix::Cap {
                    n, d_mm, side_mm, ..
                } => {
                    let borne = j.of.map_or(0.0, wide);
                    l.bolts(d_mm, borne + 2.0 * side_mm, n * c);
                    l.bolts(d_mm, wide(PartKind::Post) + 2.0 * side_mm, n * c);
                }
                Fix::Hanger {
                    t_mm,
                    n,
                    d_mm,
                    l_mm,
                    bolt_mm,
                    ..
                } => {
                    l.put("screws", &[("d", d_mm), ("l", l_mm)], n * c, 0.0);
                    l.bolts(bolt_mm, wide(PartKind::Rafter) + 2.0 * t_mm, c);
                }
                Fix::Studs { d_mm, deep_mm, .. } => {
                    for (plate, n) in through_plates(f) {
                        let long = stud(d_mm, deep_mm, plate as f64 + WASHER_MM);
                        l.put("studs", &[("d", d_mm), ("l", long)], n, 0.0);
                    }
                }
                Fix::Shoe {
                    n,
                    d_mm,
                    t_mm,
                    bolts,
                    bolt_mm,
                    side_mm,
                    ..
                } => {
                    let own = f.details.iter().filter(|x| x.kind == j.kind);
                    let deep = own
                        .flat_map(|x| &x.pins)
                        .filter(|p| p.what == PinKind::Stud);
                    let deep = deep.map(|p| -p.b[2]);
                    let long = stud(d_mm, deep.fold(200.0, f64::max), t_mm + WASHER_MM / 2.0);
                    l.put("studs", &[("d", d_mm), ("l", long)], n * c, 0.0);
                    let through = match (j.kind, j.of) {
                        (JointKind::PostFoot, _) => size(f, PartKind::Post)[1],
                        (_, Some(k @ (PartKind::Valley | PartKind::Girder))) => wide(k),
                        _ => wide(PartKind::Hip),
                    };
                    l.bolts(bolt_mm, through + 2.0 * side_mm, bolts * c);
                }
                Fix::Embedded {
                    n,
                    d_mm,
                    bar_mm,
                    long_mm,
                    wide_mm,
                    t_mm,
                    bolts,
                    bolt_mm,
                    side_mm,
                    ..
                } => {
                    l.bolts(bolt_mm, wide(PartKind::Hip) + 2.0 * side_mm, bolts * c);
                    // With what of a bar goes down from the plate first.
                    let own = f.details.iter().filter(|x| x.kind == j.kind);
                    let whole = own.flat_map(|x| Pin::bars(&x.pins)).next();
                    let whole = whole.map(|b| b.iter().map(Pin::long).sum::<f64>().round());
                    let sizes = [
                        ("t", t_mm),
                        ("wide", wide_mm.min(long_mm)),
                        ("long", long_mm.max(wide_mm)),
                        ("n", f64::from(n)),
                        ("d", d_mm),
                        ("bar", whole.unwrap_or(bar_mm)),
                    ];
                    l.put("embedded", &sizes, c, 0.0);
                }
                Fix::Weld { leg_mm, long_mm } => {
                    let metres = long_mm * f64::from(c) / 1000.0;
                    l.put("weld", &[("leg", leg_mm)], 0, metres);
                }
                Fix::WeldPlates {
                    leg_mm,
                    long_mm,
                    butt,
                    ..
                } => {
                    if let (true, Some(m)) = (butt, &j.made) {
                        // All around the section, that of each of its two channels.
                        let own = 2.0 * (m.b_mm + m.h_mm) * f64::from(m.n);
                        l.put("butt", &[], 0, own * f64::from(c) / 1000.0);
                    }
                    // Along the two long edges of each.
                    let metres = 4.0 * long_mm * f64::from(c) / 1000.0;
                    l.put("weld", &[("leg", leg_mm)], 0, metres);
                }
            }
        }
    }
    // On every rafter it crosses a strap holds too.
    let ends = f.joints.iter().find(|j| j.kind == JointKind::Brace);
    let across = crossed(f);
    match ends.and_then(|j| j.held.first()) {
        Some(Fix::Nails { d_mm, l_mm, .. }) => {
            l.put(
                "nails",
                &[("d", *d_mm), ("l", *l_mm)],
                BY_STRAP * across,
                0.0,
            );
        }
        Some(Fix::Weld { leg_mm, .. }) => {
            // Along both its edges.
            let metres = f64::from(across) * 2.0 * wide(PartKind::Rafter) / 1000.0;
            l.put("weld", &[("leg", *leg_mm)], 0, metres);
        }
        _ => {}
    }
    // Under the gutter of a valley.
    let batten = f.parts.iter().find(|p| p.kind == PartKind::Batten);
    let long = valleys(f);
    if let Some(p) = batten {
        let sizes = [("t", p.made.h_mm), ("wide", 2.0 * VALLEY.0)];
        l.put("valley_board", &sizes, 0, long);
    }
    l.put("valley_gutter", &[], 0, long);
    let told = |some: bool, v: String| if some { v } else { String::new() };
    let row = |(name, pieces, long): (String, u32, f64)| {
        vec![
            name,
            told(pieces > 0, pieces.to_string()),
            told(long > 0.0, num2(long)),
        ]
    };
    l.all.into_values().map(row).collect()
}

/// What stands in the concrete before it is poured, and how many of each.
pub fn sets(f: &RoofFrame) -> Vec<Vec<String>> {
    let w = words();
    let own = [w.buy_head("studs"), w.buy_head("embedded")];
    let all = things(w, f).into_iter();
    all.filter(|r| own.iter().any(|h| r[0].starts_with(h.as_str())))
        .map(|r| vec![r[0].clone(), r[1].clone()])
        .collect()
}

/// What the roof was reckoned for and how it is built.
pub fn notes(f: &RoofFrame) -> Vec<String> {
    let w = words();
    let l = &f.loads;
    // The straps over the rafters, and how their ends hold.
    let brace = f.parts.iter().find(|p| p.kind == PartKind::Brace);
    let ends = f.joints.iter().find(|j| j.kind == JointKind::Brace);
    let [n, d, long] = match ends.and_then(|j| j.held.first()) {
        Some(Fix::Nails { n, d_mm, l_mm }) => [f64::from(*n), *d_mm, *l_mm],
        Some(Fix::Weld { leg_mm, long_mm }) => [*leg_mm, 0.0, *long_mm],
        _ => [0.0; 3],
    };
    let vars = [
        ("heavy", num2(l.heavy_kpa)),
        ("snow", num2(l.snow_kpa)),
        ("wind", num2(l.wind_kpa)),
        ("d", mm(STITCH.0)),
        ("l", mm(STITCH.1)),
        ("apart", mm(STITCH.2)),
        ("sheet", super::number(super::PLATES)),
        ("strap", brace.map_or(String::new(), |p| w.made(&p.made))),
        ("ends", mm(n)),
        ("nail", format!("{}\u{d7}{}", mm(d), mm(long))),
        ("long", mm(long)),
        ("each", BY_STRAP.to_string()),
        ("board", mm(VALLEY.0)),
        ("lap", mm(VALLEY.1)),
        ("over", mm(VALLEY.2)),
        ("cap", mm(CAP_MM)),
    ];
    let own: &[&str] = match f.material {
        RafterKind::Timber => &["timber", "damp", "apart", "notch", "bolts", "angles"],
        // Of channels that make a box, and of whole ones only.
        RafterKind::Steel if f.parts.iter().any(|p| p.made.n > 1 && !p.made.tube) => {
            &["steel", "box"]
        }
        RafterKind::Steel => &["steel"],
    };
    // Nothing drips into what is hollow, nor can it be painted inside.
    let hollow = |p: &Part| p.made.t_mm.is_some() && (p.made.tube || p.made.n > 1);
    let caps: &[&str] = if f.parts.iter().any(hollow) {
        &["caps"]
    } else {
        &[]
    };
    // A cut aslant is told by its left and right side: the back is always on one of them.
    let channel = |p: &Part| {
        let made = &p.made;
        let open = made.n == 1 && made.t_mm.is_some() && !made.tube && made.flange_mm.is_none();
        open && matches!(p.kind, PartKind::Rafter | PartKind::Jack | PartKind::Edge)
    };
    let backs: &[&str] = match (f.parts.iter().any(channel), valleys(f) > 0.0) {
        (true, true) => &["backs_valley"],
        (true, false) => &["backs"],
        _ => &[],
    };
    // Boards on both sides of a hip, or of a valley, and short rafters that come to them.
    let leg = |j: &&Joint| {
        let of = matches!(j.of, Some(PartKind::Hip | PartKind::Valley));
        of && matches!(j.kind, JointKind::Break | JointKind::Splice)
    };
    let mut boards = f.joints.iter().filter(leg).flat_map(|j| &j.held);
    let filler: &[&str] = match boards.any(|x| matches!(x, Fix::Covers { steel: false, .. })) {
        true => &["filler"],
        false => &[],
    };
    // Those at the hips are not like the others.
    let held = f.joints.iter().flat_map(|j| &j.held);
    let wide = |x: &Fix| matches!(x, Fix::Angles { deg, .. } if *deg != 90);
    let open: &[&str] = if held.into_iter().any(wide) {
        &["open"]
    } else {
        &[]
    };
    let built = f.parts.iter().any(|p| w.stock(p.kind, &p.made).len() > 1);
    let stack: &[&str] = match (f.material, built) {
        (RafterKind::Steel, _) => &[],
        (_, false) => &["plates"],
        (_, true) => &["plates", "stack"],
    };
    let snow: &[&str] = if l.snow_kpa > 0.0 { &["snow"] } else { &[] };
    let valley: &[&str] = if valleys(f) > 0.0 { &["valley"] } else { &[] };
    // The plate ends at the shoe of a valley.
    let one: &[&str] = match f.material {
        RafterKind::Timber if !valley.is_empty() => &["one"],
        _ => &[],
    };
    let braces: &[&str] = match (f.braces.is_empty(), f.material) {
        (true, _) => &[],
        (_, RafterKind::Timber) => &["straps"],
        (_, RafterKind::Steel) => &["flats"],
    };
    let keys = ["loads"]
        .iter()
        .chain(snow)
        .chain(own)
        .chain(caps)
        .chain(backs)
        .chain(open)
        .chain(filler)
        .chain(one)
        .chain(stack)
        .chain(valley)
        .chain(braces)
        .chain(&["sets", "missing"]);
    keys.map(|k| fill(&w.note(k), &vars)).collect()
}

/// The schedule as a table for any program that opens one: semicolons between the columns, and
/// the mark a table program knows the letters by.
pub fn csv(f: &RoofFrame) -> String {
    let w = words();
    let mut out = String::from("\u{feff}");
    let mut put = |cells: &[String]| {
        let cells: Vec<String> = cells
            .iter()
            .map(|c| match c.contains([';', '"', '\n']) {
                true => format!("\"{}\"", c.replace('"', "\"\"")),
                false => c.clone(),
            })
            .collect();
        out.push_str(&cells.join(";"));
        out.push('\n');
    };
    put(&[w.title(f)]);
    put(&COLUMNS.map(|k| w.column(k)));
    for row in members(w, f) {
        put(&row);
    }
    put(&[]);
    put(&JOINT_COLUMNS.map(|k| w.column(k)));
    for row in joints(w, f) {
        put(&row);
    }
    put(&[]);
    put(&THING_COLUMNS.map(|k| w.column(k)));
    for row in things(w, f) {
        put(&row);
    }
    let steel = piece_rows(w, f, None);
    if !steel.is_empty() {
        put(&[]);
        put(&PIECE_COLUMNS.map(|k| w.column(k)));
        for row in steel {
            put(&row);
        }
    }
    put(&[]);
    for note in notes(f) {
        put(&[note]);
    }
    out
}
