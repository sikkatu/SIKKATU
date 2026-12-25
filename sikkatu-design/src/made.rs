// SPDX-License-Identifier: AGPL-3.0-or-later
//! The file of a design ([`sikkatu_model::design`], PR 5.2): the bars that were chosen, how
//! they are used, what they weigh.

use std::collections::BTreeMap;

use serde_json::json;
use sikkatu_model::canonical::content_hash;
use sikkatu_model::design::*;
use sikkatu_model::results::Forces;
use sikkatu_model::{CmbId, MaterialKind, Project, Real, Sha256Hex, Xy};
use sikkatu_norms::country::Country;
use sikkatu_norms::NormPackage;

use crate::acts::Acts;
use crate::beam::{Face, Judge, Line, Ready, Tied, Used};
use crate::house::{Chosen, House, Refused};
use crate::net::{largest, More, Netted, Plate};
use crate::plate::{BOTTOM, TOP};
use crate::practice::{kg_m, practice, Shop, TEXT};
use crate::slabs::{ground_metres, Slabs};

fn round(v: f64, places: i32) -> Real {
    let k = [1.0, 10.0, 100.0, 1000.0][places as usize];
    // No minus before a nought.
    Real((v * k).round() / k + 0.0)
}

/// A part of the strength, up: what is said to be used is never less than what is.
fn part(v: f64) -> Real {
    Real(((v * 1000.0 - 1e-6).ceil() / 1000.0).max(0.0) + 0.0)
}

/// The hash of the numbers bars are chosen by: those of the package, ours, and what the shops
/// of the country sell. None for a project whose steel the package does not have.
pub fn rules_hash(
    p: &Project,
    norms: &dyn NormPackage,
    country: Option<&Country>,
) -> Option<Sha256Hex> {
    let steel = p
        .lib
        .materials
        .iter()
        .find(|m| m.kind == MaterialKind::Rebar)?;
    let shop = Shop::of(country, norms, &steel.norm_class, &steel.grade)?;
    let ties: Vec<_> = shop
        .ties
        .iter()
        .map(|t| json!([t.grade, t.class, t.d, t.ribbed, t.rsw]))
        .collect();
    content_hash(&json!({
        "chooser": CHOOSER,
        "norms": norms.design_hash(),
        "practice": serde_json::from_str::<serde_json::Value>(TEXT).ok()?,
        "steel": [steel.grade, steel.norm_class],
        "main": shop.main,
        "nets": shop.nets,
        "ties": ties,
        "stock": shop.stock,
        "hour": shop.hour_kg,
    }))
    .ok()
}

/// The bars a house has, by their diameters: bent into stirrups or not, metres.
#[derive(Default)]
struct Bill(BTreeMap<(i64, bool), f64>);

impl Bill {
    fn add(&mut self, d: i64, bent: bool, metres: f64) {
        *self.0.entry((d, bent)).or_default() += metres;
    }

    fn kg(&self) -> f64 {
        self.0.iter().map(|((d, _), m)| kg_m(*d as f64) * m).sum()
    }

    fn join(&mut self, more: &Bill) {
        for ((d, bent), m) in &more.0 {
            self.add(*d, *bent, *m);
        }
    }
}

/// The metres of the bars of a line.
fn bill(judge: &Judge, line: &Line, ready: &[Ready], t: &Tied, tie: i64, hung: u32) -> Bill {
    let mut out = Bill::default();
    let last = line.spans.len() - 1;
    let concrete = line.spans[0].concrete;
    let one =
        |d: i64, length: f64| 2.0 * (length + judge.laps(length, d as f64, concrete)) / 1000.0;
    let ends = judge.bend(line, 0) + judge.bend(line, last);
    out.add(t.top, false, one(t.top, line.length() + ends));
    out.add(t.bottom, false, one(t.bottom, line.length()));
    for (j, e) in t.over.iter().enumerate().filter(|(_, e)| e.row.n > 0) {
        let length = judge.over_support(line, j, e.reach);
        out.add(e.row.d, false, f64::from(e.row.n) * length / 1000.0);
    }
    for (i, r) in ready.iter().enumerate() {
        let row = t.under[i].row;
        if row.n > 0 {
            let length = Judge::from_support(r.free, row.d);
            out.add(row.d, false, f64::from(row.n) * length / 1000.0);
        }
        let n = Judge::count(r, &t.ties[i]);
        out.add(tie, true, f64::from(n) * judge.ring(line, &r.span) / 1000.0);
    }
    let ring = judge.ring(line, &line.spans[0]);
    out.add(tie, true, f64::from(hung) * ring / 1000.0);
    out
}

