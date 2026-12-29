// SPDX-License-Identifier: AGPL-3.0-or-later
//! The boxes that switch indoor units between cooling and heating (PR 8.5). Every room has an
//! outlet of its own, so that one may be heated while its neighbour is cooled. The rooms of a
//! storey go to as few boxes as can take them, then to those that leave the least pipe. A box
//! hums, so it hangs over the ceiling of a room nobody rests in.

use sikkatu_model::{LvlId, SpcId};
use sikkatu_vendor::kinds::Kind;
use sikkatu_vendor::pack::Pack;

use super::outdoor::{number, size_of};
use super::rooms::{for_machines, House, Inner, Rect, P2};
use super::rules::placement;

/// A model of a box.
#[derive(Clone, Debug, PartialEq)]
pub struct BoxKind {
    pub pack: String,
    pub model: String,
    pub ports: u32,
    pub units_per_port: u32,
    pub units: u32,
    pub port_kw: f64,
    pub total_kw: f64,
    pub size_mm: [i64; 3],
    pub charge_kg: f64,
}

impl BoxKind {
    /// The boxes of `pack` whose numbers are all there, the smaller first; where there is none,
    /// what is missing.
    pub fn all_of(pack: &Pack) -> Result<Vec<BoxKind>, Vec<String>> {
        if pack.kind != Kind::VrfMs {
            return Err(vec![pack.kind.to_string()]);
        }
        let mut missing = Vec::new();
        let mut out = Vec::new();
        for r in pack.records("items") {
            let Some(model) = r.get("model").and_then(|v| v.v.as_str()) else {
                continue;
            };
            let before = missing.len();
            let mut need = |field: &str| {
                let v = number(r, field);
                if v.is_none() {
                    missing.push(format!("items/{model}/{field}"));
                }
                v.unwrap_or_default()
            };
            let ports = need("ports") as u32;
            let units_per_port = need("units_per_port") as u32;
            let (port_kw, total_kw) = (need("port_kw"), need("total_kw"));
            let size_mm = size_of(r, "size_mm");
            if size_mm.is_none() {
                missing.push(format!("items/{model}/size_mm"));
            }
            if missing.len() > before {
                continue;
            }
            out.push(BoxKind {
                pack: pack.pack.clone(),
                model: model.to_string(),
                ports,
                units_per_port,
                units: number(r, "units").map_or(ports * units_per_port, |n| n as u32),
                port_kw,
                total_kw,
                size_mm: size_mm.unwrap_or_default(),
                charge_kg: number(r, "charge_kg").unwrap_or(0.0),
            });
        }
        if out.is_empty() && missing.is_empty() {
            missing.push("items".to_string());
        }
        out.sort_by(|a, b| {
            a.ports
                .cmp(&b.ports)
                .then(a.total_kw.total_cmp(&b.total_kw))
                .then_with(|| a.model.cmp(&b.model))
        });
        match out.is_empty() {
            true => Err(missing),
            false => Ok(out),
        }
    }

    /// How many of its outlets a room of so many units and kilowatts takes: a large unit may hang
    /// on two of them.
    fn outlets(&self, g: &Group) -> Option<u32> {
        let own = g.kw / f64::from(g.units.max(1));
        match g.kw <= self.port_kw + 1e-9 && g.units <= self.units_per_port {
            true => Some(1),
            // One that is too strong for an outlet takes two, each unit its own.
            false if own <= self.port_kw + 1e-9 => Some(g.units),
            false if own <= 2.0 * self.port_kw + 1e-9 => Some(2 * g.units),
            false => None,
        }
    }

    /// Whether it takes these rooms.
    fn takes(&self, all: &[&Group]) -> bool {
        let outlets = all.iter().map(|g| self.outlets(g)).sum::<Option<u32>>();
        let units: u32 = all.iter().map(|g| g.units).sum();
        let kw: f64 = all.iter().map(|g| g.kw).sum();
        outlets.is_some_and(|n| n <= self.ports)
            && units <= self.units
            && kw <= self.total_kw + 1e-9
    }
}

