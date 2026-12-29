// SPDX-License-Identifier: AGPL-3.0-or-later
//! How much heat has to be taken out of every room of a house, and when that is the most.
//!
//! The house ([`super::house`]) goes through the hottest and the dampest day of every month
//! ([`super::climate`]). On each of them the sun goes round it, the air outside warms and cools,
//! people sleep, cook and sit in the living room, and the balance ([`super::balance`]) tells
//! what comes out of it in every cooled room. Of the twenty-four days each room has its own
//! worst hour, and so has the house as a whole: its rooms are not at their worst together.
//!
//! The heat of the damp is told apart: a machine that cools takes both out, but not as well.

use std::collections::BTreeMap;

use sikkatu_model::{OpnId, Project};

use super::air;
use super::balance::{clock, At, Drive, Line, Net, STEPS};
use super::climate::{Climate, DayKind, DesignDay};
use super::data::{data, Data, DayOf};
use super::house::{By, Given, House, NoHouse, Out, Shown};
use super::sky::{clear, light, sky_c, sun, Light, KELVIN, SIGMA};

/// Quarters in an hour.
const QUARTERS: usize = STEPS / 24;

/// How the air of a day of design goes down from its warmest hour, by the share of its range, at
/// the end of every hour from midnight (EnergyPlus, `DefaultTempRangeMult`).
const COOLER: [f64; 24] = [
    0.88, 0.92, 0.95, 0.98, 1.0, 0.98, 0.91, 0.74, 0.55, 0.38, 0.23, 0.13, 0.05, 0.0, 0.0, 0.06,
    0.14, 0.24, 0.39, 0.50, 0.59, 0.68, 0.75, 0.82,
];

/// Half of how much warmer than the air a face in the sun is, K: there the warmth it gives off
/// is reckoned.
const SUNLIT_K: f64 = 5.0;

/// The heat of a room or of the house in an hour, W: what warms the air and what damps it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Heat {
    pub sensible: f64,
    pub latent: f64,
}

impl Heat {
    pub fn total(&self) -> f64 {
        self.sensible + self.latent
    }

    fn add(&mut self, o: Heat) {
        self.sensible += o.sensible;
        self.latent += o.latent;
    }
}

/// An hour of a day of design, with what the heat of it comes by.
#[derive(Clone, Debug, PartialEq)]
pub struct Hour {
    pub month: u32,
    pub kind: DayKind,
    /// From this hour of the clock to the next.
    pub hour: u32,
    pub heat: Heat,
    pub parts: BTreeMap<By, Heat>,
    /// What the sun in each window brings, W, the most first.
    pub panes: Vec<(OpnId, f64)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RoomLoad {
    /// The place of the room in the house.
    pub room: usize,
    /// Its own worst hour.
    pub worst: Hour,
    /// Its heat in the worst hour of the house.
    pub with_house: Heat,
    /// The mean of its night, W, in every month: of the day of design that asks for more.
    pub night: [f64; 12],
}

/// A room that is not cooled.
#[derive(Clone, Debug, PartialEq)]
pub struct Warm {
    pub room: usize,
    /// The warmest it gets, °C, the mean of an hour.
    pub most_c: f64,
}

/// The loads of a house.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub house: House,
    pub worst: Hour,
    pub rooms: Vec<RoomLoad>,
    pub warm: Vec<Warm>,
    /// The worst hour of every month, W.
    pub by_month: [f64; 12],
    /// The day of the worst hour of the house, W by the hour.
    pub by_hour: [f64; 24],
    /// The air outside in the worst hour, °C.
    pub outside_c: f64,
}

/// A part of the heat followed by itself: the kinds in their order, then each window.
struct Sources {
    panes: usize,
}

impl Sources {
    fn of(&self, by: By) -> usize {
        By::ALL.iter().position(|b| *b == by).unwrap_or_default()
    }

    fn pane(&self, i: usize) -> usize {
        By::ALL.len() + i
    }

    fn count(&self) -> usize {
        By::ALL.len() + self.panes
    }
}