/// The bars between the corners of a face.
fn more(judge: &Judge, line: &Line, f: Face, top: bool) -> Option<MoreBars> {
    let [_, second] = judge.rows(line, line.spans[0].b, f, top, false)?;
    (f.more.n > 0).then_some(MoreBars {
        n: f.more.n,
        d_mm: f.more.d,
        second,
    })
}

/// The bars of a house for the forces of its analysis, the run `analysis`. `country` is where
/// they are bought.
pub fn reinforce(
    p: &Project,
    forces: &Forces,
    analysis: &str,
    scheme_hash: &Sha256Hex,
    norms: &dyn NormPackage,
    country: Option<&Country>,
) -> Result<Design, Refused> {
    let acts = Acts::new(p, forces, norms).ok_or(Refused::Stale)?;
    let steel = p
        .lib
        .materials
        .iter()
        .find(|m| m.kind == MaterialKind::Rebar);
    let steel = steel.ok_or(Refused::NoSteel)?;
    let shop = Shop::of(country, norms, &steel.norm_class, &steel.grade).ok_or(Refused::NoSteel)?;
    let house = House::new(p, forces, &acts, norms, &shop)?;
    let chosen = house.choose()?;
    let rules = rules_hash(p, norms, country).ok_or(Refused::NoSteel)?;
    let ids = &acts.ends.ids;
    let mut whole = Bill::default();
    let columns = of_columns(&house, &chosen, ids, &mut whole);
    let columns_kg = whole.kg();
    let lines = of_lines(&house, &chosen, ids, &mut whole);
    let frame_kg = whole.kg();
    let slabs = house.slabs(&chosen.tie)?;
    let plates = of_plates(&house, &slabs, &chosen, ids, &mut whole);
    let flights = of_flights(&slabs, &chosen, &mut whole);
    let ground = of_ground(&slabs, &chosen, &mut whole);
    let kg = whole.kg();
    let mut by_diameter: Vec<SteelSum> = whole
        .0
        .iter()
        .map(|((d, ties), m)| SteelSum {
            d_mm: *d,
            ties: *ties,
            m: round(*m, 0),
            kg: round(kg_m(*d as f64) * m, 0),
        })
        .collect();
    by_diameter.sort_by_key(|s| (s.ties, s.d_mm));
    let mistakes = mistakes(&columns, &lines, &plates, &flights);
    let hours = whole
        .0
        .iter()
        .map(|((d, bent), m)| Shop::hours(*d as f64, *m, *bent));
    let summary = DesignSummary {
        kg: round(kg, 0),
        columns_kg: round(columns_kg, 0),
        beams_kg: round(frame_kg - columns_kg, 0),
        slabs_kg: round(kg - frame_kg, 0),
        hours: round(hours.sum(), 0),
        by_diameter,
        columns: kinds_of(columns.iter().map(|c| (c.bars.d_mm, c.bars.n)))
            .into_iter()
            .map(|((d_mm, n), columns)| ColumnKind { columns, n, d_mm })
            .collect(),
        steps: kinds_of(
            lines
                .iter()
                .flat_map(|l| &l.spans)
                .map(|s| (s.ties.near_mm, s.ties.between_mm)),
        )
        .into_iter()
        .map(|((near_mm, between_mm), spans)| StepKind {
            spans,
            near_mm,
            between_mm,
        })
        .collect(),
        nets: kinds_of(plates.iter().map(|q| (q.raft, q.d_mm, q.step_mm)))
            .into_iter()
            .map(|((raft, d_mm, step_mm), _)| NetKind {
                raft,
                d_mm,
                step_mm,
                more: plates
                    .iter()
                    .filter(|q| (q.raft, q.d_mm, q.step_mm) == (raft, d_mm, step_mm))
                    .map(|q| q.more.len() as u64)
                    .sum(),
            })
            .collect(),
        most_used: most_used(&columns, &lines, &plates, &flights),
        forgives: mistakes.first().cloned(),
        watch: mistakes
            .into_iter()
            .take_while(|w| w.carries.0 < 1.0)
            .collect(),
    };
    Ok(Design {
        format: DESIGN_FORMAT.to_string(),
        version: DESIGN_VERSION,
        chooser: CHOOSER,
        analysis: analysis.to_string(),
        scheme_hash: scheme_hash.clone(),
        rules_hash: rules,
        steel: Steel {
            grade: steel.grade.clone(),
            class: steel.norm_class.clone(),
            diameters_mm: chosen.set.clone(),
            ties: TieSteel {
                grade: chosen.tie.grade.clone(),
                class: chosen.tie.class.clone(),
                d_mm: chosen.tie.d as i64,
                ribbed: chosen.tie.ribbed,
                mpa: round(chosen.tie.rsw, 1),
            },
        },
        summary,
        columns,
        lines,
        plates,
        flights,
        ground,
    })
}

