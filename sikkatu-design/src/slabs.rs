// SPDX-License-Identifier: AGPL-3.0-or-later
//! All the slabs of a house together (PR 5.2): its floors, flat roofs and rafts
//! ([`crate::floor`]), the flights of its stairs and the floor on the ground.
//!
//! One net is chosen for all of the house over the ground, and one for the raft, where there
//! is one: a house is easier to build of bars of one kind than cheap of five.
//!
//! A flight is a plate too, bent at its landings, from one support to the other: the two nets
//! of the floors go through it as well, and where they are not enough one more bar goes between
//! every two along its bottom.
//!
//! The floor on the ground carries nothing but itself: a joint parts it from the frame, so that
//! it does not hang on the grade beams when the fill under it settles. It has one net, so that
//! no crack in it opens wide.

use std::collections::BTreeMap;

use sikkatu_model::catalog::{flights, STAIR_WAIST_MM};
use sikkatu_model::design::Mistake;
use sikkatu_model::results::Forces;
use sikkatu_model::units::poly;
use sikkatu_model::{FootingKind, Project, RoomKind, StairStart, StrId};
use sikkatu_norms::weights::weights;
use sikkatu_norms::NormPackage;

use crate::acts::Acts;
use crate::floor::plates;
use crate::house::Refused;
use crate::net::{Body, Judge, Net, Netted, Over, Plate};
use crate::plate::{Able, Take, BOTTOM};
use crate::practice::practice;

/// A flight of a stair with the landing it goes on in, a metre of its width.
#[derive(Clone, Debug)]
pub struct Flight<'a> {
    pub id: &'a StrId,
    pub body: Body<'a>,
    /// Between the middles of its supports, along the plan, and its width, mm.
    pub span: f64,
    pub wide: f64,
    /// How many times longer it is than its plan.
    pub long: f64,
    /// How many there are alike.
    pub count: u32,
    pub take: Take,
}

/// The bars of a flight.
#[derive(Clone, Debug, PartialEq)]
pub struct FlightHeld {
    /// Along its bottom; along its top and across it those of the floors.
    pub along: Net,
    pub used: f64,
    pub crack: f64,
    pub left: BTreeMap<Mistake, f64>,
}

/// The floor on the ground.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ground {
    pub area: f64,
    pub h: f64,
}

/// All the slabs of a house.
#[derive(Clone, Debug)]
pub struct Slabs<'a> {
    pub plates: Vec<Plate<'a>>,
    pub flights: Vec<Flight<'a>>,
    pub ground: Option<Ground>,
}

/// The nets of a house.
#[derive(Clone, Debug, PartialEq)]
pub struct Nets {
    /// By the plates of [`Slabs`].
    pub plates: Vec<Netted>,
    pub flights: Vec<FlightHeld>,
    pub ground: Option<Net>,
    /// What all of them cost, in kilograms of steel, without what their diameters do.
    pub price: f64,
}

impl Nets {
    /// The diameters of the bars, the thinner first.
    pub fn diameters(&self) -> Vec<i64> {
        let mut all: Vec<i64> = self.plates.iter().map(|n| n.net.d).collect();
        all.extend(self.flights.iter().map(|f| f.along.d));
        all.extend(self.ground.map(|n| n.d));
        all.sort_unstable();
        all.dedup();
        all
    }
}

