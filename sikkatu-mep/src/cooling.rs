// SPDX-License-Identifier: AGPL-3.0-or-later
//! The loads of a house as they are written down ([`sikkatu_model::cooling`], PR 8.4): the balance
//! of heat on the hottest days ([`crate::heat`]) or a first guess by the square metre, what other
//! glass or more insulation would save, and the hash that tells whether they still are those of
//! the house.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde_json::{json, Value};
use sikkatu_model::cooling::{
    ClimateOf, CoolingLoads, Load, LoadsMode, RoomLoad, Saving, WarmRoom, Watts, WindowSun,
    WorstHour,
};
use sikkatu_model::mep::{basis, MepInputs, Tone};
use sikkatu_model::walls::made;
use sikkatu_model::{content_hash, Hemisphere, Project, Sha256Hex, SpcId};

use crate::heat::climate::{apart_km, Climate, DayKind};
use crate::heat::data::data;
use crate::heat::house::{usually_cooled, Given, House, NoHouse, Taken};
use crate::heat::loads::{reckon, Found, Heat, Hour};
use crate::inputs::{IndoorSaid, Said, ShellSaid};

/// The latitude and the longitude of the plot, where it has a place on the map.
pub fn plot(p: &Project) -> Option<[f64; 2]> {
    let o = &p.site.utm_origin.as_ref()?.value;
    let (e, n) = (o.east_mm as f64 / 1000.0, o.north_mm as f64 / 1000.0);
    let (lat, lon) = sikkatu_geom::utm::inverse(o.zone, o.hemisphere == Hemisphere::S, e, n);
    Some([lat, lon])
}

/// The numbers of the program the loads are reckoned by, without the words that stand beside them:
/// these may be put better and the loads stay as they were.
fn numbers() -> &'static Value {
    fn bare(v: Value) -> Value {
        const WORDS: [&str; 3] = ["note", "source", "documents"];
        match v {
            Value::Object(o) => {
                let kept = o.into_iter().filter(|(k, _)| !WORDS.contains(&k.as_str()));
                kept.map(|(k, v)| (k, bare(v))).collect()
            }
            Value::Array(a) => a.into_iter().map(bare).collect(),
            v => v,
        }
    }
    static N: OnceLock<Value> = OnceLock::new();
    N.get_or_init(|| {
        let of = |text: &str| bare(serde_json::from_str(text).unwrap_or_default());
        json!([
            of(include_str!("../../data/mep/loads.json")),
            of(include_str!("../../data/mep/cooling_rooms.json")),
            of(include_str!("../../data/norms/sp-ru/mep/vent.json")),
            // Of the weights of a house only what its floors are of.
            of(include_str!("../../data/loads.json"))["floors"],
        ])
    })
}

/// The house without what its heat does not depend on: the papers of the makers, where the
/// machines stand and where the water comes, which units the user wants. A word about those leaves
/// the loads as they are (PR 8.5).
fn for_heat(p: &Project) -> Project {
    let mut of = p.clone();
    let said = std::mem::take(&mut of.mep.inputs);
    of.mep.inputs = MepInputs {
        indoor: said.indoor,
        cool_rooms: said.cool_rooms,
        fixtures: said.fixtures,
        shell: said.shell,
        gas_hob: said.gas_hob,
        ..MepInputs::default()
    };
    let rooms = &p.arch.spaces;
    let usual = |id: &SpcId| {
        rooms
            .iter()
            .find(|s| &s.id == id)
            .is_some_and(usually_cooled)
    };
    let rooms = &mut of.mep.inputs.cool_rooms;
    rooms.iter_mut().for_each(|c| c.unit = None);
    // That a room is cooled as rooms of its kind are says nothing new.
    rooms.retain(|c| c.t_c.is_some() || c.cool.value != usual(&c.room));
    of
}

