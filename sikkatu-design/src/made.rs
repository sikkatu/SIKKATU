// SPDX-License-Identifier: AGPL-3.0-or-later
//! The file of a design ([`sikkatu_model::design`], PR 5.2): the bars that were chosen, how
//! they are used, what they weigh.

use std::collections::BTreeMap;

use serde_json::json;
use sikkatu_model::brought::Brought;
use sikkatu_model::canonical::content_hash;
use sikkatu_model::design::*;
use sikkatu_model::rafters::{CastBar, RoofFrame, Set};
use sikkatu_model::rebar::Rebar;
use sikkatu_model::results::Forces;
use sikkatu_model::{CmbId, MaterialKind, PilId, Project, Real, Sha256Hex, Xy};
use sikkatu_norms::country::{CatalogPile, Country};
use sikkatu_norms::NormPackage;

use crate::acts::Acts;
use crate::aside::aside;
use crate::bars::{listed, Alike, Listed, Site};
use crate::beam::{Face, Judge, Line, Used};
use crate::caps::{Basket, Cap, CapHeld};
use crate::house::{Chosen, Ends, House, Refused};
use crate::marks::marks;
use crate::mats::round_edge;
use crate::net::{largest, More, Netted, Plate};
use crate::parapets::Guard;
use crate::piles::{piles, PileHeld};
use crate::plate::{BOTTOM, TOP};
use crate::practice::{kg_m, practice, Shop, TEXT};
use crate::slabs::Slabs;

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
/// and the makers of piles of the country sell. None for a project whose steel the package does
/// not have.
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
        "wires": country.map(|c| {
            let of = |q: &CatalogPile| (q.spec.side_mm, q.spec.prestress_mpa);
            c.piles.iter().map(of).collect::<Vec<_>>()
        }),
    }))
    .ok()
}

/// The bars between the corners of a face.
fn more(judge: &Judge, line: &Line, f: Face, top: bool) -> Option<MoreBars> {
    let [_, second] = judge.rows(line, line.spans[0].b, f, top)?;
    (f.more.n > 0).then_some(MoreBars {
        n: f.more.n,
        d_mm: f.more.d,
        second,
    })
}

/// The bars of a house whose piles need not stand quite where they were drawn.
struct Built {
    /// How much of the room its piles have the frame is reinforced for.
    share: f64,
    /// The forces it is reinforced for.
    acts: Acts,
    chosen: Chosen,
    /// What its caps hold as they are drawn.
    held: Vec<CapHeld>,
}

/// Chooses the bars of the house as it is drawn and as it may be built: its piles aside of their
/// places. Where its beams are too low for that, half as far aside, or not at all.
fn built(drawn: &House, caps: &[Cap], shop: &Shop) -> Result<Built, Refused> {
    let choose = |share: f64, one_way: &[bool]| -> Result<Built, Refused> {
        let acts = aside(drawn.p, drawn.acts, caps, drawn.norms, share, one_way);
        let house = House::new(
            drawn.p,
            (drawn.forces, &acts),
            drawn.cast,
            drawn.norms,
            shop,
        )?;
        let chosen = crate::flanks::chosen(&house)?;
        let held = held_caps(drawn, caps, &chosen, share)?;
        Ok(Built {
            share,
            acts,
            chosen,
            held,
        })
    };
    let mut one_way = vec![false; caps.len()];
    let shares: &[f64] = if caps.is_empty() {
        &[0.0]
    } else {
        &[1.0, 0.5, 0.0]
    };
    let mut found = Err(Refused::NoFrame);
    for share in shares {
        found = choose(*share, &one_way);
        if !matches!(found, Err(Refused::TooWeak(_))) {
            break;
        }
    }
    let mut best = found?;
    // The piles of some caps may not all go to one side: the frame is asked for that too.
    let cover = drawn.norms.details().cover.ground;
    for _ in 0..caps.len() {
        let room = |c: &Cap| best.share * c.room(cover);
        let short = caps.iter().zip(&best.held).map(|(c, h)| h.off < room(c));
        let more = short.zip(&one_way).map(|(short, was)| short || *was);
        let more: Vec<bool> = more.collect();
        if more == one_way {
            break;
        }
        one_way = more;
        match choose(best.share, &one_way) {
            Ok(b) => best = b,
            Err(Refused::TooWeak(_)) => break,
            Err(e) => return Err(e),
        }
    }
    Ok(best)
}