impl<'a> Slabs<'a> {
    /// The slabs of a house whose beams have stirrups `tie` thick, and the bars of those along X
    /// `over` under their top.
    pub fn new(
        p: &'a Project,
        forces: &'a Forces,
        acts: &Acts,
        norms: &dyn NormPackage,
        tie: f64,
        over: f64,
    ) -> Result<Slabs<'a>, Refused> {
        let plates = plates(p, forces, acts, norms, tie, over)?;
        let raft = plates.iter().any(|q| q.raft);
        Ok(Slabs {
            flights: of_stairs(p, norms, &plates),
            ground: if raft { None } else { ground(p) },
            plates,
        })
    }

    pub fn is_empty(&self) -> bool {
        self.plates.is_empty() && self.flights.is_empty() && self.ground.is_none()
    }

    /// Whether the house has a raft, and whether it has any other slab.
    fn has(&self) -> [bool; 2] {
        let raft = self.plates.iter().any(|q| q.raft);
        let other = self.plates.iter().any(|q| !q.raft);
        [
            raft,
            other || !self.flights.is_empty() || self.ground.is_some(),
        ]
    }

    /// The least the nets of the raft, or of all the rest, may cost: with no bar more.
    fn least(&self, judge: &Judge, net: Net, raft: bool) -> f64 {
        let of = self.plates.iter().filter(|q| q.raft == raft);
        let plates: f64 = of.map(|q| judge.price(q, net, &[])).sum();
        match raft {
            true => plates,
            false => plates + self.ground_price(judge, net),
        }
    }

    fn ground_net(&self, net: Net) -> Option<Net> {
        let g = self.ground?;
        let own = &practice().net;
        let steps = [300, 250, 200, 150, 100];
        let least = own.ground_pct / 100.0 * 1000.0 * g.h;
        let of = steps.into_iter().map(|step| Net { step, ..net });
        of.filter(|n| n.steel() >= least).max_by_key(|n| n.step)
    }

    fn ground_price(&self, judge: &Judge, net: Net) -> f64 {
        match (self.ground, self.ground_net(net)) {
            (Some(g), Some(n)) => judge.shop.bars(n.d as f64, ground_metres(&g, n)),
            _ => 0.0,
        }
    }

    /// The nets of the raft, or of all the rest, of bars of one kind; none where they are not
    /// enough.
    fn of(&self, judge: &Judge, net: Net, raft: bool) -> Option<Nets> {
        let mut plates = Vec::new();
        for q in self.plates.iter().filter(|q| q.raft == raft) {
            plates.push(judge.forgiving(q, net)?);
        }
        let mut price: f64 = plates.iter().map(|n| n.price).sum();
        if raft {
            return Some(Nets {
                plates,
                flights: Vec::new(),
                ground: None,
                price,
            });
        }
        let mut held = Vec::new();
        for f in &self.flights {
            let h = f.held(judge, net)?;
            price += judge.shop.bars(h.along.d as f64, f.metres(h.along))
                + judge.shop.bars(net.d as f64, f.metres(net) + f.across(net));
            held.push(h);
        }
        Some(Nets {
            plates,
            flights: held,
            ground: self.ground_net(net),
            price: price + self.ground_price(judge, net),
        })
    }

    /// The nets worth looking at: of the raft and of the rest, the cheapest of every diameter.
    pub fn table(&self, judge: &Judge) -> Table {
        let own = &practice().net;
        let kinds = &judge.shop.kinds;
        // Two diameters may make this much difference in the end, and no more.
        let odds = 2.0 * (kinds.diameter + kinds.alike);
        let has = self.has();
        let of = |raft: bool| -> Vec<Nets> {
            if !has[usize::from(!raft)] {
                return Vec::new();
            }
            let mut all: Vec<(f64, Net)> = Vec::new();
            for d in &judge.shop.nets {
                for step in &own.steps_mm {
                    let net = Net { d: *d, step: *step };
                    all.push((self.least(judge, net, raft), net));
                }
            }
            all.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut out: BTreeMap<i64, Nets> = BTreeMap::new();
            let mut best = f64::INFINITY;
            for (least, net) in all {
                let had = out.get(&net.d).map_or(f64::INFINITY, |n| n.price);
                if least >= had.min(best + odds) {
                    continue;
                }
                if let Some(n) = self.of(judge, net, raft) {
                    best = best.min(n.price);
                    if n.price < had {
                        out.insert(net.d, n);
                    }
                }
            }
            out.into_values().collect()
        };
        Table {
            raft: of(true),
            rest: of(false),
            has,
        }
    }

    /// The slabs and the flights no net is enough for, each looked at by itself.
    pub fn weak(&self, judge: &Judge) -> Vec<String> {
        let steps = &practice().net.steps_mm;
        let of = |d: &i64| {
            let d = *d;
            steps.iter().map(move |step| Net { d, step: *step })
        };
        let nets: Vec<Net> = judge.shop.nets.iter().flat_map(of).collect();
        let mut out = Vec::new();
        for q in &self.plates {
            for s in &q.slabs {
                let alone = Plate {
                    slabs: vec![s.clone()],
                    ..q.clone()
                };
                let once = alone.once();
                if !nets
                    .iter()
                    .any(|n| judge.netted(&alone, *n, &once).is_some())
                {
                    out.push(s.id.to_string());
                }
            }
        }
        let weak = |f: &&Flight| !nets.iter().any(|n| f.held(judge, *n).is_some());
        out.extend(self.flights.iter().filter(weak).map(|f| f.id.to_string()));
        out
    }
}