/// The hash of all the loads of a house come from: its rooms, walls, frame and windows, what the
/// user has said of its heat, the climate, and the numbers of the program.
pub fn made_from(p: &Project, snow: bool, climate: Option<&Climate>) -> Option<Sha256Hex> {
    let of = basis(&for_heat(p)).ok()?;
    let s = &p.design_settings;
    let all = json!({
        "house": of,
        "north": p.site.north_angle_deg.as_ref().map(|n| n.value),
        "walls": s.walls,
        "layers": s.wall_layers,
        "snow": snow,
        "climate": climate,
        "numbers": numbers(),
    });
    content_hash(&all).ok()
}

fn whole(v: f64) -> i64 {
    v.round() as i64
}

fn watts(h: &Heat) -> Watts {
    Watts {
        sensible_w: whole(h.sensible),
        latent_w: whole(h.latent),
    }
}

/// An hour as it is written down: the sums are those of its rounded parts, so that whoever adds
/// them up finds the same.
fn load(h: &Hour) -> Load {
    let parts: BTreeMap<String, Watts> = h
        .parts
        .iter()
        .map(|(by, v)| (by.as_str().to_string(), watts(v)))
        .filter(|(_, w)| *w != Watts::default())
        .collect();
    let sum = |f: fn(&Watts) -> i64| parts.values().map(f).sum::<i64>();
    let (sensible_w, latent_w) = (sum(|w| w.sensible_w), sum(|w| w.latent_w));
    Load {
        when: Some(WorstHour {
            month: h.month,
            hour: h.hour,
            humid: h.kind == DayKind::Humid,
        }),
        sensible_w,
        latent_w,
        total_w: sensible_w + latent_w,
        parts,
    }
}

/// Which way a window looks, by its normal in the axes of the project and the north of it.
pub(crate) fn side(out: [f64; 3], north: (f64, f64)) -> &'static str {
    let (nx, ny) = north;
    let (e, n) = (out[0] * ny - out[1] * nx, out[0] * nx + out[1] * ny);
    let turn = libm::atan2(e, n).to_degrees().rem_euclid(360.0);
    const SIDES: [&str; 8] = ["n", "ne", "e", "se", "s", "sw", "w", "nw"];
    SIDES[(((turn + 22.5) / 45.0) as usize) % 8]
}

/// The windows that let in the most sun, each in the worst hour of its room: at most so many.
const WINDOWS: usize = 6;

fn windows(p: &Project, f: &Found) -> Vec<WindowSun> {
    let north = p.site.north_angle_deg.as_ref().map_or(0.0, |n| n.value.0);
    let north = sikkatu_geom::from_north(north);
    let mut all: Vec<WindowSun> = Vec::new();
    for r in &f.rooms {
        for (id, w) in &r.worst.panes {
            let Some(pane) = f
                .house
                .panes
                .iter()
                .find(|x| &x.id == id && x.room == r.room)
            else {
                continue;
            };
            all.push(WindowSun {
                id: id.clone(),
                room: f.house.rooms[r.room].id.clone(),
                side: side(pane.shown.facing.out, north).to_string(),
                m2: (pane.m2 * 100.0).round() / 100.0,
                w: whole(*w),
            });
        }
    }
    all.sort_by(|a, b| b.w.cmp(&a.w).then_with(|| a.id.cmp(&b.id)));
    all.truncate(WINDOWS);
    all
}

/// Less than this is not worth telling, W.
const WORTH_W: i64 = 100;