/// The units of a room.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub units: u32,
    /// What they come to by their indexes, kW.
    pub kw: f64,
    /// The middle of them.
    pub at: P2,
}

/// A box with the rooms that hang on it, and the first outlet of each.
#[derive(Clone, Debug, PartialEq)]
pub struct Shared<'a> {
    pub kind: &'a BoxKind,
    /// The numbers of its groups, each with its outlets.
    pub groups: Vec<(usize, Vec<u32>)>,
}

/// Far along both axes, as pipes go, mm.
pub(super) fn across(a: P2, b: P2) -> f64 {
    (a[0] - b[0]).abs() + (a[1] - b[1]).abs()
}

fn middle(all: &[&Group]) -> P2 {
    let n = all.len().max(1) as f64;
    let of = |i: usize| all.iter().map(|g| g.at[i]).sum::<f64>() / n;
    [of(0), of(1)]
}

/// Shares out the rooms of a storey between the fewest boxes that take them; none where no box
/// takes a room.
pub fn share<'a>(kinds: &'a [BoxKind], groups: &[Group]) -> Option<Vec<Shared<'a>>> {
    if groups.is_empty() {
        return Some(Vec::new());
    }
    // In a line along the storey: rooms beside each other go to one box.
    let mut order: Vec<usize> = (0..groups.len()).collect();
    let span = |i: usize| {
        let all = groups.iter().map(|g| g.at[i]);
        let least = all.clone().fold(f64::INFINITY, f64::min);
        all.fold(f64::NEG_INFINITY, f64::max) - least
    };
    let axis = usize::from(span(1) > span(0));
    order.sort_by(|a, b| {
        groups[*a].at[axis]
            .total_cmp(&groups[*b].at[axis])
            .then(a.cmp(b))
    });
    let n = order.len();
    // The best way to share the first `i` of them: so many boxes, so much pipe, and where the last
    // box begins.
    let mut best: Vec<Option<(u32, f64, usize, &BoxKind)>> = vec![None; n + 1];
    let mut done: Vec<Option<(u32, f64)>> = vec![None; n + 1];
    done[0] = Some((0, 0.0));
    for end in 1..=n {
        for from in 0..end {
            let Some((boxes, pipe)) = done[from] else {
                continue;
            };
            let own: Vec<&Group> = order[from..end].iter().map(|i| &groups[*i]).collect();
            let Some(kind) = kinds.iter().find(|k| k.takes(&own)) else {
                continue;
            };
            let at = middle(&own);
            let pipe = pipe + own.iter().map(|g| across(g.at, at)).sum::<f64>();
            let now = (boxes + 1, pipe);
            let better = done[end].is_none_or(|b| (now.0, now.1) < (b.0, b.1 - 1e-6));
            if better {
                done[end] = Some(now);
                best[end] = Some((now.0, now.1, from, kind));
            }
        }
    }
    let mut out = Vec::new();
    let mut end = n;
    while end > 0 {
        let (_, _, from, kind) = best[end]?;
        let mut own: Vec<usize> = order[from..end].to_vec();
        own.sort_unstable();
        let mut port = 1;
        let mut shared = Vec::new();
        for i in own {
            let n = kind.outlets(&groups[i])?;
            shared.push((i, (port..port + n).collect()));
            port += n;
        }
        out.push(Shared {
            kind,
            groups: shared,
        });
        end = from;
    }
    out.reverse();
    Some(out)
}

/// A box in its place.
#[derive(Clone, Debug, PartialEq)]
pub struct Spot {
    pub rect: Rect,
    pub level: LvlId,
    pub room: SpcId,
    /// Its underside, mm over 0.000.
    pub under: i64,
    /// The ceiling under it, mm over the floor.
    pub ceiling: i64,
    /// People rest in that room: there is no other on the storey.
    pub loud: bool,
}