/// The air outside through a day of design.
struct Outside {
    t_c: Line,
    /// Its water, kg to a kg of dry air.
    w: Line,
    sky_c: Line,
    /// What a face gives off to the air, W/(m² K): of glass, of a wall.
    air: [f64; 2],
    /// What it gives off as warmth at the temperature of the day, W/(m² K).
    shine: f64,
}

impl Outside {
    fn of(d: &Data, day: &DesignDay) -> Outside {
        let t_c: Line = std::array::from_fn(|j| {
            let t = clock(j);
            let hour = t as usize;
            // The end of an hour is the beginning of the next one; midnight ends the last.
            let (before, after) = (COOLER[(hour + 23) % 24], COOLER[hour]);
            let cooler = before + (after - before) * (t - hour as f64);
            day.t_max_c - day.range_k * cooler
        });
        let most = air::by_wet_bulb(day.t_max_c, day.wet_c, day.pressure_pa);
        // In the night some of it settles.
        let w = t_c.map(|t| most.min(air::full(t, day.pressure_pa)));
        let sky = std::array::from_fn(|j| sky_c(t_c[j], air::dew_c(w[j], day.pressure_pa)));
        // The sun brings the most when the air is warmest, and its faces are warmer still.
        let warm = day.t_max_c + SUNLIT_K + KELVIN;
        Outside {
            t_c,
            w,
            sky_c: sky,
            air: d.outside.air(day.wind_m_s),
            shine: 4.0 * d.outside.emits * SIGMA * warm * warm * warm,
        }
    }

    /// What acts on a face beside the sun: how easily it gives heat off, W/(m² K), and the
    /// temperature it does so to.
    fn round(&self, s: &Shown) -> (f64, Line) {
        let air = self.air[usize::from(!s.smooth)];
        let sees = (1.0 + s.facing.out[2]) / 2.0 * s.facing.dome;
        // A face sees more of the air than of the sky the lower it looks.
        let sky = sees * ((1.0 + s.facing.out[2]) / 2.0).max(0.0).sqrt();
        let whole = air + self.shine;
        let of = |j: usize| {
            let colder = self.t_c[j] - self.sky_c[j];
            self.t_c[j] - self.shine * sky * colder / whole
        };
        (whole, std::array::from_fn(of))
    }
}

/// The sun on the faces of the house through the day of design of a month.
struct Day {
    skins: Vec<Option<Vec<Light>>>,
    panes: Vec<Vec<Light>>,
}

impl Day {
    fn of(d: &Data, h: &House, c: &Climate, north: (f64, f64), day: &DesignDay) -> Day {
        let place = c.place();
        let (nx, ny) = north;
        let suns: Vec<[f64; 3]> = (0..STEPS)
            .map(|j| {
                let [e, n, up] = sun(&place, day.month, clock(j));
                [e * ny + n * nx, -e * nx + n * ny, up]
            })
            .collect();
        let on = |s: &Shown| -> Option<Vec<Light>> {
            let face = s.face.as_ref()?;
            let one = |to: &[f64; 3]| {
                let sky = clear(day.month, day.taub, day.taud, c.tau, to[2]);
                let mut l = light(&sky, *to, &s.facing, d.outside.ground);
                if l.beam > 0.0 {
                    l.beam *= face.lit(*to, &s.ways);
                }
                l
            };
            Some(suns.iter().map(one).collect())
        };
        let skin = |s: &super::house::Skin| match &s.out {
            Out::Weather(w) => on(w),
            Out::Ground => None,
        };
        Day {
            skins: h.skins.iter().map(skin).collect(),
            panes: h
                .panes
                .iter()
                .map(|w| on(&w.shown).unwrap_or_default())
                .collect(),
        }
    }
}

/// The lines and what they do, while a day is put together.
#[derive(Default)]
struct Acts {
    lines: Vec<Line>,
    drives: Vec<Drive>,
}

impl Acts {
    fn line(&mut self, l: Line) -> usize {
        self.lines.push(l);
        self.lines.len() - 1
    }