/// What the bars of a house are chosen for: the forces of its analysis, the run `analysis`, and
/// its roof, where that has been worked out.
#[derive(Clone, Copy)]
pub struct Asks<'a> {
    pub forces: &'a Forces,
    pub analysis: &'a str,
    pub scheme_hash: &'a Sha256Hex,
    pub roof: Option<Over<'a>>,
}

/// The roof over a frame: what it does to that, and what of it stands in the concrete.
#[derive(Clone, Copy)]
pub struct Over<'a> {
    pub frame: &'a RoofFrame,
    pub brought: &'a Brought,
}

/// The bars of a house: how many and how thick, and each of them as it is cut and laid.
/// `country` is where they are bought.
///
/// They are the cheapest that are enough. Where not all of these find a place where they are laid,
/// the cheapest houses with other stirrups are looked at, and then those with bars of other
/// thicknesses, one after another: a house that can be built is better than a cheaper one that
/// cannot.
pub fn reinforce(
    p: &Project,
    asks: Asks,
    norms: &dyn NormPackage,
    country: Option<&Country>,
) -> Result<(Design, Rebar), Refused> {
    /// How many other sets of diameters are looked at.
    const SETS: usize = 4;
    let steel = p
        .lib
        .materials
        .iter()
        .find(|m| m.kind == MaterialKind::Rebar);
    let steel = steel.ok_or(Refused::NoSteel)?;
    let shop = Shop::of(country, norms, &steel.norm_class, &steel.grade).ok_or(Refused::NoSteel)?;
    let of = |shop: &Shop| made(p, asks, norms, (country, shop));
    let mut best = of(&shop)?;
    let (mut from, mut tie) = (shop.clone(), best.tie);
    let mut left = shop.clone();
    while best.wrong > 0 {
        left.ties.retain(|t| t.d != tie);
        let Some(next) = (!left.ties.is_empty()).then(|| of(&left).ok()).flatten() else {
            break;
        };
        tie = next.tie;
        if next.wrong < best.wrong {
            (best, from) = (next, left.clone());
        }
    }
    let mut set = best.set.clone();
    for _ in 0..SETS {
        if best.wrong == 0 {
            break;
        }
        from.but.push(set);
        let Ok(next) = of(&from) else {
            break;
        };
        set = next.set.clone();
        if next.wrong < best.wrong {
            best = next;
        }
    }
    // And then the other ways bars end where the floor steps down. As they come they are only good
    // where all of them find their places: else larger parts leave room for the better ways.
    let last = Ends::ALL.len() - 1;
    if best.wrong > 0 && best.steps {
        let ways = |ways: [usize; 2]| Shop {
            ways,
            ..shop.clone()
        };
        if best.ends == Ends::ALL[last] {
            of(&ways([0, last]))?;
        }
        for way in 1..=last {
            let Ok(next) = of(&ways([way, way + 1])) else {
                continue;
            };
            if next.wrong < best.wrong && (way < last || next.wrong == 0) {
                best = next;
            }
            if best.wrong == 0 {
                break;
            }
        }
    }
    Ok((best.design, best.rebar))
}

/// A house with its bars.
struct Made {
    design: Design,
    rebar: Rebar,
    /// How many of them go through each other or lie too near to each other.
    wrong: usize,
    /// How thick their stirrups are, and the set of their diameters.
    tie: f64,
    set: Vec<i64>,
    /// Whether its floor steps down somewhere, and how bars end there.
    steps: bool,
    ends: Ends,
}