/// Where on a storey a box hangs that serves units at `to`; `cooled` are the rooms people are in,
/// `taken` what hangs there already.
pub fn spot(
    h: &House,
    storey: usize,
    kind: &BoxKind,
    to: &[P2],
    cooled: &[&SpcId],
    taken: &[Rect],
) -> Option<Spot> {
    let p = placement();
    let [w, d, high] = kind.size_mm;
    let level = &h.p.levels[storey];
    let mut best: Option<(f64, Spot)> = None;
    for room in h.rooms.iter().filter(|r| r.storey == storey) {
        if !super::rooms::indoors(room.space.kind) {
            continue;
        }
        let quiet = for_machines(room.space.kind) && !cooled.contains(&&room.space.id);
        let kind_cost = match (quiet, super::rules::idu_rules().room(room.space.kind).night) {
            (true, _) => rank(room),
            (false, false) => 30.0,
            (false, true) => 60.0,
        };
        let [lo, hi] = room.span();
        let along = room.sides.iter().map(|s| (s.long, s.along));
        let along = along.max_by(|a, b| a.0.total_cmp(&b.0)).map(|s| s.1);
        let along = along.unwrap_or([1.0, 0.0]);
        const STEP: f64 = 100.0;
        let steps = |i: usize| ((hi[i] - lo[i]) / STEP) as i64;
        for x in 0..=steps(0) {
            for y in 0..=steps(1) {
                for along in [along, [-along[1], along[0]]] {
                    let rect = Rect {
                        at: [lo[0] + x as f64 * STEP, lo[1] + y as f64 * STEP],
                        along,
                        half: [w as f64 / 2.0, d as f64 / 2.0],
                    };
                    let snug = rect.grown([50.0, 50.0]);
                    if !room.holds(&snug) || taken.iter().any(|t| t.meets(&snug)) {
                        continue;
                    }
                    let Some(over) = h.under(storey, &rect) else {
                        continue;
                    };
                    let under = (over - p.box_mm.over - high).min(room.floor + 2700);
                    let ceiling = under - p.box_mm.under - room.floor;
                    if ceiling < p.lowest_mm.other {
                        continue;
                    }
                    // Room for hands: at both ends and before the board of its controls.
                    let hands = rect.grown([p.box_mm.side as f64, p.box_mm.hatch as f64 / 2.0]);
                    let tight = f64::from(u8::from(!room.holds(&hands))) * 5.0;
                    let pipe: f64 = to.iter().map(|q| across(*q, rect.at)).sum();
                    let cost = kind_cost + tight + pipe / 1000.0;
                    if best.as_ref().is_none_or(|b| cost < b.0 - 1e-9) {
                        let spot = Spot {
                            rect,
                            level: level.id.clone(),
                            room: room.space.id.clone(),
                            under,
                            ceiling,
                            loud: !quiet,
                        };
                        best = Some((cost, spot));
                    }
                }
            }
        }
    }
    best.map(|b| b.1)
}

/// Of two rooms nobody rests in a corridor is the better one: its ceiling is lowered anyway.
fn rank(room: &Inner) -> f64 {
    use sikkatu_model::RoomKind::*;
    match room.space.kind {
        Corridor | Hall | Utility => 0.0,
        Storage | Bathroom | Toilet => 2.0,
        _ => 6.0,
    }
}

#[cfg(test)]
mod tests {
    use super::super::rooms::tests::project;
    use super::super::tables::tests::pack;
    use super::*;
    use sikkatu_model::RoomKind;

    fn kinds() -> Vec<BoxKind> {
        BoxKind::all_of(&pack("midea-v6r-vrf-ms")).unwrap()
    }

    fn group(units: u32, kw: f64, x: f64) -> Group {
        Group {
            units,
            kw,
            at: [x, 0.0],
        }
    }