    fn on(&mut self, source: usize, at: At, line: usize, times: f64) {
        self.drives.push(Drive {
            source,
            at,
            line,
            times,
        });
    }
}

/// One day of design of the house.
struct Reckoned {
    /// By the rooms, the sources and the quarters, W.
    heat: Vec<Vec<Line>>,
    latent: Vec<BTreeMap<By, Line>>,
    warm: Vec<Option<Line>>,
    outside: Line,
}

fn face(x: &super::house::Inner) -> At {
    match x.far {
        true => At::Far(x.body),
        false => At::Near(x.body),
    }
}

/// How many of the people of a room are there at an hour: in a bedroom at night, elsewhere by day.
fn there(d: &Data, r: &super::house::RoomIn, t: f64) -> f64 {
    let sleeps = r.kind == sikkatu_model::RoomKind::Bedroom;
    match sleeps == d.people.asleep(t) {
        true => f64::from(r.places),
        false => 0.0,
    }
}

fn reckon_day(d: &Data, h: &House, c: &Climate, day: &DesignDay, lit: &Day) -> Option<Reckoned> {
    let sources = Sources {
        panes: h.panes.len(),
    };
    let out = Outside::of(d, day);
    let mut net: Net = h.net.clone();
    let mut a = Acts::default();
    let over = |l: &Line| -> Line { l.map(|t| t - h.t_c) };

    // The walls, the roof and the floors.
    for (s, lights) in h.skins.iter().zip(&lit.skins) {
        let layers = &mut net.bodies[s.body].layers;
        let last = layers.last_mut()?;
        let line = match &s.out {
            Out::Ground => {
                last.r = 1e-6;
                [c.ground(day.month) - h.t_c; STEPS]
            }
            Out::Weather(w) => {
                let (gives, round) = out.round(w);
                let sun = |j: usize| {
                    let l = lights.as_ref().map(|l| l[j]).unwrap_or_default();
                    w.takes * (l.beam + l.diffuse)
                };
                let (h_eff, line): (f64, Line) = match w.behind {
                    None => (gives, std::array::from_fn(|j| round[j] + sun(j) / gives)),
                    Some(share) => {
                        // The facing takes the sun; what is behind it sees the facing and the
                        // air between, which is warmer than outside on its way up.
                        let across = out.shine / d.outside.emits / (2.0 / d.outside.emits - 1.0);
                        let (a, b) = (d.behind.air * (1.0 - share), d.behind.air * share / 2.0);
                        let m = across + b;
                        let k = gives + a + m;
                        let whole = a + m - m * m / k;
                        let of = |j: usize| {
                            let facing = sun(j) + gives * round[j];
                            (a * out.t_c[j] * (1.0 + m / k) + m / k * facing) / whole
                        };
                        (whole, std::array::from_fn(of))
                    }
                };
                last.r = 1.0 / h_eff;
                over(&line)
            }
        };
        let line = a.line(line);
        a.on(sources.of(s.by), At::Beyond(s.body), line, 1.0);
    }

    // The windows: the warmth behind them, what the glass takes in, what goes through it.
    for (i, (w, lights)) in h.panes.iter().zip(&lit.panes).enumerate() {
        let (gives, round) = out.round(&w.shown);
        net.bodies[w.body].layers.last_mut()?.r = 1.0 / gives;
        let line = a.line(over(&round));
        a.on(sources.of(By::Glass), At::Beyond(w.body), line, 1.0);
        let source = sources.pane(i);
        let [through, taken] = w.glass.all_round;
        let (mut beam, mut rest, mut warms) = ([0.0; STEPS], [0.0; STEPS], [0.0; STEPS]);
        for (j, l) in lights.iter().enumerate() {
            let [t, own] = w.glass.at(l.slant);
            beam[j] = w.m2 * l.beam * t;
            rest[j] = w.m2 * l.diffuse * through;
            warms[j] = l.beam * own + l.diffuse * taken;
        }
        let warms = a.line(warms);
        a.on(source, At::Near(w.body), warms, 0.5);
        a.on(source, At::Beyond(w.body), warms, 0.5 / gives);
        // The beam falls on the floor; what the floor throws back goes to all the faces with the
        // light of the sky.
        let faces = &h.inner[w.room];
        let floor: f64 = faces.iter().filter(|x| x.floor).map(|x| x.m2).sum();
        let own = faces.iter().find(|x| x.floor).map_or(0.0, |x| x.takes);
        for (r, b) in rest.iter_mut().zip(&beam) {
            *r += b * (1.0 - own);
        }
        let (beam, rest) = (a.line(beam), a.line(rest));
        let whole: f64 = faces.iter().map(|x| x.m2 * x.takes).sum();
        for x in faces {
            if x.floor && floor > 0.0 {
                a.on(source, face(x), beam, own / floor);
            }
            // Of what falls on a window from within most goes out again.
            let pane = h.panes.iter().find(|w| w.body == x.body);
            let stays = pane.map_or(x.takes, |w| w.glass.all_round[1] / 2.0);
            a.on(source, face(x), rest, stays / whole);
        }
    }

    // People, lamps and things: a part of it shines on the faces.
    let mut latent: Vec<BTreeMap<By, Line>> = vec![BTreeMap::new(); h.rooms.len()];
    for (i, r) in h.rooms.iter().enumerate() {
        let faces = &h.inner[i];
        let area: f64 = faces.iter().map(|x| x.m2).sum::<f64>().max(1.0);
        let mut give = |by: By, w: Line, radiant: f64, damp: Line| {
            let line = a.line(w);
            let source = sources.of(by);
            a.on(source, At::Air(i), line, 1.0 - radiant);
            for x in faces {
                a.on(source, face(x), line, radiant / area);
            }
            if r.cooled {
                let l = latent[i].entry(by).or_insert([0.0; STEPS]);
                for (l, v) in l.iter_mut().zip(damp) {
                    *l += v;
                }
            }
        };
        let of = |f: &dyn Fn(f64) -> f64| -> Line { std::array::from_fn(|j| f(clock(j))) };
        if r.places > 0 {
            let one = |t: f64| there(d, r, t);
            let w = of(&|t| one(t) * d.people.sensible_w);
            give(
                By::People,
                w,
                d.people.radiant,
                of(&|t| one(t) * d.people.latent_w),
            );
        }
        let lamps = d.gains.lamps;
        let w = of(&|t| lamps.w_m2 * r.m2 * d.share(DayOf::Lamps, t));
        give(By::Lamps, w, lamps.radiant, [0.0; STEPS]);
        let things = &d.gains.things;
        let most = d.things_w_m2(r.kind) * r.m2;
        if most > 0.0 {
            let w = of(&|t| most * d.share(DayOf::Things, t));
            let dry = w.map(|w| w * (1.0 - things.latent));
            give(
                By::Things,
                dry,
                things.radiant,
                w.map(|w| w * things.latent),
            );
        }
        if r.kind == sikkatu_model::RoomKind::Kitchen {
            let f = d.gains.fridge;
            give(By::Things, [f.w; STEPS], f.radiant, [0.0; STEPS]);
            let k = d.gains.cooking;
            let w = of(&|t| k.w * d.share(DayOf::Cooking, t));
            let dry = w.map(|w| w * (1.0 - k.lost - k.latent));
            let radiant = (k.radiant / (1.0 - k.lost - k.latent)).min(1.0);
            give(By::Things, dry, radiant, w.map(|w| w * k.latent));
        }
    }

    // The air from outside, and the rooms that are kept at another temperature.
    let mean = out.t_c.iter().sum::<f64>() / STEPS as f64;
    let water = out.w.iter().copied().fold(0.0, f64::max);
    let weighs = air::dry_kg_m3(mean, water, day.pressure_pa);
    let warm = a.line(over(&out.t_c));
    let even = a.line([1.0; STEPS]);
    for (i, r) in h.rooms.iter().enumerate() {
        let kg_s = r.fresh_m3_h / 3600.0 * weighs;
        net.rooms[i].fresh_w_k = kg_s * air::warms_j(water);
        if kg_s > 0.0 {
            a.on(sources.of(By::Air), At::Fresh(i), warm, 1.0);
        }
        if !r.cooled {
            continue;
        }
        if r.t_c != h.t_c {
            a.on(sources.of(By::Rooms), At::Kept(i), even, r.t_c - h.t_c);
        }
        let own = air::by_humidity(r.t_c, h.rh_pct, day.pressure_pa);
        let of = |w: f64| (kg_s * (w - own) * air::settles_j(r.t_c)).max(0.0);
        latent[i].insert(By::Air, out.w.map(of));
    }
    let held = net.day(&a.lines, &a.drives, sources.count())?;
    Some(Reckoned {
        heat: held.heat,
        latent,
        warm: held.warm,
        outside: out.t_c,
    })
}