/// The cheapest house of what the shops have.
fn made(
    p: &Project,
    asks: Asks,
    norms: &dyn NormPackage,
    (country, shop): (Option<&Country>, &Shop),
) -> Result<Made, Refused> {
    let forces = asks.forces;
    let brought = asks.roof.map(|r| r.brought);
    let acts = Acts::new(p, forces, norms, brought).ok_or(Refused::Stale)?;
    let sets = asks.roof.iter().flat_map(|r| &r.frame.sets);
    let cast: Vec<CastBar> = sets.flat_map(Set::in_concrete).collect();
    let steel = p
        .lib
        .materials
        .iter()
        .find(|m| m.kind == MaterialKind::Rebar);
    let steel = steel.ok_or(Refused::NoSteel)?;
    let drawn = House::new(p, (forces, &acts), &cast, norms, shop)?;
    let caps = drawn.caps()?;
    let Built {
        acts: strayed,
        chosen,
        held,
        ..
    } = built(&drawn, &caps, shop)?;
    let house = House::new(p, (forces, &strayed), &cast, norms, shop)?;
    let rules = rules_hash(p, norms, country).ok_or(Refused::NoSteel)?;
    let of = |r: &Brought| {
        let brought = content_hash(r).map_err(|_| Refused::Stale)?;
        let frame = r.roof.clone();
        Ok(RoofOf { frame, brought })
    };
    let roof = brought.map(of).transpose()?;
    let ids = &acts.ends.ids;
    let mut columns = of_columns(&house, &chosen, ids);
    let mut lines = of_lines(&house, &chosen, ids);
    let slabs = house.slabs(&chosen.tie)?;
    let flanks = crate::flanks::held(&house, &chosen)?;
    let landings = crate::posts::held(&house, &chosen, &slabs)?;
    let guards = crate::parapets::held(&house, &chosen, &slabs);
    let mut plates = of_plates(&house, &slabs, &chosen, ids);
    let mut flights = of_flights(&slabs, &chosen);
    for l in &landings {
        if let Some(f) = flights.iter_mut().find(|f| f.id == l.stair.id) {
            f.posts = Some(l.told());
        }
    }
    let mut ground = of_ground(&slabs, &chosen);
    let site = Site {
        house: &house,
        chosen: &chosen,
        slabs: &slabs,
        caps: &caps,
        held: &held,
        flanks: &flanks,
        landings: &landings,
        guards: &guards,
        marks: lines
            .iter()
            .map(|l| (l.spans[0].id.starts_with("ftg"), l.mark))
            .collect(),
    };
    let laid = site.laid();
    let mut caps = of_caps(&drawn, &caps, &held);
    let mut parapets = of_parapets(&house, &laid.guards);
    let mut told = Marked {
        columns: &mut columns,
        lines: &mut lines,
        flights: &mut flights,
        caps: &mut caps,
        parapets: &mut parapets,
    };
    let list = listed(&laid.yard, &shop.stock, &told.alike());
    told.by_bars(&list);
    let piles = of_piles(p, forces, &acts, (&house, country));
    // What each part weighs, by the bars that are cut for it.
    let weighs = |ids: &[&str]| -> f64 { ids.iter().filter_map(|i| list.kg.get(*i)).sum() };
    columns
        .iter_mut()
        .for_each(|c| c.kg = round(weighs(&[c.id.as_str()]), 1));
    for l in &mut lines {
        let ids: Vec<&str> = l.spans.iter().map(|s| s.id.as_str()).collect();
        l.kg = round(weighs(&ids), 1);
    }
    for q in &mut plates {
        let ids: Vec<&str> = q.slabs.iter().map(|s| s.id.as_str()).collect();
        q.kg = round(weighs(&ids), 0);
    }
    flights
        .iter_mut()
        .for_each(|f| f.kg = round(weighs(&[f.id.as_str()]), 0));
    if let Some((g, level)) = ground.as_mut().zip(house.lowest()) {
        g.kg = round(weighs(&[level.id.as_str()]), 0);
    }
    caps.iter_mut()
        .for_each(|c| c.kg = round(weighs(&[c.id.as_str()]), 1));
    parapets
        .iter_mut()
        .for_each(|w| w.kg = round(weighs(&[w.id.as_str()]), 1));
    let slabs_kg: f64 = plates.iter().map(|q| q.kg.0).sum::<f64>()
        + flights.iter().map(|f| f.kg.0).sum::<f64>()
        + parapets.iter().map(|w| w.kg.0).sum::<f64>()
        + ground.iter().map(|g| g.kg.0).sum::<f64>();
    let by_diameter = list.metres.iter().map(|((ties, d), m)| SteelSum {
        d_mm: *d,
        ties: *ties,
        m: round(*m, 0),
        kg: round(kg_m(*d as f64) * m, 0),
    });
    let by_diameter: Vec<SteelSum> = by_diameter.collect();
    let mistakes = mistakes(&columns, &lines, &plates, (&flights, &caps));
    let hours = list.metres.iter();
    let hours = hours.map(|((bent, d), m)| Shop::hours(*d as f64, *m, *bent));
    let summary = DesignSummary {
        kg: round(list.kg.values().sum(), 0),
        columns_kg: round(columns.iter().map(|c| c.kg.0).sum(), 0),
        beams_kg: round(lines.iter().map(|l| l.kg.0).sum(), 0),
        slabs_kg: round(slabs_kg, 0),
        caps_kg: round(caps.iter().map(|c| c.kg.0).sum(), 0),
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
        caps: cap_kinds(p, &caps),
        piles_off_mm: caps.iter().map(|c| c.off_mm).min(),
        most_used: most_used(&columns, &lines, &plates, (&flights, &caps, &piles)),
        forgives: mistakes.first().cloned(),
        watch: mistakes
            .into_iter()
            .take_while(|w| w.carries.0 < 1.0)
            .collect(),
    };
    let design = Design {
        format: DESIGN_FORMAT.to_string(),
        version: DESIGN_VERSION,
        chooser: CHOOSER,
        analysis: asks.analysis.to_string(),
        scheme_hash: asks.scheme_hash.clone(),
        rules_hash: rules,
        roof,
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
        parapets,
        ground,
        caps,
        piles,
    };
    let hash = content_hash(&design).map_err(|_| Refused::Stale)?;
    Ok(Made {
        design,
        rebar: list.file(hash),
        wrong: laid.wrong,
        tie: chosen.tie.d,
        set: chosen.set.clone(),
        steps: house.steps(),
        ends: chosen.ends,
    })
}