/// What other parts would save, each by itself and all together.
fn savings(p: &Project, c: &Climate, given: &Given, now: &Found) -> Result<Vec<Saving>, NoHouse> {
    let better = data().instead;
    let shell = p.mep.inputs.shell.as_ref();
    let light = |f: Option<Tone>| f == Some(Tone::Light);
    let mut tries: Vec<(&str, Option<i64>, Given)> = Vec::new();
    let glass = data().glass_of(better.glass);
    let let_in = |h: &House| {
        let area: f64 = h.panes.iter().map(|w| w.m2).sum();
        h.panes.iter().map(|w| w.m2 * w.told.shgc).sum::<f64>() / area.max(0.01)
    };
    if let_in(&now.house) > 0.45 {
        let with = Given {
            glass: Some(glass),
            ..*given
        };
        tries.push(("glass_solar", None, with));
    }
    let said = shell.and_then(|s| s.roof_insulation_mm.as_ref());
    let roof = said.map_or(*data().roof_mm.at(given.snow), |v| v.value.0 as f64);
    if roof < better.roof_mm && now.house.m2[2] > 0.0 {
        let with = Given {
            roof_mm: Some(better.roof_mm),
            ..*given
        };
        tries.push(("roof_insulation", Some(better.roof_mm as i64), with));
    }
    if !light(shell.and_then(|s| s.roof.as_ref()).map(|t| t.value)) {
        let with = Given {
            light_roof: true,
            ..*given
        };
        tries.push(("light_roof", None, with));
    }
    let bare = made(p)
        .outer
        .iter()
        .all(|l| l.kind != Some(sikkatu_model::MaterialKind::Insulation));
    if bare {
        let with = Given {
            walls_mm: Some(better.walls_mm),
            ..*given
        };
        tries.push(("wall_insulation", Some(better.walls_mm as i64), with));
    }
    if !light(shell.and_then(|s| s.walls.as_ref()).map(|t| t.value)) {
        let with = Given {
            light_walls: true,
            ..*given
        };
        tries.push(("light_walls", None, with));
    }
    let have = load(&now.worst).total_w;
    let less =
        |g: &Given| -> Result<i64, NoHouse> { Ok(have - load(&reckon(p, c, g)?.worst).total_w) };
    let mut out = Vec::new();
    let mut all = *given;
    for (what, mm, with) in &tries {
        let saves_w = less(with)?;
        if saves_w < WORTH_W {
            continue;
        }
        all.glass = with.glass.or(all.glass);
        all.roof_mm = with.roof_mm.or(all.roof_mm);
        all.walls_mm = with.walls_mm.or(all.walls_mm);
        all.light_roof |= with.light_roof;
        all.light_walls |= with.light_walls;
        out.push(Saving {
            what: what.to_string(),
            mm: *mm,
            saves_w,
        });
    }
    out.sort_by(|a, b| b.saves_w.cmp(&a.saves_w).then_with(|| a.what.cmp(&b.what)));
    if out.len() > 1 {
        out.push(Saving {
            what: "all".into(),
            mm: None,
            saves_w: less(&all)?,
        });
    }
    Ok(out)
}

fn names(taken: &std::collections::BTreeSet<Taken>) -> Vec<String> {
    let name = |t: &Taken| serde_json::to_value(t).ok()?.as_str().map(str::to_string);
    taken.iter().filter_map(name).collect()
}

/// What was taken as usual, as `mep.set` takes it: whoever has shown it to the user and heard that
/// it is so writes it down with these. The people and the walls are said in other places.
pub fn usual(l: &CoolingLoads, snow: bool) -> Option<Said> {
    let d = data();
    let took = |what: Taken| names(&[what].into()).iter().all(|n| l.taken.contains(n));
    let shell = ShellSaid {
        glass: took(Taken::Glass).then(|| d.usual_glass(snow)),
        roof_insulation_mm: took(Taken::RoofInsulation).then(|| *d.roof_mm.at(snow)),
        roof: took(Taken::RoofTone).then_some(Tone::Medium),
        walls: took(Taken::WallsTone).then_some(Tone::Medium),
        ..ShellSaid::default()
    };
    let said = Said {
        indoor: took(Taken::Indoor).then_some(IndoorSaid {
            t_c: Some(l.t_c),
            rh_pct: Some(l.rh_pct),
        }),
        shell: shell.says().then_some(shell),
        ..Said::default()
    };
    (said.indoor.is_some() || said.shell.is_some()).then_some(said)
}