/// How many times each value comes, in the order of the values.
fn kinds_of<T: Ord>(of: impl Iterator<Item = T>) -> Vec<(T, u64)> {
    let mut out: BTreeMap<T, u64> = BTreeMap::new();
    for v in of {
        *out.entry(v).or_default() += 1;
    }
    out.into_iter().collect()
}

fn left(of: Vec<(Mistake, f64)>) -> Left {
    // More than so many times is as good as any number. Never said to be more than it is.
    let down = |v: f64| Real((v.min(10.0) * 100.0 + 1e-6).floor() / 100.0);
    of.into_iter()
        .map(|(m, carries)| (m, down(carries)))
        .collect()
}

fn of_columns(house: &House, c: &Chosen, ids: &[CmbId], bill: &mut Bill) -> Vec<ColumnBars> {
    let judge = house.columns(&c.tie);
    let mut out = Vec::new();
    for ((id, post), h) in house
        .column_ids()
        .into_iter()
        .zip(house.posts())
        .zip(&c.columns)
    {
        let [long, bent] = judge.metres(post, h);
        let mut own = Bill::default();
        own.add(h.cage.d, false, long);
        own.add(c.tie.d as i64, true, bent);
        let f = &h.strength.forces;
        out.push(ColumnBars {
            id: id.clone(),
            bars: Bars {
                n: h.cage.count(),
                d_mm: h.cage.d,
            },
            step_mm: h.step,
            dense_mm: h.dense,
            cover_mm: judge.over as i64,
            used: part(h.strength.used),
            shear: part(h.shear.used),
            acting: Acting {
                at_mm: round(h.strength.at, 0),
                combination: ids[h.strength.combination].clone(),
                kn: round(f.n / 1e3, 1),
                x_knm: round(f.my / 1e6, 1),
                y_knm: round(f.mx / 1e6, 1),
            },
            grown: round(h.grown, 2),
            slender: round(h.slender, 0),
            pct: round(100.0 * h.cage.steel() / (post.sides[0] * post.sides[1]), 2),
            kg: round(own.kg(), 1),
            left: left(judge.mistakes(post, h.cage)),
        });
        bill.join(&own);
    }
    out
}

fn of_lines(house: &House, c: &Chosen, ids: &[CmbId], whole: &mut Bill) -> Vec<LineBars> {
    let judge = house.beams(&c.tie);
    let said = |u: Option<Used>| -> Option<FaceUsed> {
        u.filter(|u| u.m > 0.0).map(|u| FaceUsed {
            used: part(u.strength),
            crack: part(u.crack),
            knm: round(u.m / 1e6, 1),
            at_mm: round(u.at, 0),
            combination: ids[u.combination].clone(),
        })
    };
    let mut out = Vec::new();
    for ((line, t), names) in house.lines(c).iter().zip(&c.lines).zip(house.line_ids()) {
        let ready = line.ready();
        let mut spans = Vec::new();
        let mut more_ties = 0;
        for (i, r) in ready.iter().enumerate() {
            let (over, under) = ([t.top_at(i), t.top_at(i + 1)], t.bottom_of(i));
            let [bottom, at_a, at_b] = judge.faces(line, r, i, t).map(said);
            let hung: Vec<HungTies> = r
                .span
                .hung
                .iter()
                .map(|h| HungTies {
                    id: h.id.clone(),
                    at_mm: round(h.at, 0),
                    kn: round(h.force / 1e3, 1),
                    n: judge.hung(h),
                })
                .collect();
            more_ties += hung.iter().map(|h| h.n).sum::<u32>();
            let bends = judge.warns(line, r, over, under);
            let ties = &t.ties[i];
            spans.push(SpanBars {
                id: names[i].to_string(),
                more: more(&judge, line, under, false),
                bottom,
                top: [at_a, at_b],
                ties: BeamTies {
                    n: Judge::count(r, ties),
                    near_mm: ties.dense,
                    zone_mm: round(ties.zone, 0),
                    between_mm: ties.step,
                    used: part(ties.used),
                },
                hung,
                bends_at: bends.is_finite().then(|| round(bends.min(10.0), 2)),
                left: left(judge.mistakes(line, r, i, t)),
            });
        }
        let own = bill(&judge, line, &ready, t, c.tie.d as i64, more_ties);
        out.push(LineBars {
            along_x: house.along_x(names[0]),
            length_mm: round(line.length(), 0),
            top_d_mm: t.top,
            bottom_d_mm: t.bottom,
            over_mm: line.over as i64,
            under_mm: line.under as i64,
            beside_mm: line.beside.ceil() as i64,
            row_mm: line.row as i64,
            spans,
            supports: t
                .over
                .iter()
                .enumerate()
                .map(|(j, e)| SupportBars {
                    more: more(&judge, line, t.top_at(j), true),
                    reach_mm: round(e.reach, 0),
                })
                .collect(),
            kg: round(own.kg(), 1),
        });
        whole.join(&own);
    }
    out
}