/// The parts of a house that have marks.
struct Marked<'m> {
    columns: &'m mut [ColumnBars],
    lines: &'m mut [LineBars],
    flights: &'m mut [FlightBars],
    caps: &'m mut [CapBars],
    parapets: &'m mut [ParapetBars],
}

impl Marked<'_> {
    /// Each sort of them by itself: the parts of concrete each is of, and its mark.
    fn all(&mut self) -> Vec<Vec<(Vec<String>, &mut u32)>> {
        let lines = self.lines.iter_mut().map(|l| {
            let ids: Vec<String> = l.spans.iter().map(|s| s.id.clone()).collect();
            (ids, &mut l.mark)
        });
        let (grade, beams) = lines.partition(|l| l.0[0].starts_with("ftg"));
        let columns = self.columns.iter_mut();
        let caps = self.caps.iter_mut();
        let flights = self.flights.iter_mut();
        let parapets = self.parapets.iter_mut();
        vec![
            columns
                .map(|c| (vec![c.id.to_string()], &mut c.mark))
                .collect(),
            grade,
            beams,
            flights
                .map(|f| (vec![f.id.to_string()], &mut f.mark))
                .collect(),
            caps.map(|c| (vec![c.id.to_string()], &mut c.mark))
                .collect(),
            parapets
                .map(|w| (vec![w.id.to_string()], &mut w.mark))
                .collect(),
        ]
    }

    /// The parts of concrete that are built alike before their bars are laid: those with one mark
    /// are to have the same bars.
    fn alike(&mut self) -> Alike {
        let mut out = Alike::new();
        let mut known: BTreeMap<(usize, u32, usize), u64> = BTreeMap::new();
        for (sort, of) in self.all().into_iter().enumerate() {
            for (ids, mark) in of {
                for (i, id) in ids.into_iter().enumerate() {
                    let next = known.len() as u64;
                    out.insert(id, *known.entry((sort, *mark, i)).or_insert(next));
                }
            }
        }
        out
    }

    /// The marks by the bars as they are laid (PR 5.8): where something in the way of one part has
    /// it tied of other bars than the next one, that is another mark.
    fn by_bars(&mut self, list: &Listed) {
        let bars = list.of_parts();
        for of in self.all() {
            let tied = of.iter().map(|(ids, mark)| {
                let bars: Vec<_> = ids.iter().map(|i| bars.get(i.as_str())).collect();
                (**mark, bars)
            });
            let found = marks(tied);
            for ((_, mark), found) in of.into_iter().zip(found) {
                *mark = found;
            }
        }
    }
}