/// The loads by the balance of heat.
pub fn detailed(p: &Project, c: &Climate, given: &Given) -> Result<CoolingLoads, NoHouse> {
    let f = reckon(p, c, given)?;
    let savings = savings(p, c, given, &f)?;
    let h = &f.house;
    let tenth = |v: f64| (v * 10.0).round() / 10.0;
    let s = &c.station;
    let rooms: Vec<RoomLoad> = f
        .rooms
        .iter()
        .map(|r| {
            let of = &h.rooms[r.room];
            RoomLoad {
                id: of.id.clone(),
                name: of.name.clone(),
                kind: of.kind,
                m2: tenth(of.m2),
                t_c: of.t_c,
                fresh_m3_h: whole(of.fresh_m3_h),
                people: of.places,
                load: load(&r.worst),
                with_house: watts(&r.with_house),
                night_w: r.night.map(whole).to_vec(),
            }
        })
        .collect();
    let warm = f.warm.iter().map(|w| WarmRoom {
        id: h.rooms[w.room].id.clone(),
        name: h.rooms[w.room].name.clone(),
        most_c: tenth(w.most_c),
    });
    Ok(CoolingLoads {
        made_from: made_from(p, given.snow, Some(c)).ok_or(NoHouse::NoRooms)?,
        mode: LoadsMode::Detailed,
        preliminary: false,
        t_c: h.t_c,
        rh_pct: h.rh_pct,
        people: h.people,
        climate: Some(ClimateOf {
            station: s.name.clone(),
            wmo: s.wmo.clone(),
            km: plot(p).map(|at| tenth(apart_km(at, [s.lat_deg, s.lon_deg]))),
            doc: c.source.doc.clone(),
            edition: c.source.edition.clone(),
            clause: c.source.clause.clone(),
            percent: c.percent,
            outside_c: tenth(f.outside_c),
        }),
        house: load(&f.worst),
        rooms,
        warm: warm.collect(),
        by_month_w: f.by_month.iter().map(|v| whole(v.max(0.0))).collect(),
        by_hour_w: f.by_hour.iter().map(|v| whole(v.max(0.0))).collect(),
        windows: windows(p, &f),
        savings,
        taken: names(&h.taken),
    })
}