/// The nets of a house by their diameters.
#[derive(Clone, Debug)]
pub struct Table {
    raft: Vec<Nets>,
    rest: Vec<Nets>,
    has: [bool; 2],
}

impl Table {
    /// The cheapest nets beside bars of the diameters of `set`, in the order of the plates of
    /// `slabs`, with what they and their diameters cost; none where no net is enough.
    pub fn beside(&self, slabs: &Slabs, judge: &Judge, set: &[i64]) -> Option<(Nets, f64)> {
        let kinds = &judge.shop.kinds;
        let apart = practice().main.apart_mm;
        let none = || {
            vec![Nets {
                plates: Vec::new(),
                flights: Vec::new(),
                ground: None,
                price: 0.0,
            }]
        };
        let of = |all: &Vec<Nets>, has: bool| if has { all.clone() } else { none() };
        let mut best: Option<(f64, Nets)> = None;
        for a in of(&self.raft, self.has[0]) {
            for b in of(&self.rest, self.has[1]) {
                let mut more: Vec<i64> = [a.diameters(), b.diameters()].concat();
                more.sort_unstable();
                more.dedup();
                more.retain(|d| !set.contains(d));
                let alike = |d: &i64| {
                    set.iter()
                        .chain(&more)
                        .any(|o| o != d && (o - d).abs() < apart)
                };
                let price = a.price
                    + b.price
                    + kinds.diameter * more.len() as f64
                    + kinds.alike * more.iter().filter(|d| alike(d)).count() as f64;
                if best.as_ref().is_some_and(|b| b.0 <= price) {
                    continue;
                }
                // Back in the order of the plates.
                let (mut raft, mut rest) = (a.plates.iter(), b.plates.iter());
                let plates = slabs.plates.iter().filter_map(|q| match q.raft {
                    true => raft.next().cloned(),
                    false => rest.next().cloned(),
                });
                best = Some((
                    price,
                    Nets {
                        plates: plates.collect(),
                        flights: b.flights.clone(),
                        ground: b.ground,
                        price: a.price + b.price,
                    },
                ));
            }
        }
        best.map(|(price, nets)| (nets, price))
    }
}

/// The metres of the net of a floor on the ground.
pub fn ground_metres(g: &Ground, n: Net) -> f64 {
    // A lap of two meshes on every bar.
    let laps = 1.05;
    2.0 * g.area / n.step as f64 * laps / 1000.0
}

/// The floor on the ground of a house without a raft: the rooms of its lowest storey.
fn ground(p: &Project) -> Option<Ground> {
    let low = p.levels.iter().min_by_key(|l| l.elevation_mm.0)?;
    let raft = p
        .structure
        .footings
        .iter()
        .any(|f| f.kind == FootingKind::Raft);
    let rooms = p.arch.spaces.iter().filter(|s| s.level == low.id);
    let area: f64 = rooms.map(|s| poly(&s.contour).area() as f64).sum();
    (!raft && area > 0.0 && !p.structure.footings.is_empty()).then_some(Ground {
        area,
        h: practice().net.ground_mm,
    })
}