/// The parapets, those that are alike with one mark: as long, and with the same ones at their ends.
fn of_parapets(house: &House, all: &[Guard]) -> Vec<ParapetBars> {
    let judge = house.plates();
    let mut out: Vec<ParapetBars> = all.iter().map(|g| g.told(&judge)).collect();
    let marks = marks(all.iter().zip(&out).map(|(g, w)| {
        let long = (g.ends[1] - g.ends[0]).round() as i64;
        (
            long,
            g.corners(),
            w.high_mm,
            w.thickness_mm,
            w.net,
            w.into_mm,
        )
    }));
    for (w, mark) in out.iter_mut().zip(marks) {
        w.mark = mark;
    }
    out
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

fn of_columns(house: &House, c: &Chosen, ids: &[CmbId]) -> Vec<ColumnBars> {
    let judge = house.columns(&c.tie);
    let mut out = Vec::new();
    let marks = marks(house.posts().zip(&c.columns).map(|(p, h)| {
        let high = p.run.free.iter().map(|f| [f[0] as i64, f[1] as i64]);
        let high: Vec<[i64; 2]> = high.collect();
        (p.sides, p.length, high, p.concrete, h.cage, h.step, h.dense)
    }));
    for (((id, post), h), mark) in house
        .column_ids()
        .into_iter()
        .zip(house.posts())
        .zip(&c.columns)
        .zip(marks)
    {
        let f = &h.strength.forces;
        out.push(ColumnBars {
            id: id.clone(),
            mark,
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
                combination: ids.get(h.strength.combination).cloned(),
                kn: round(f.n / 1e3, 1),
                x_knm: round(f.my / 1e6, 1),
                y_knm: round(f.mx / 1e6, 1),
            },
            grown: round(h.grown, 2),
            slender: round(h.slender, 0),
            pct: round(100.0 * h.cage.steel() / (post.sides[0] * post.sides[1]), 2),
            kg: Real(0.0),
            left: left(judge.mistakes(post, h.cage)),
        });
    }
    out
}

fn of_lines(house: &House, c: &Chosen, ids: &[CmbId]) -> Vec<LineBars> {
    let judge = house.beams(&c.tie);
    let said = |u: Option<Used>| -> Option<FaceUsed> {
        u.filter(|u| u.m > 0.0).map(|u| FaceUsed {
            used: part(u.strength),
            crack: part(u.crack),
            knm: round(u.m / 1e6, 1),
            at_mm: round(u.at, 0),
            combination: ids.get(u.combination).cloned(),
        })
    };
    let mut out = Vec::new();
    for ((line, t), names) in house.lines(c).iter().zip(&c.lines).zip(house.line_ids()) {
        let ready = line.ready();
        let mut spans = Vec::new();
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
        out.push(LineBars {
            mark: 0,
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
            kg: Real(0.0),
        });
    }
    let behind: Vec<[bool; 2]> = (0..out.len()).map(|l| house.behind(l)).collect();
    mark_lines(&mut out, &house.lines(c), house.line_ids(), &behind);
    out
}

/// The marks of the lines: the grade beams have numbers of their own.
fn mark_lines(out: &mut [LineBars], lines: &[Line], ids: Vec<Vec<&str>>, behind: &[[bool; 2]]) {
    let grade: Vec<bool> = ids.iter().map(|l| l[0].starts_with("ftg")).collect();
    for own in [false, true] {
        let mine: Vec<usize> = (0..out.len()).filter(|i| grade[*i] == own).collect();
        let built = |i: &usize| {
            let (b, l) = (&out[*i], &lines[*i]);
            let spans = b.spans.iter().zip(&l.spans).map(|(s, q)| {
                let ties = (s.ties.n, s.ties.near_mm, s.ties.between_mm, s.ties.zone_mm);
                let hung: Vec<_> = s.hung.iter().map(|h| (h.at_mm, h.n)).collect();
                (q.b, q.h, q.length, q.concrete, s.more, ties, hung)
            });
            let supports = l.supports.iter().map(|s| s.width);
            (
                spans.collect::<Vec<_>>(),
                supports.collect::<Vec<_>>(),
                b.supports.clone(),
                [b.top_d_mm, b.bottom_d_mm],
                [b.over_mm, b.under_mm, b.beside_mm, b.row_mm],
                behind[*i],
            )
        };
        for (i, mark) in mine.iter().zip(marks(mine.iter().map(built))) {
            out[*i].mark = mark;
        }
    }
}

