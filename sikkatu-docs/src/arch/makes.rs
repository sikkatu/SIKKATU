// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the floors and the roof of a house are made of: every make once, with its mark. A section
//! shows where each of them is, the list beside it says what lies there, from above.

use sikkatu_geom::intersection;
use sikkatu_model::lang::list_sep;
use sikkatu_model::terrace::drop_mm;
use sikkatu_model::units::poly;
use sikkatu_model::{
    cmp_ids, FootingKind, Level, Project, Roof, RoofKind, RoomKind, Slab, SlabKind, Space,
};

use super::layers::{of_roof, of_room, of_terrace, Laid};
use super::lists::{List, Sample};
use super::{storeys, words};
use crate::paper::Fill;
use crate::quantities::rules;

/// A floor or a roof by what it is made of.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Make {
    /// `F1`.
    pub mark: String,
    name: String,
    layers: Vec<Laid>,
}

/// All makes of a house, and which one each room and each roof has.
pub(super) struct Makes {
    pub all: Vec<Make>,
    /// By the id of the room or of the roof.
    of: Vec<(String, usize)>,
}

/// What carries the floor of a room: the ground, the raft or a slab.
fn under(p: &Project, s: &Space, level: &Level) -> Vec<Laid> {
    let ring = poly(&s.contour);
    let drop = s.open_sky.as_ref().map_or(0, |sky| drop_mm(s, sky));
    let one = |key: &str, mm: f64, fill: Fill| Laid {
        key: key.to_string(),
        mm,
        range: [mm as i64; 2],
        fill: Some(fill),
    };
    // The slab most of it lies on.
    let on = |q: &&Slab| intersection(&ring, &poly(&q.contour)).map_or(0, |r| r.area());
    let own = p.structure.slabs.iter().filter(|q| {
        let top = q.top(level).0 == level.elevation_mm.0 - drop;
        q.level == level.id && q.kind == SlabKind::Floor && top && on(q) > 0
    });
    if let Some(q) = own.max_by_key(on) {
        return vec![one("slab", q.thickness_mm.0 as f64, Fill::Concrete)];
    }
    if storeys(p).first().is_none_or(|l| l.id != level.id) {
        return Vec::new();
    }
    match raft(p) {
        Some((_, mm)) => vec![one("raft", mm, Fill::Concrete)],
        None => vec![
            one("ground", rules::ground_mm(), Fill::Concrete),
            one("bed", rules::bedding_mm(), Fill::Mortar),
        ],
    }
}

/// The top of the raft of a house and how thick it is.
fn raft(p: &Project) -> Option<(f64, f64)> {
    let f = p
        .structure
        .footings
        .iter()
        .find(|f| f.kind == FootingKind::Raft)?;
    Some((f.top_z_mm.0 as f64, f.thickness_mm?.0 as f64))
}

/// What lies on the slab of a room, and at which height that begins. A raft lies lower than the
/// floor of the lowest storey, and the screed on it is so much thicker.
pub(super) fn on_floor(p: &Project, s: &Space) -> (Vec<Laid>, f64) {
    let mut out = of_room(s.kind);
    let level = p.levels.iter().find(|l| l.id == s.level);
    let z = level.map_or(0.0, |l| l.elevation_mm.0 as f64);
    let lowest = storeys(p).first().is_some_and(|l| l.id == s.level);
    let Some((top, _)) = raft(p).filter(|r| lowest && r.0 < z) else {
        return (out, z);
    };
    let more = z - top - out.iter().map(|l| l.mm).sum::<f64>();
    if let Some(l) = out
        .iter_mut()
        .find(|l| l.fill == Some(Fill::Mortar))
        .filter(|_| more > 0.0)
    {
        l.mm += more;
        l.range = l.range.map(|v| v + more as i64);
    }
    (out, top)
}

/// How much higher than the floor of its storey one stands in a room.
pub(super) fn over_floor(p: &Project, s: &Space) -> f64 {
    let level = p.levels.iter().find(|l| l.id == s.level);
    let (laid, from) = on_floor(p, s);
    from + laid.iter().map(|l| l.mm).sum::<f64>() - level.map_or(0.0, |l| l.elevation_mm.0 as f64)
}