fn at(q: [f64; 2]) -> Xy {
    Xy::new(q[0].round() as i64, q[1].round() as i64)
}

fn of_plates(
    house: &House,
    slabs: &Slabs,
    c: &Chosen,
    ids: &[CmbId],
    whole: &mut Bill,
) -> Vec<PlateBars> {
    let judge = house.plates();
    let rectangle = |m: &More, step: i64| {
        let ([a, b], [u, v]) = (m.along, m.across);
        let (min, max) = match m.along_x {
            true => ([a, u], [b, v]),
            false => ([u, a], [v, b]),
        };
        MoreNet {
            top: m.top,
            along_x: m.along_x,
            min: at(min),
            max: at(max),
            n: m.bars(step),
        }
    };
    let of = |(q, n): (&Plate, &Netted)| -> PlateBars {
        let body = &q.slabs[0].body;
        let (d, step) = (n.net.d, n.net.step);
        let mut own = Bill::default();
        own.add(d, false, judge.metres(q, n.net, &n.more));
        let edges: Vec<EdgeBars> = q
            .plan
            .edges
            .iter()
            .filter(|e| e.well && !e.held)
            .map(|e| {
                let e = &e.line;
                let long = e.to - e.from;
                let (a, b) = match e.along_x {
                    true => ([e.from, e.at], [e.to, e.at]),
                    false => ([e.at, e.from], [e.at, e.to]),
                };
                let round = (long / step as f64).ceil() as u32 + 1;
                let [along, bent] = judge.edge_metres(q, n.net, long);
                own.add(d, false, along + bent);
                EdgeBars {
                    a: at(a),
                    b: at(b),
                    along: Bars { n: 4, d_mm: d },
                    round: Bars { n: round, d_mm: d },
                }
            })
            .collect();
        let punched = judge.punched(q, n.net);
        let nearest = |pile: bool| {
            let all = q.presses.iter().zip(&punched);
            let of = all.filter(|(x, _)| x.from_below == pile);
            let most = of.reduce(|a, b| if b.1 > a.1 { b } else { a })?;
            Some(Punched {
                id: most.0.id.clone(),
                kn: round(most.0.force / 1e3, 1),
                used: part(*most.1),
            })
        };
        let mistakes = judge.mistakes(q, n);
        let used = q.slabs.iter().zip(&n.used).zip(&mistakes);
        let slabs = used.map(|((s, used), l)| {
            // A net nothing pulls still says what is the nearest to it.
            let most = largest(s);
            let one = |face: usize| {
                [0usize, 1].map(|w| {
                    let u = &used[face][w];
                    let take = if u.take > 0.0 { u.take } else { 0.0 };
                    let net = if u.double { n.net.doubled() } else { n.net };
                    let crack = judge.opens(&s.body, net, face, w == 0, u.service);
                    NetUsed {
                        used: part(u.strength),
                        crack: part(crack.unwrap_or(0.0)),
                        knm_m: round(take / 1e3, 1),
                        at: at(u.at),
                        combination: ids[match u.take > 0.0 {
                            true => u.combination,
                            false => most[face][w].by[0],
                        }]
                        .clone(),
                    }
                })
            };
            SlabUsed {
                id: s.id.to_string(),
                bottom: one(BOTTOM),
                top: one(TOP),
                shear: part(judge.sheared(s, n.net)),
                punched: [false, true].into_iter().filter_map(nearest).collect(),
                left: left(l.iter().map(|(m, v)| (*m, *v)).collect()),
            }
        });
        let out = PlateBars {
            raft: q.raft,
            d_mm: d,
            step_mm: step,
            under_mm: round(body.under, 0),
            over_mm: round(body.over(d), 1),
            more: n.more.iter().map(|m| rectangle(m, step)).collect(),
            edges,
            chairs_mm: practice().net.chairs_mm(d) as i64,
            slabs: slabs.collect(),
            kg: round(own.kg(), 0),
        };
        whole.join(&own);
        out
    };
    slabs.plates.iter().zip(&c.nets.plates).map(of).collect()
}