    fn models(groups: &[Group]) -> Vec<String> {
        let kinds = kinds();
        let shared = share(&kinds, groups).unwrap();
        shared.iter().map(|s| s.kind.model.clone()).collect()
    }

    /// One room takes the box of one outlet, four the next one, five one with six outlets; more
    /// kilowatts than a box takes make a larger one of it.
    #[test]
    fn the_smallest_box_that_takes_the_rooms() {
        let of = |n: usize, kw: f64| -> Vec<Group> {
            (0..n).map(|i| group(1, kw, 3000.0 * i as f64)).collect()
        };
        assert_eq!(models(&of(1, 2.8)), ["MS01/N1-D"]);
        assert_eq!(models(&of(2, 2.8)), ["MS04/N1-D"]);
        assert_eq!(models(&of(4, 5.6)), ["MS04/N1-D"]);
        assert_eq!(models(&of(5, 5.6)), ["MS06/N1-D"]);
        assert_eq!(models(&of(4, 14.0)), ["MS06/N1-D"]);
        assert_eq!(models(&of(9, 2.8)), ["MS10/N1-D"]);
        // Thirteen rooms go to two boxes, and those beside each other to one.
        let kinds = kinds();
        let all = of(13, 2.8);
        let shared = share(&kinds, &all).unwrap();
        assert_eq!(shared.len(), 2);
        let last = |s: &Shared| s.groups.iter().map(|g| g.0).max().unwrap();
        assert!(last(&shared[0]) < shared[1].groups[0].0);
        assert_eq!(shared[0].groups[1].1, [2]);
    }

    /// 16 to 28 kW may hang on two outlets of a box.
    #[test]
    fn a_strong_unit_takes_two_outlets() {
        let kinds = kinds();
        let shared = share(&kinds, &[group(1, 22.4, 0.0), group(1, 2.8, 4000.0)]).unwrap();
        assert_eq!(shared[0].kind.model, "MS04/N1-D");
        assert_eq!(shared[0].groups, [(0, vec![1, 2]), (1, vec![3])]);
        assert!(share(&kinds, &[group(1, 40.0, 0.0)]).is_none());
    }

    #[test]
    fn a_box_hangs_over_the_corridor() {
        let p = project("house-b");
        let h = House::of(&p);
        let kinds = kinds();
        let four = &kinds[1];
        let to = [[4800.0, 5800.0], [8400.0, 5800.0], [12000.0, 5800.0]];
        let s = spot(&h, 1, four, &to, &[], &[]).unwrap();
        let room = h.room(&s.room).unwrap();
        assert_eq!(room.space.kind, RoomKind::Corridor);
        assert!(s.ceiling >= 2200 && !s.loud, "{s:?}");
        // Another one does not hang in the same place.
        let next = spot(&h, 1, four, &to, &[], &[s.rect]).unwrap();
        assert!(!next.rect.meets(&s.rect));
    }

    /// A box of which a number is missing is left out; where all of them lack one, that is named.
    #[test]
    fn what_nobody_has_told_of_a_box_is_named() {
        let mut p = pack("midea-v6r-vrf-ms");
        let mut spoil = |of: &dyn Fn(usize) -> bool| {
            let items = p.parts.iter_mut().find(|(name, _)| name == "items");
            let records = items.unwrap().1.iter_mut().enumerate();
            for (_, r) in records.filter(|(i, _)| of(*i)) {
                r.remove("port_kw");
            }
            BoxKind::all_of(&p)
        };
        let left = spoil(&|i| i == 2).unwrap();
        assert_eq!(left.len(), kinds().len() - 1);
        assert!(left.iter().all(|b| b.model != "MS06/N1-D"));
        let missing = spoil(&|_| true).unwrap_err();
        assert_eq!(missing.len(), kinds().len());
        assert_eq!(missing[2], "items/MS06/N1-D/port_kw");
    }
}