/// The covering of a roof and what is under it.
fn of_the_roof(p: &Project, r: &Roof) -> Vec<Laid> {
    let mut out = of_roof(r.kind);
    out.retain(|l| l.key != "lamps");
    if let Some(first) = out.first_mut().filter(|_| r.kind != RoofKind::Flat) {
        first.key = super::roof::cover_of(r).to_string();
    }
    if r.kind == RoofKind::Flat {
        let slab = p.structure.slabs.iter().find(|q| q.kind == SlabKind::Roof);
        out.extend(slab.map(|q| Laid {
            key: "slab".into(),
            mm: q.thickness_mm.0 as f64,
            range: [q.thickness_mm.0; 2],
            fill: Some(Fill::Concrete),
        }));
    }
    out
}

impl Makes {
    pub fn new(p: &Project) -> Makes {
        let mut out = Makes {
            all: Vec::new(),
            of: Vec::new(),
        };
        let w = words();
        for level in storeys(p) {
            let mut own: Vec<&Space> = p
                .arch
                .spaces
                .iter()
                .filter(|s| s.level == level.id)
                .collect();
            let wet = |s: &Space| matches!(s.kind, RoomKind::Bathroom | RoomKind::Toilet);
            own.sort_by(|a, b| {
                let key = |s: &Space| (s.open_sky.is_some(), wet(s));
                key(a)
                    .cmp(&key(b))
                    .then(cmp_ids(a.id.as_str(), b.id.as_str()))
            });
            for s in own {
                let base = under(p, s, level);
                let on = base.first().map_or("", |l| &l.key);
                let (name, mut layers) = match &s.open_sky {
                    Some(sky) => ("terrace", of_terrace(s, sky)),
                    None => {
                        let name = match (on, wet(s)) {
                            ("ground", false) => "floor_ground",
                            ("ground", true) => "floor_ground_wet",
                            ("raft", false) => "floor_raft",
                            ("raft", true) => "floor_raft_wet",
                            (_, false) => "floor",
                            (_, true) => "floor_wet",
                        };
                        (name, on_floor(p, s).0)
                    }
                };
                layers.extend(base);
                out.put(s.id.as_str(), "floor", w.told(name, &[]), layers);
            }
        }
        for r in &p.arch.roofs {
            out.put(
                r.id.as_str(),
                "roof",
                w.told("roof", &[]),
                of_the_roof(p, r),
            );
        }
        out
    }

    fn put(&mut self, id: &str, kind: &str, name: String, layers: Vec<Laid>) {
        let same = |m: &Make| m.name == name && m.layers == layers;
        let at = self.all.iter().position(same).unwrap_or_else(|| {
            let mark = words().mark(kind);
            let n = self
                .all
                .iter()
                .filter(|m| m.mark.starts_with(&mark))
                .count()
                + 1;
            self.all.push(Make {
                mark: format!("{mark}{n}"),
                name,
                layers,
            });
            self.all.len() - 1
        });
        self.of.push((id.to_string(), at));
    }

    pub fn of(&self, id: &str) -> Option<&Make> {
        let own = self.of.iter().find(|o| o.0 == id)?;
        self.all.get(own.1)
    }

    /// The list of them that stands beside a section.
    pub fn list(&self) -> Option<List> {
        let w = words();
        let one = |m: &Make| {
            let thick = |l: &Laid| match l.range {
                [0, 0] => String::new(),
                [a, b] if a == b => w.told("mm", &[("mm", a.to_string())]),
                [a, b] => w.told("mm", &[("mm", format!("{a}\u{2026}{b}"))]),
            };
            let layer = |l: &Laid| {
                format!("{} {}", w.layer(&l.key), thick(l))
                    .trim()
                    .to_string()
            };
            let layers: Vec<String> = m.layers.iter().map(layer).collect();
            let text = format!("{}: {}", m.name, layers.join(list_sep()));
            // Below on the picture is what lies below.
            let pieces = m
                .layers
                .iter()
                .rev()
                .filter(|l| l.mm > 0.0)
                .map(|l| (l.mm, l.fill));
            Sample::new(Some(m.mark.clone()), pieces.collect(), &text)
        };
        let all: Vec<Sample> = self.all.iter().map(one).collect();
        (!all.is_empty()).then(|| List::Walls(w.head("makes"), all))
    }
}