/// The mean of an hour.
fn hour(l: &Line, at: usize) -> f64 {
    l[at * QUARTERS..(at + 1) * QUARTERS].iter().sum::<f64>() / QUARTERS as f64
}

/// The heat of the rooms `of` in an hour of a day.
fn hour_of(h: &House, day: &DesignDay, r: &Reckoned, at: usize, of: &[usize]) -> Hour {
    let sources = Sources {
        panes: h.panes.len(),
    };
    let mut parts: BTreeMap<By, Heat> = BTreeMap::new();
    let mut panes: Vec<(OpnId, f64)> = Vec::new();
    for by in By::ALL {
        let mut sum = Heat::default();
        for i in of {
            if h.rooms[*i].cooled {
                sum.sensible += hour(&r.heat[*i][sources.of(by)], at);
                sum.latent += r.latent[*i].get(&by).map_or(0.0, |l| hour(l, at));
            }
        }
        if by == By::Sun {
            for (k, w) in h.panes.iter().enumerate() {
                let cooled = of.iter().filter(|i| h.rooms[**i].cooled);
                let v: f64 = cooled.map(|i| hour(&r.heat[*i][sources.pane(k)], at)).sum();
                sum.sensible += v;
                panes.push((w.id.clone(), v));
            }
        }
        if sum != Heat::default() {
            parts.insert(by, sum);
        }
    }
    panes.retain(|p| p.1 >= 1.0);
    panes.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let mut heat = Heat::default();
    parts.values().for_each(|p| heat.add(*p));
    Hour {
        month: day.month,
        kind: day.kind,
        hour: at as u32,
        heat,
        parts,
        panes,
    }
}