/// A first guess: so many watts for a square metre.
pub fn specific(p: &Project, given: &Given) -> Result<CoolingLoads, NoHouse> {
    let d = data();
    let h = House::of(p, given)?;
    let rough = |m2: f64, kind: sikkatu_model::RoomKind| {
        let [dry, damp] = d.rough_w_m2(kind, given.snow);
        Watts {
            sensible_w: whole(m2 * dry),
            latent_w: whole(m2 * damp),
        }
    };
    let one = |w: Watts| Load {
        when: None,
        sensible_w: w.sensible_w,
        latent_w: w.latent_w,
        total_w: w.total_w(),
        parts: BTreeMap::new(),
    };
    let rooms: Vec<RoomLoad> = h
        .rooms
        .iter()
        .filter(|r| r.cooled)
        .map(|r| {
            let w = rough(r.m2, r.kind);
            RoomLoad {
                id: r.id.clone(),
                name: r.name.clone(),
                kind: r.kind,
                m2: (r.m2 * 10.0).round() / 10.0,
                t_c: r.t_c,
                fresh_m3_h: whole(r.fresh_m3_h),
                people: r.places,
                load: one(w),
                with_house: w,
                night_w: Vec::new(),
            }
        })
        .collect();
    let sum = |f: fn(&Watts) -> i64| rooms.iter().map(|r| f(&r.with_house)).sum::<i64>();
    let all = Watts {
        sensible_w: sum(|w| w.sensible_w),
        latent_w: sum(|w| w.latent_w),
    };
    Ok(CoolingLoads {
        made_from: made_from(p, given.snow, None).ok_or(NoHouse::NoRooms)?,
        mode: LoadsMode::Specific,
        preliminary: true,
        t_c: h.t_c,
        rh_pct: h.rh_pct,
        people: h.people,
        climate: None,
        house: one(all),
        rooms,
        warm: Vec::new(),
        by_month_w: Vec::new(),
        by_hour_w: Vec::new(),
        windows: Vec::new(),
        savings: Vec::new(),
        taken: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use sikkatu_model::{from_json_str, Deg, Fact, Source};

    fn flat() -> Project {
        from_json_str(include_str!("../../tests/mep/loads/ld04/project.json")).unwrap()
    }

    fn plain() -> Climate {
        let text = include_str!("../../tests/mep/loads/plain.ddy");
        Climate::of_file("plain.ddy", text.as_bytes(), "").unwrap()
    }

    /// The loads are out of date when what they come from has changed, and only then.
    #[test]
    fn the_hash_follows_what_the_loads_come_from() {
        let c = plain();
        let of = |p: &Project| made_from(p, true, Some(&c)).unwrap();
        let as_is = of(&flat());
        let after = |change: &dyn Fn(&mut Project)| {
            let mut p = flat();
            change(&mut p);
            of(&p) != as_is
        };
        let user = |quote: &str| Source::User {
            op: 9.try_into().unwrap(),
            quote: quote.into(),
        };
        assert!(after(
            &|p| p.site.north_angle_deg.as_mut().unwrap().value = Deg(10.0)
        ));
        assert!(after(
            &|p| p.brief.occupants = Some(Fact::new(4, user("four")))
        ));
        assert!(after(&|p| p.mep.inputs.gas_hob = None));
        assert!(after(&|p| p.arch.openings[0].width_mm.0 += 100));
        assert!(after(&|p| p.design_settings.wall_layers = None));
        // The title of the project, the same said in other words.
        assert!(!after(
            &|p| p.meta.title = sikkatu_model::Title::parse("another").unwrap()
        ));
        assert!(!after(
            &|p| p.mep.inputs.gas_hob.as_mut().unwrap().source = user("yes, gas")
        ));
        // The snow, the climate, none.
        let p = flat();
        let mut warmer = plain();
        warmer.days[0].t_max_c += 1.0;
        for other in [
            made_from(&p, false, Some(&c)),
            made_from(&p, true, Some(&warmer)),
            made_from(&p, true, None),
        ] {
            assert_ne!(other.unwrap(), as_is);
        }
    }

    /// What would help is told by how much it does, the most first; all of it together helps more
    /// than any one of it and less than their sum.
    #[test]
    fn savings_are_told_by_their_size() {
        let snow = Given {
            snow: true,
            ..Given::default()
        };
        let l = detailed(&flat(), &plain(), &snow).unwrap();
        let (all, each) = l.savings.split_last().unwrap();
        assert_eq!(all.what, "all");
        assert_eq!(each[0].what, "wall_insulation");
        assert!(each.len() >= 2 && each.windows(2).all(|w| w[0].saves_w >= w[1].saves_w));
        let sum: i64 = each.iter().map(|s| s.saves_w).sum();
        assert!(
            each[0].saves_w < all.saves_w && all.saves_w < sum,
            "{:?}",
            l.savings
        );
        // Its walls are bare, its roof is thick enough, its glass keeps the sun out as it is.
        let named = |what: &str| each.iter().any(|s| s.what == what);
        assert!(!named("roof_insulation") && !named("glass_solar"));
        // Each window is told by the side of the world it looks to.
        let sides: Vec<(&str, &str)> = l
            .windows
            .iter()
            .map(|w| (w.id.as_str(), w.side.as_str()))
            .collect();
        assert!(
            sides.contains(&("opn-1", "s")) && sides.contains(&("opn-2", "w")),
            "{sides:?}"
        );
    }
}