fn at(q: [f64; 2]) -> Xy {
    Xy::new(q[0].round() as i64, q[1].round() as i64)
}

fn of_plates(house: &House, slabs: &Slabs, c: &Chosen, ids: &[CmbId]) -> Vec<PlateBars> {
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
        let edges: Vec<EdgeBars> = q
            .plan
            .edges
            .iter()
            .filter(|e| e.well && !e.held)
            .map(|e| {
                let e = &e.line;
                let (a, b) = match e.along_x {
                    true => ([e.from, e.at], [e.to, e.at]),
                    false => ([e.at, e.from], [e.at, e.to]),
                };
                let round = round_edge(e, step as f64).len() as u32;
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
        PlateBars {
            raft: q.raft,
            mark: 0,
            d_mm: d,
            step_mm: step,
            under_mm: round(body.under, 0),
            over_mm: round(body.over(d), 1),
            more: n.more.iter().map(|m| rectangle(m, step)).collect(),
            edges,
            chairs_mm: practice().net.chairs_mm(d) as i64,
            slabs: slabs.collect(),
            kg: Real(0.0),
        }
    };
    let mut out: Vec<PlateBars> = slabs.plates.iter().zip(&c.nets.plates).map(of).collect();
    // No two floors are alike.
    let mut marks = [0u32; 2];
    for q in &mut out {
        let last = &mut marks[usize::from(q.raft)];
        *last += 1;
        q.mark = *last;
    }
    out
}

fn of_flights(slabs: &Slabs, c: &Chosen) -> Vec<FlightBars> {
    let shared = c.nets.plates.iter().zip(&slabs.plates);
    let shared = shared.filter(|(_, q)| !q.raft).map(|(n, _)| n.net).next();
    let all = slabs.flights.iter().zip(&c.nets.flights);
    let marks = marks(
        all.clone()
            .map(|(f, h)| (f.span, f.wide, f.long, f.count, h.along)),
    );
    all.zip(marks)
        .map(|((f, h), mark)| {
            let across = shared.unwrap_or(h.along);
            FlightBars {
                id: f.id.clone(),
                mark,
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
                posts: None,
                kg: Real(0.0),
            }
        })
        .collect()
}

fn of_ground(slabs: &Slabs, c: &Chosen) -> Option<GroundBars> {
    let (g, n) = (slabs.ground?, c.nets.ground?);
    Some(GroundBars {
        thickness_mm: g.h as i64,
        net: NetOf {
            d_mm: n.d,
            step_mm: n.step,
        },
        over_mm: practice().net.ground_over_mm as i64,
        area_m2: round(g.area / 1e6, 1),
        kg: Real(0.0),
    })
}

/// What the caps hold with their baskets: of the house as it is drawn, `share` of the room its
/// piles have counted in the bars of its frame.
fn held_caps(house: &House, caps: &[Cap], c: &Chosen, share: f64) -> Result<Vec<CapHeld>, Refused> {
    if caps.is_empty() {
        return Ok(Vec::new());
    }
    let judge = house.plates();
    let mut of = [c.set.clone(), c.nets.diameters()].concat();
    of.sort_unstable();
    of.dedup();
    let baskets = judge
        .baskets(caps, &of, &c.tie, share)
        .map_err(Refused::TooWeak)?;
    let props = house.props(c);
    let of = |(cap, b): (&Cap, &Basket)| {
        let [design, made] = &props[cap.post];
        let bars = c.columns[cap.post].cage.d;
        let held = judge.cap_held(cap, *b, ([design, made], bars), share);
        held.ok_or(Refused::NoSteel)
    };
    caps.iter().zip(&baskets).map(of).collect()
}

/// The caps with their baskets and what they hold.
fn of_caps(house: &House, caps: &[Cap], held: &[CapHeld]) -> Vec<CapBars> {
    let judge = house.plates();
    let baskets = || held.iter().map(|h| h.basket);
    let marks = marks(caps.iter().zip(baskets()).map(|(c, b)| (c.kind(), b)));
    let mut out = Vec::new();
    for ((cap, held), mark) in caps.iter().zip(held).zip(marks) {
        let b = held.basket;
        let lower_x = cap.along() == 0;
        let [along, across] = b.n;
        out.push(CapBars {
            id: cap.id.clone(),
            mark,
            piles: cap.piles.len() as u64,
            d_mm: b.d,
            n: if lower_x {
                [along, across]
            } else {
                [across, along]
            },
            lower_x,
            up_mm: judge.legs_up(cap) as i64,
            rings: b.rings,
            cover_mm: house.norms.details().cover.ground as i64,
            used: part(held.used),
            crack: part(held.crack),
            shear: part(held.shear),
            punch: part(held.punch[0].max(held.punch[1])),
            foot: part(held.foot),
            off_mm: held.off as i64,
            left: left(held.left.iter().map(|(m, v)| (*m, *v)).collect()),
            kg: Real(0.0),
        });
    }
    out
}

/// The piles as they stand in the ground.
fn of_piles(
    p: &Project,
    forces: &Forces,
    acts: &Acts,
    by: (&House, Option<&Country>),
) -> Vec<PileStands> {
    let (house, country) = by;
    let held = piles(p, forces, &acts.ends, house.norms, &house.rebar, country);
    let made = |id: &PilId| {
        let q = p.structure.piles.iter().find(|q| &q.id == id);
        q.map(|q| (&q.section, &q.material, q.length_mm))
    };
    let marks = marks(held.iter().map(|(id, _)| made(id)));
    let of = |((id, h), mark): (&(&PilId, PileHeld), u32)| {
        let [x, y] = h.head.h;
        PileStands {
            id: (*id).clone(),
            mark,
            // A pile no concrete is enough for has no number to say.
            used: part(h.used.min(99.0)),
            kn: round(h.head.n / 1e3, 1),
            level_kn: round((x * x + y * y).sqrt() / 1e3, 1),
            knm: round(h.moment / 1e6, 1),
            at_mm: round(h.at, 0),
            combination: acts.ends.ids[h.combination].clone(),
            wires_mpa: round(h.squeezed, 1),
        }
    };
    held.iter().zip(marks).map(of).collect()
}

/// Caps with the same bars.
fn cap_kinds(p: &Project, caps: &[CapBars]) -> Vec<CapKind> {
    let mut out: Vec<CapKind> = Vec::new();
    for c in caps {
        if let Some(k) = out.iter_mut().find(|k| k.mark == c.mark) {
            k.caps += 1;
            continue;
        }
        let of = p.structure.footings.iter().find(|f| f.id == c.id);
        let points = of.and_then(|f| f.contour.as_deref()).unwrap_or(&[]);
        let span = |k: usize| {
            let on = || points.iter().map(|q| [q.0 .0, q.1 .0][k]);
            on().max().unwrap_or(0) - on().min().unwrap_or(0)
        };
        let (x, y) = (span(0), span(1));
        let high = of.and_then(|f| f.thickness_mm).map_or(0, |t| t.0);
        out.push(CapKind {
            mark: c.mark,
            caps: 1,
            piles: c.piles,
            size_mm: if c.lower_x {
                [x, y, high]
            } else {
                [y, x, high]
            },
            d_mm: c.d_mm,
            n: if c.lower_x { c.n } else { [c.n[1], c.n[0]] },
            rings: c.rings,
        });
    }
    out
}

fn most_used(
    columns: &[ColumnBars],
    lines: &[LineBars],
    plates: &[PlateBars],
    (flights, caps, piles): (&[FlightBars], &[CapBars], &[PileStands]),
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
    for c in caps {
        let of = [
            (Of::Strength, c.used),
            (Of::Crack, c.crack),
            (Of::Shear, c.shear),
            (Of::Punch, c.punch),
        ];
        all.extend(of.map(|(of, used)| (c.id.to_string(), of, used)));
    }
    let stands = piles.iter();
    all.extend(stands.map(|q| (q.id.to_string(), Of::Strength, q.used)));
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
    (flights, caps): (&[FlightBars], &[CapBars]),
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
    out.extend(caps.iter().flat_map(|c| of(c.id.as_str(), &c.left)));
    out.sort_by(|a, b| a.carries.0.total_cmp(&b.carries.0));
    out
}