/// A day of design by the hour: the heat of every cooled room by what it comes by, and the air of
/// the others, °C.
#[derive(Clone, Debug, PartialEq)]
pub struct Through {
    pub month: u32,
    pub kind: DayKind,
    pub rooms: Vec<BTreeMap<By, [Heat; 24]>>,
    pub warm: Vec<Option<[f64; 24]>>,
}

/// All the days of design by the hour.
pub fn through(p: &Project, c: &Climate, given: &Given) -> Result<(House, Vec<Through>), NoHouse> {
    let d = data();
    let h = House::of(p, given)?;
    let north = p.site.north_angle_deg.as_ref().ok_or(NoHouse::NoNorth)?;
    let north = sikkatu_geom::from_north(north.value.0);
    let one = |day: &DesignDay| {
        let lit = Day::of(d, &h, c, north, day);
        let r = reckon_day(d, &h, c, day, &lit).ok_or(NoHouse::NoRooms)?;
        let room = |i: usize| {
            let mut parts: BTreeMap<By, [Heat; 24]> = BTreeMap::new();
            for at in 0..24 {
                for (by, v) in hour_of(&h, day, &r, at, &[i]).parts {
                    parts.entry(by).or_insert([Heat::default(); 24])[at] = v;
                }
            }
            parts
        };
        let warm = |l: &Option<Line>| {
            l.as_ref()
                .map(|l| std::array::from_fn(|at| hour(l, at) + h.t_c))
        };
        Ok(Through {
            month: day.month,
            kind: day.kind,
            rooms: (0..h.rooms.len()).map(room).collect(),
            warm: r.warm.iter().map(warm).collect(),
        })
    };
    let days = c
        .days
        .iter()
        .map(one)
        .collect::<Result<Vec<_>, NoHouse>>()?;
    Ok((h, days))
}