/// The flights of the stairs of a house with what they must take.
fn of_stairs<'a>(p: &'a Project, norms: &dyn NormPackage, plates: &[Plate<'a>]) -> Vec<Flight<'a>> {
    let frame = &practice().spacer_mm;
    let concrete = plates
        .iter()
        .find(|q| !q.raft)
        .map(|q| q.slabs[0].body.concrete);
    let of = |s: &'a sikkatu_model::Stair| -> Option<Flight<'a>> {
        let level = |id| {
            p.levels
                .iter()
                .find(|l| &l.id == id)
                .map(|l| l.elevation_mm.0)
        };
        let rise = level(&s.to)? - level(&s.from)?;
        let each = flights(s.kind, s.risers, rise);
        let along_x = matches!(s.start_or_default(), StairStart::XMin | StairStart::XMax);
        let (w, d) = (
            (s.rect.max.0 .0 - s.rect.min.0 .0) as f64,
            (s.rect.max.1 .0 - s.rect.min.1 .0) as f64,
        );
        let run = if along_x { w } else { d };
        let (step, tread) = (
            rise as f64 / f64::from(s.risers.max(1)),
            s.tread_mm.0 as f64,
        );
        let long = (step * step + tread * tread).sqrt() / tread;
        let waist = STAIR_WAIST_MM as f64;
        // By the square metre of the plan, kPa: the waist straight down and the steps on it,
        // the finish, and those who walk there.
        let material = p.lib.materials.iter().find(|m| {
            m.kind == sikkatu_model::MaterialKind::Concrete
                && Some(m.norm_class.as_str()) == concrete
        });
        let density = material.map_or(2500.0, |m| m.density_kg_m3.0);
        let g = sikkatu_norms::weights::G;
        let own = density * g * 1e-6 * (waist + step / 2.0) + weights().stair.kpa();
        let people = norms.floor_load(RoomKind::Stair).map_or(0.0, |q| q.q_kpa);
        let cases = norms.load_cases();
        let (fixed, moving) = (&cases[1], &cases[3]);
        // Its ends lie on supports about as wide as a beam.
        let span = run + 2.0 * practice().net.bearing_mm;
        let m = |kpa: f64| kpa * 1e-3 * span * span / 8.0;
        let take = Take {
            strength: [
                m(own * fixed.gamma_f + people * moving.gamma_f),
                m(own * fixed.gamma_f + people * moving.gamma_f * moving.long_share),
            ],
            by: [0; 2],
            service: [m(own + people * moving.long_share), m(own + people)],
            plain: m(own + people),
        };
        Some(Flight {
            id: &s.id,
            body: Body {
                h: waist / long,
                concrete: concrete?,
                under: frame.frame,
                over: Over::Concrete(frame.frame),
                least_pct: 0.0,
            },
            span,
            wide: s.width_mm.0 as f64,
            long,
            count: each.len() as u32,
            take,
        })
    };
    p.arch.stairs.iter().filter_map(of).collect()
}

impl Flight<'_> {
    /// The bars along it: those of the floors, one more between every two, or thicker ones.
    fn held(&self, judge: &Judge, net: Net) -> Option<FlightHeld> {
        let mut thicker: Vec<i64> = judge
            .shop
            .main
            .iter()
            .copied()
            .filter(|d| *d > net.d)
            .collect();
        thicker.sort_unstable();
        let thicker = thicker.into_iter().map(|d| Net { d, ..net });
        let all = [net, net.doubled()]
            .into_iter()
            .chain(thicker.flat_map(|n| [n, n.doubled()]));
        for n in all {
            let gap = n.step as f64 - n.d as f64;
            if gap < judge.norms.details().gap.top.max(n.d as f64) {
                continue;
            }
            // The outer bars of both faces are those along it.
            let able: Able = judge.able(&self.body, n, BOTTOM, true)?;
            let [used, crack] = able.used(&self.take);
            if used > 1.0 || crack > 1.0 {
                continue;
            }
            let left = self.mistakes(judge, n);
            if left.values().any(|v| *v < 1.0) {
                continue;
            }
            return Some(FlightHeld {
                along: n,
                used,
                crack: judge.opens(&self.body, n, BOTTOM, true, self.take.service)?,
                left,
            });
        }
        None
    }

    /// What is left of it with every second bar forgotten, and of poor concrete.
    fn mistakes(&self, judge: &Judge, n: Net) -> BTreeMap<Mistake, f64> {
        let own = &practice().mistake;
        let of = |steel: f64, concrete: f64| {
            let made = judge.made(
                &self.body,
                n.d,
                n.steel() * steel,
                BOTTOM,
                true,
                0.0,
                concrete,
            );
            made / self.take.plain
        };
        BTreeMap::from([
            (Mistake::Bottom, of(0.5, 1.0)),
            (Mistake::Concrete, of(1.0, own.concrete)),
        ])
    }

    /// The metres of the bars along one face of the flights and their landings, with their ends
    /// in the supports.
    pub fn metres(&self, n: Net) -> f64 {
        let bars = (self.wide / n.step as f64).ceil() + 1.0;
        let one = self.span * self.long + 2.0 * 15.0 * n.d as f64;
        f64::from(self.count) * bars * one / 1000.0
    }

    /// The metres of the bars across them, at both faces.
    pub fn across(&self, net: Net) -> f64 {
        let bars = (self.span * self.long / net.step as f64).ceil() + 1.0;
        f64::from(self.count) * 2.0 * bars * self.wide / 1000.0
    }
}
