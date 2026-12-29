// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the terraces on the roofs of a house take beside the concrete of the slab and the parapet:
//! every layer from the slab up, and what is fitted there. It is what the drawings of the terraces
//! show ([`crate::rafters::terrace`]), in their words.

use sikkatu_model::terrace::{self, terrace_rules};
use sikkatu_model::units::poly;
use sikkatu_model::{DrainKind, Level, Project, Space};

use super::frame::{M2, M3};
use super::table::{Cell, Table, Unit};
use crate::rafters::terrace::{decks, words, Deck, Edge, Vars};

/// A layer of a terrace, or a thing that is fitted there.
#[derive(Clone, Debug)]
pub struct Laid<'p> {
    pub room: &'p Space,
    pub level: &'p Level,
    /// Its place among the layers and the things of a terrace.
    pub at: usize,
    pub name: String,
    /// How thick it is where it is the thinnest and the thickest.
    pub mm: Option<[i64; 2]>,
    /// It comes in boards or in rolls of that thickness, and is not mixed.
    pub sheet: bool,
    pub m2: Option<f64>,
    pub m3: Option<f64>,
    pub m: Option<f64>,
    pub n: Option<usize>,
}

/// A side of the floor of a terrace between the faces of the walls and the parapets round it.
struct Side {
    long_mm: f64,
    /// How far the waterproofing goes up there over where it lies on the floor, on average.
    up_mm: f64,
    parapet: bool,
}

fn sides(d: &Deck) -> Vec<Side> {
    let contour = poly(&d.space.contour).to_ccw();
    let ring: Vec<[f64; 2]> = (contour.points().iter())
        .map(|q| [q.x as f64, q.y as f64])
        .collect();
    let n = ring.len();
    let of = |i: usize| -> ([f64; 2], [f64; 2]) { (ring[i % n], ring[(i + 1) % n]) };
    let edge = |i: usize| -> Option<(&Edge, bool)> {
        let (a, b) = of(i);
        let along_x = a[1] == b[1];
        let k = usize::from(!along_x);
        let on = |e: &&Edge| {
            let common = e.hi.min(a[k].max(b[k])) - e.lo.max(a[k].min(b[k]));
            e.along_x == along_x && (e.at - a[1 - k]).abs() < 0.5 && common > 1.0
        };
        let far = |a: &&Edge, b: &&Edge| a.near.total_cmp(&b.near);
        let walls = d.walls.iter().filter(on).max_by(far);
        let parapets = d.parapets.iter().filter(on).max_by(far);
        walls.map(|e| (e, false)).or(parapets.map(|e| (e, true)))
    };
    let near = |i: usize| edge(i % n).map_or(0.0, |e| e.0.near);
    let one = |i: usize| {
        let (a, b) = of(i);
        let long = (b[0] - a[0]).abs() + (b[1] - a[1]).abs();
        // In a corner that goes in the side beside it takes a little off, round one that goes out
        // it goes on.
        let turn = |i: usize| {
            let ((p, q), (_, r)) = (of(i % n), of((i + 1) % n));
            let cross = (q[0] - p[0]) * (r[1] - q[1]) - (q[1] - p[1]) * (r[0] - q[0]);
            cross.signum()
        };
        let long = long - turn(i + n - 1) * near(i + n - 1) - turn(i) * near(i + 1);
        // Along its face, by steps of 100 mm.
        let steps = (long / 100.0).ceil().max(1.0) as usize;
        let to = [(b[0] - a[0]).signum(), (b[1] - a[1]).signum()];
        let off = near(i) + 1.0;
        let sum: f64 = (0..steps)
            .map(|s| {
                let u = (s as f64 + 0.5) * long / steps as f64 + near(i + n - 1);
                let q = [
                    a[0] + to[0] * u - to[1] * off,
                    a[1] + to[1] * u + to[0] * off,
                ];
                d.paved(q) - d.wet(q)
            })
            .sum();
        Side {
            long_mm: long.max(0.0),
            up_mm: sum / steps as f64 + terrace_rules().upstand.mm as f64,
            parapet: edge(i).is_some_and(|e| e.1),
        }
    };
    (0..n).map(one).collect()
}