/// The worst hour of the house while the days are gone through.
struct Worst {
    w: f64,
    of_house: Hour,
    of_rooms: Vec<Heat>,
    by_hour: [f64; 24],
    outside_c: f64,
}

/// The loads of a house.
pub fn reckon(p: &Project, c: &Climate, given: &Given) -> Result<Found, NoHouse> {
    let d = data();
    let h = House::of(p, given)?;
    let north = p.site.north_angle_deg.as_ref().ok_or(NoHouse::NoNorth)?;
    let north = sikkatu_geom::from_north(north.value.0);
    let cooled: Vec<usize> = (0..h.rooms.len()).filter(|i| h.rooms[*i].cooled).collect();
    // How much there is to take out of a room in every hour, without telling it apart.
    let whole = |r: &Reckoned, i: usize| -> [f64; 24] {
        std::array::from_fn(|at| {
            let dry: f64 = r.heat[i].iter().map(|l| hour(l, at)).sum();
            dry + r.latent[i].values().map(|l| hour(l, at)).sum::<f64>()
        })
    };
    let mut worst: Option<Worst> = None;
    let mut own: Vec<Option<(f64, Hour)>> = vec![None; h.rooms.len()];
    let mut most: Vec<f64> = vec![f64::NEG_INFINITY; h.rooms.len()];
    let mut by_month = [0.0f64; 12];
    let mut nights = vec![[0.0f64; 12]; h.rooms.len()];
    let asleep: Vec<usize> = (0..24).filter(|at| d.people.asleep(*at as f64)).collect();
    let mut lit: Option<(u32, Day)> = None;
    for day in &c.days {
        if lit.as_ref().is_none_or(|(m, _)| *m != day.month) {
            lit = Some((day.month, Day::of(d, &h, c, north, day)));
        }
        let Some((_, lights)) = &lit else { continue };
        let r = reckon_day(d, &h, c, day, lights).ok_or(NoHouse::NoRooms)?;
        // A room that is cool enough by itself takes nothing off what the others need: its machine
        // stands still.
        let mut all = [0.0; 24];
        let mut each = Vec::with_capacity(cooled.len());
        for i in &cooled {
            let of = whole(&r, *i);
            for (sum, v) in all.iter_mut().zip(of) {
                *sum += v.max(0.0);
            }
            each.push(of);
            let night = asleep.iter().map(|at| of[*at].max(0.0)).sum::<f64>();
            let month = &mut nights[*i][(day.month.clamp(1, 12) - 1) as usize];
            *month = month.max(night / asleep.len().max(1) as f64);
            let at = (0..24)
                .max_by(|a, b| of[*a].total_cmp(&of[*b]))
                .unwrap_or_default();
            if own[*i].as_ref().is_none_or(|(v, _)| of[at] > *v) {
                let of_room: &[usize] = if of[at] > 0.0 { &[*i] } else { &[] };
                own[*i] = Some((of[at], hour_of(&h, day, &r, at, of_room)));
            }
        }
        for (i, l) in r.warm.iter().enumerate() {
            if let Some(l) = l {
                let warm = (0..24)
                    .map(|at| hour(l, at))
                    .fold(f64::NEG_INFINITY, f64::max);
                most[i] = most[i].max(warm + h.t_c);
            }
        }
        let at = (0..24)
            .max_by(|a, b| all[*a].total_cmp(&all[*b]))
            .unwrap_or_default();
        let month = &mut by_month[(day.month.clamp(1, 12) - 1) as usize];
        *month = month.max(all[at]);
        if worst.as_ref().is_none_or(|w| all[at] > w.w) {
            let now: Vec<bool> = each.iter().map(|of| of[at] > 0.0).collect();
            let runs = cooled.iter().zip(&now).filter(|(_, now)| **now);
            let runs: Vec<usize> = runs.map(|(i, _)| *i).collect();
            let own = |(i, now): (&usize, &bool)| match now {
                true => hour_of(&h, day, &r, at, &[*i]).heat,
                false => Heat::default(),
            };
            worst = Some(Worst {
                w: all[at],
                of_house: hour_of(&h, day, &r, at, &runs),
                of_rooms: cooled.iter().zip(&now).map(own).collect(),
                by_hour: all,
                outside_c: hour(&r.outside, at),
            });
        }
    }
    let worst = worst.ok_or(NoHouse::NoRooms)?;
    let rooms = cooled
        .iter()
        .zip(worst.of_rooms)
        .filter_map(|(i, with_house)| {
            let (_, worst) = own[*i].clone()?;
            Some(RoomLoad {
                room: *i,
                worst,
                with_house,
                night: nights[*i],
            })
        })
        .collect();
    let warm = (0..h.rooms.len())
        .filter(|i| !h.rooms[*i].cooled)
        .map(|i| Warm {
            room: i,
            most_c: most[i],
        })
        .collect();
    Ok(Found {
        house: h,
        worst: worst.of_house,
        rooms,
        warm,
        by_month,
        by_hour: worst.by_hour,
        outside_c: worst.outside_c,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use sikkatu_model::{from_json_str, Deg};

    fn house(name: &str) -> Project {
        let text = match name {
            "ld02" => include_str!("../../../tests/mep/loads/ld02/project.json"),
            _ => include_str!("../../../tests/mep/loads/ld04/project.json"),
        };
        from_json_str(text).unwrap()
    }

    fn station(text: &str) -> Climate {
        Climate::of_file("made up", text.as_bytes(), "").unwrap()
    }

    fn coast() -> Climate {
        station(include_str!("../../../tests/mep/loads/coast.ddy"))
    }

    /// The parts make up the whole, the rooms make up the house, and no room is worse in the hour
    /// of the house than in its own.
    #[test]
    fn the_rooms_and_the_parts_add_up() {
        let c = station(include_str!("../../../tests/mep/loads/plain.ddy"));
        let snow = Given {
            snow: true,
            ..Given::default()
        };
        let f = reckon(&house("ld04"), &c, &snow).unwrap();
        let sum = |all: &mut dyn Iterator<Item = Heat>| {
            all.fold(Heat::default(), |mut s, h| {
                s.add(h);
                s
            })
        };
        let near = |a: Heat, b: Heat| {
            assert!((a.sensible - b.sensible).abs() < 1e-6, "{a:?} {b:?}");
            assert!((a.latent - b.latent).abs() < 1e-6, "{a:?} {b:?}");
        };
        near(sum(&mut f.worst.parts.values().copied()), f.worst.heat);
        near(sum(&mut f.rooms.iter().map(|r| r.with_house)), f.worst.heat);
        for r in &f.rooms {
            near(sum(&mut r.worst.parts.values().copied()), r.worst.heat);
            assert!(r.with_house.total() <= r.worst.heat.total() + 1e-9);
        }
        let most = f.by_hour.iter().copied().fold(0.0, f64::max);
        assert!((most - f.worst.heat.total()).abs() < 1e-6);
        assert!((f.by_month[6] - most).abs() < 1e-6, "{:?}", f.by_month);
        assert_eq!(f.warm.len(), 2);
        // The hours tell the same as the worst of them.
        let (_, days) = through(&house("ld04"), &c, &snow).unwrap();
        let day = days
            .iter()
            .find(|d| (d.month, d.kind) == (f.worst.month, f.worst.kind));
        let at = f.worst.hour as usize;
        let rooms = day.unwrap().rooms.iter().flat_map(|r| r.values());
        near(sum(&mut rooms.map(|l| l[at])), f.worst.heat);
    }

    /// A room that is cool enough by itself needs nothing, and takes nothing off what the others
    /// need: its machine stands still.
    #[test]
    fn a_cool_room_takes_nothing_off_the_others() {
        let c = station(include_str!("../../../tests/mep/loads/plain.ddy"));
        let mut p = house("ld04");
        let said = |v: serde_json::Value| serde_json::json!({"value": v, "source": {"kind": "user", "op": 1, "quote": "so"}});
        let warm = serde_json::json!([{"room": "spc-3", "cool": said(true.into()), "t_c": said(36.into())}]);
        p.mep.inputs.cool_rooms = serde_json::from_value(warm).unwrap();
        let f = reckon(&p, &c, &Given::default()).unwrap();
        let [a, b] = &f.rooms[..] else {
            panic!("{:?}", f.rooms);
        };
        assert_eq!(f.house.rooms[b.room].id.as_str(), "spc-3");
        assert_eq!((b.worst.heat, b.with_house), Default::default());
        assert!(b.worst.parts.is_empty() && a.with_house == f.worst.heat);
        assert!(f.worst.heat.total() > 500.0);
    }

    /// What a room needs at night is the mean of the hours people sleep, of the day of the month that
    /// asks for more; a room that is cool by itself needs nothing then.
    #[test]
    fn a_night_is_the_mean_of_its_hours() {
        let p = house("ld04");
        let f = reckon(&p, &coast(), &Given::default()).unwrap();
        let (_, days) = through(&p, &coast(), &Given::default()).unwrap();
        for r in &f.rooms {
            for month in 1..=12 {
                let of = days.iter().filter(|d| d.month == month).map(|d| {
                    let hours = (0..24).filter(|at| *at >= 22 || *at < 8);
                    let parts = &d.rooms[r.room];
                    let all = |at: usize| parts.values().map(|l| l[at].total()).sum::<f64>();
                    hours.map(|at| all(at).max(0.0)).sum::<f64>() / 10.0
                });
                let most = of.fold(0.0, f64::max);
                let own = r.night[month as usize - 1];
                assert!((own - most).abs() < 1e-6, "{month}: {own} {most}");
            }
            assert!(r.night.iter().all(|w| *w < r.worst.heat.total()));
        }
        assert!(f.rooms.iter().any(|r| r.night[3] > 100.0));
    }

    /// The same house with its glass to the east has the most sun in its room before noon, with its
    /// glass to the west after it, and then it is at its worst later.
    #[test]
    fn the_sun_goes_round_the_house() {
        let of = |north: f64| {
            let mut p = house("ld02");
            p.site.north_angle_deg.as_mut().unwrap().value = Deg(north);
            let f = reckon(&p, &coast(), &Given::default()).unwrap();
            assert_eq!(f.worst.panes[0].0.as_str(), "opn-1");
            let (_, days) = through(&p, &coast(), &Given::default()).unwrap();
            let day = |d: &&Through| (d.month, d.kind) == (f.worst.month, f.worst.kind);
            let sun = &days.iter().find(day).unwrap().rooms[0][&By::Sun];
            let most = (0..24).max_by(|a, b| sun[*a].sensible.total_cmp(&sun[*b].sensible));
            (f.worst.hour, f.worst.heat.total(), most.unwrap())
        };
        let (east, west) = (of(270.0), of(90.0));
        assert!(
            (8..12).contains(&east.2) && (15..19).contains(&west.2),
            "{east:?} {west:?}"
        );
        assert!(east.0 <= west.0 && east.1 < west.1, "{east:?} {west:?}");
    }

    /// Less sun through the glass, a lighter roof, thicker walls: each asks for less cooling.
    #[test]
    fn a_better_shell_needs_less() {
        let p = house("ld02");
        let of = |g: Given| reckon(&p, &coast(), &g).unwrap().worst.heat.total();
        let as_is = of(Given::default());
        let glass = super::super::glass::Told { u: 2.6, shgc: 0.25 };
        for better in [
            Given {
                glass: Some(glass),
                ..Given::default()
            },
            Given {
                roof_mm: Some(300.0),
                ..Given::default()
            },
            Given {
                light_roof: true,
                ..Given::default()
            },
            Given {
                walls_mm: Some(100.0),
                ..Given::default()
            },
        ] {
            assert!(
                of(better) < as_is - 5.0,
                "{better:?}: {} of {as_is}",
                of(better)
            );
        }
    }
}