fn of_flights(slabs: &Slabs, c: &Chosen, whole: &mut Bill) -> Vec<FlightBars> {
    let shared = c.nets.plates.iter().zip(&slabs.plates);
    let shared = shared.filter(|(_, q)| !q.raft).map(|(n, _)| n.net).next();
    let all = slabs.flights.iter().zip(&c.nets.flights);
    all.map(|(f, h)| {
        let across = shared.unwrap_or(h.along);
        let mut own = Bill::default();
        own.add(h.along.d, false, f.metres(h.along));
        own.add(across.d, false, f.metres(across) + f.across(across));
        let out = FlightBars {
            id: f.id.clone(),
            flights: f.count,
            d_mm: h.along.d,
            step_mm: h.along.step,
            net: NetOf {
                d_mm: across.d,
                step_mm: across.step,
            },
            cover_mm: f.body.under as i64,
            knm_m: round(f.take.strength[0] / 1e3, 1),
            used: part(h.used),
            crack: part(h.crack),
            left: left(h.left.iter().map(|(m, v)| (*m, *v)).collect()),
            kg: round(own.kg(), 0),
        };
        whole.join(&own);
        out
    })
    .collect()
}

fn of_ground(slabs: &Slabs, c: &Chosen, whole: &mut Bill) -> Option<GroundBars> {
    let (g, n) = (slabs.ground?, c.nets.ground?);
    let mut own = Bill::default();
    own.add(n.d, false, ground_metres(&g, n));
    whole.join(&own);
    Some(GroundBars {
        thickness_mm: g.h as i64,
        net: NetOf {
            d_mm: n.d,
            step_mm: n.step,
        },
        over_mm: practice().net.ground_over_mm as i64,
        area_m2: round(g.area / 1e6, 1),
        kg: round(own.kg(), 0),
    })
}

fn most_used(
    columns: &[ColumnBars],
    lines: &[LineBars],
    plates: &[PlateBars],
    flights: &[FlightBars],
) -> Option<MostUsed> {
    let mut all: Vec<(String, Of, Real)> = Vec::new();
    for c in columns {
        all.push((c.id.to_string(), Of::Strength, c.used));
        all.push((c.id.to_string(), Of::Shear, c.shear));
    }
    for s in lines.iter().flat_map(|l| &l.spans) {
        for f in s.top.iter().chain([&s.bottom]).flatten() {
            all.push((s.id.clone(), Of::Strength, f.used));
            all.push((s.id.clone(), Of::Crack, f.crack));
        }
        all.push((s.id.clone(), Of::Shear, s.ties.used));
    }
    for s in plates.iter().flat_map(|p| &p.slabs) {
        for u in s.bottom.iter().chain(&s.top) {
            all.push((s.id.clone(), Of::Strength, u.used));
            all.push((s.id.clone(), Of::Crack, u.crack));
        }
        all.push((s.id.clone(), Of::Shear, s.shear));
        let punched = s.punched.iter();
        all.extend(punched.map(|x| (s.id.clone(), Of::Punch, x.used)));
    }
    for f in flights {
        all.push((f.id.to_string(), Of::Strength, f.used));
        all.push((f.id.to_string(), Of::Crack, f.crack));
    }
    let mut best: Option<(String, Of, Real)> = None;
    for a in all {
        if best.as_ref().is_none_or(|b| a.2 .0 > b.2 .0) {
            best = Some(a);
        }
    }
    best.map(|(id, of, used)| MostUsed { id, of, used })
}

/// What every mistake leaves of every part, the least first.
fn mistakes(
    columns: &[ColumnBars],
    lines: &[LineBars],
    plates: &[PlateBars],
    flights: &[FlightBars],
) -> Vec<Watch> {
    let of = |id: &str, left: &Left| -> Vec<Watch> {
        let watch = |(m, v): (&Mistake, &Real)| Watch {
            id: id.to_string(),
            mistake: *m,
            carries: *v,
        };
        left.iter().map(watch).collect()
    };
    let spans = lines.iter().flat_map(|l| &l.spans);
    let mut out: Vec<Watch> = columns
        .iter()
        .flat_map(|c| of(c.id.as_str(), &c.left))
        .collect();
    out.extend(spans.flat_map(|s| of(&s.id, &s.left)));
    let slabs = plates.iter().flat_map(|p| &p.slabs);
    out.extend(slabs.flat_map(|s| of(&s.id, &s.left)));
    out.extend(flights.iter().flat_map(|f| of(f.id.as_str(), &f.left)));
    out.sort_by(|a, b| a.carries.0.total_cmp(&b.carries.0));
    out
}