/// What all terraces of a house take, one after another.
pub fn laid(p: &Project) -> Vec<Laid<'_>> {
    let r = terrace_rules();
    let w = words();
    let told = |k: &str, vars: Vars| -> String {
        let [a, b] = w.told(k, vars);
        let all = [a, b].into_iter().filter(|s| !s.is_empty());
        all.collect::<Vec<_>>().join(", ")
    };
    let mut out: Vec<Laid> = Vec::new();
    for d in decks(p) {
        let sides = sides(&d);
        let m2 = d.space.net_area_m2.0;
        let mut at = 0;
        let mut put = |name: String, mm, sheet, [m2, m3, m]: [Option<f64>; 3], n| {
            out.push(Laid {
                room: d.space,
                level: d.level,
                at,
                name,
                mm,
                sheet,
                m2,
                m3,
                m,
                n,
            });
            at += 1;
        };
        for l in &d.laid.layers {
            // By the square metre it is as thick as the falls make it on average.
            let deep = match l.key {
                "falls" => Some(l.mm[0] as f64 + d.falls.mean_mm),
                "insulation" | "concrete" => Some(l.mm[0] as f64),
                _ => None,
            };
            let up = |s: &Side| s.long_mm * s.up_mm / M2;
            let area = match l.key {
                "membrane" => m2 + sides.iter().map(up).sum::<f64>(),
                _ => m2,
            };
            let mut mm = l.mm;
            mm.sort_unstable();
            let m3 = deep.map(|mm| m2 * mm / 1000.0);
            let sheet = !matches!(l.key, "falls" | "concrete");
            let of = [Some(area), m3, None];
            put(w.layer(l.key), Some(mm), sheet, of, None);
        }
        let on = terrace::on_parapet_mm(d.sky);
        if on > 0 {
            // From the slab to the upper end of the waterproofing.
            let high = d.laid.mm + r.upstand.mm;
            let own = sides.iter().filter(|s| s.parapet);
            let mm2 = own.map(|s| s.long_mm).sum::<f64>() * high as f64;
            let vars = [("mm", on.to_string())];
            let of = [Some(mm2 / M2), Some(mm2 * on as f64 / M3), None];
            put(told("parapet_wool", &vars), Some([on; 2]), true, of, None);
        }
        let round = sides.iter().map(|s| s.long_mm).sum::<f64>() / 1000.0;
        put(
            told("bar", &[]),
            None,
            false,
            [None, None, Some(round)],
            None,
        );
        let caps: f64 = d.parapets.iter().map(|e| e.hi - e.lo).sum();
        let vars = [("pct", sikkatu_model::lang::num(r.cap.fall_pct))];
        let of = [None, None, Some(caps / 1000.0)];
        put(told("cap", &vars), None, false, of, None);
        for kind in [DrainKind::Gully, DrainKind::Spout, DrainKind::Overflow] {
            let n = d.drains(kind).count();
            if n > 0 {
                put(w.drain(kind), None, false, [None; 3], Some(n));
            }
        }
        let doors = d.doors();
        if !doors.is_empty() {
            let wide: i64 = doors.iter().map(|(_, o)| o.width_mm.0).sum();
            let vars = [("mm", r.door.grate_mm.to_string())];
            let of = [None, None, Some(wide as f64 / 1000.0)];
            put(told("grate", &vars), None, false, of, Some(doors.len()));
        }
    }
    out
}

/// How thick a layer is, in words.
pub fn thick([a, b]: [i64; 2]) -> String {
    match a == b {
        true => a.to_string(),
        false => format!("{a}\u{2013}{b}"),
    }
}

/// `terraces`: what lies on every terrace on a roof, from its slab up, and what is fitted there.
pub fn terraces(p: &Project) -> Table {
    let mut t = Table::new(
        "terraces",
        &[
            "room",
            "name",
            "level",
            "layer",
            "thickness_mm",
            "area_m2",
            "volume_m3",
            "long_m",
            "count",
        ],
    );
    for l in laid(p) {
        let real = |v: Option<f64>, u| v.map_or(Cell::None, |v| Cell::Real(v, u));
        t.put(vec![
            Cell::text(l.room.id.as_str()),
            Cell::text(&l.room.name),
            Cell::text(&l.level.name),
            Cell::text(&l.name),
            l.mm.map_or(Cell::None, |mm| Cell::text(thick(mm))),
            real(l.m2, Unit::M2),
            real(l.m3, Unit::M3),
            real(l.m, Unit::M),
            l.n.map_or(Cell::None, Cell::whole),
        ]);
    }
    t
}
