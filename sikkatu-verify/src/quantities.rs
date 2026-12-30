// SPDX-License-Identifier: AGPL-3.0-or-later
//! The quantities of a release held against themselves and against the house (PR 5.5):
//! `quantity-mismatch`.
//!
//! The manifest says how much concrete, shuttering and steel the house takes and how large its
//! floors are. The schedules have to sum up to that; and while the release is of the house as it
//! stands, the house is measured once more, another way: the concrete along upright lines through
//! all of its parts together ([`crate::concrete`]), the floors by the area and the length of their
//! outline, the steel by what each position of the bars weighs.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use serde_json::{json, Value};
use sikkatu_geom::{Poly, Pt};
use sikkatu_ifc::Measured;
use sikkatu_model::catalog::flights;
use sikkatu_model::facade::type_of;
use sikkatu_model::program::{kind_data, UseClass};
use sikkatu_model::rebar::Rebar;
use sikkatu_model::units::poly;
use sikkatu_model::{Code, FootingKind, GrdId, Issue, Level, Node, Project, SecId, Space};

use crate::concrete::{Block, Concrete};

/// How far the concrete may be from the one measured here, a part of it: at a free end this count
/// takes a beam a little longer than it is.
const CONCRETE: f64 = 0.005;
/// The same for all else, whose files are rounded.
const REST: f64 = 0.002;

/// A schedule of the release: its columns by their keys, and its rows.
struct Read {
    keys: Vec<String>,
    rows: Vec<Vec<String>>,
}

impl Read {
    fn of(path: &Path) -> Option<Read> {
        let text = fs::read_to_string(path).ok()?;
        let text = text.trim_start_matches('\u{feff}');
        let head = text.lines().next()?;
        let mark = if head.contains(';') { ';' } else { ',' };
        let mut lines = text.lines().map(|l| cells(l, mark));
        Some(Read {
            keys: lines.next()?,
            rows: lines.collect(),
        })
    }

    fn at(&self, key: &str) -> Option<usize> {
        self.keys.iter().position(|k| k == key)
    }

    /// The numbers of a column in the rows that have something in the column `own`: a sum has not.
    fn sum(&self, key: &str, own: &str) -> Option<f64> {
        let (key, own) = (self.at(key)?, self.at(own)?);
        let of = self
            .rows
            .iter()
            .filter(|r| r.get(own).is_some_and(|c| !c.is_empty()));
        of.map(|r| number(r.get(key)?)).sum()
    }

    /// The numbers of a column in all rows but the last, which sums them up.
    fn before_last(&self, key: &str) -> Option<f64> {
        let key = self.at(key)?;
        let (_, rows) = self.rows.split_last()?;
        rows.iter().map(|r| number(r.get(key)?)).sum()
    }
}

/// A number as a schedule has it, by the signs of its language.
fn number(cell: &str) -> Option<f64> {
    cell.replace(',', ".").parse().ok()
}

/// The cells of a line of a CSV file; what stands in quotes is one cell.
fn cells(line: &str, mark: char) -> Vec<String> {
    let (mut out, mut quoted) = (vec![String::new()], false);
    let mut letters = line.chars().peekable();
    while let Some(c) = letters.next() {
        let last = out.last_mut().expect("a cell");
        match c {
            '"' if quoted && letters.peek() == Some(&'"') => {
                letters.next();
                last.push('"');
            }
            '"' => quoted = !quoted,
            c if c == mark && !quoted => out.push(String::new()),
            c => last.push(c),
        }
    }
    out
}

/// What of the quantities of the release in `dir` with the manifest `m` does not agree. `now` is
/// the house and its bars while the release is of these.
pub fn differences(dir: &Path, m: &Value, now: Option<(&Project, Option<&Rebar>)>) -> Vec<String> {
    let q = &m["quantities"];
    if q.is_null() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut hold = |what: &str, said: Option<f64>, found: Option<f64>, part: f64| {
        let near = match (said, found) {
            // The last digits are rounded one by one.
            (Some(a), Some(b)) => (a - b).abs() <= part * a.abs().max(b.abs()) + 0.1,
            // A house without a foundation has no bill of its concrete, here and there.
            (a, b) => a == b,
        };
        if !near {
            let text = |v: Option<f64>| v.map_or("-".to_string(), |v| format!("{v:.3}"));
            out.push(format!("{what} {} / {}", text(said), text(found)));
        }
    };
    let of = |name: &str| Read::of(&dir.join("schedules").join(format!("{name}.csv")));
    let sum = |name: &str, key: &str, own: &str| of(name).and_then(|t| t.sum(key, own));
    let said = |key: &str| q[key].as_f64();
    let concrete = said("concrete_m3");
    if concrete != Some(0.0) {
        let found = sum("concrete", "volume_m3", "count");
        hold("concrete.csv m3", concrete, found, REST);
        let found = sum("pours", "volume_m3", "pour");
        hold("pours.csv m3", concrete, found, REST);
        let found = sum("formwork", "area_m2", "count");
        hold("formwork.csv m2", said("formwork_m2"), found, REST);
    }
    if !q["steel_kg"].is_null() {
        let found = sum("rebar", "mass_kg", "pos");
        hold("rebar.csv kg", said("steel_kg"), found, REST);
        let all = q["steel"].as_array().into_iter().flatten();
        let all: f64 = all.filter_map(|s| s["kg"].as_f64()).sum();
        hold("steel kg", said("steel_kg"), Some(all), REST);
    }
    let floors: Vec<&Value> = q["areas"].as_array().into_iter().flatten().collect();
    let total = |key: &str| floors.iter().filter_map(|a| a[key].as_f64()).sum::<f64>();
    if !floors.is_empty() {
        for key in ["gfa_m2", "nufa_m2"] {
            let found = of("areas").and_then(|t| t.before_last(key));
            hold(&format!("areas.csv {key}"), Some(total(key)), found, REST);
        }
    }
    let Some((p, bars)) = now else {
        return out;
    };
    if concrete.is_some_and(|v| v > 0.0) {
        hold("concrete m3", concrete, Some(poured(p) / 1e9), CONCRETE);
    }
    let own = outlines(p);
    let gfa = own.values().map(|a| a[0]).sum::<f64>();
    let nufa = own.values().map(|a| a[1]).sum::<f64>();
    hold("gfa m2", Some(total("gfa_m2")), Some(gfa), REST);
    hold("nufa m2", Some(total("nufa_m2")), Some(nufa), REST);
    if let Some(r) = bars.filter(|_| !q["steel_kg"].is_null()) {
        let kg: f64 = r.positions.iter().map(|p| p.kg.0).sum();
        hold("bars kg", said("steel_kg"), Some(kg), REST);
    }
    out
}

/// What the parts of `model.ifc` say they are made of beside the quantities of the manifest `m`: the
/// concrete, and the steel where all the bars are in the file.
pub fn in_model(m: &Value, drawn: &Measured) -> Vec<String> {
    const APART: f64 = 0.001;
    let q = &m["quantities"];
    let mut out = Vec::new();
    let mut hold = |what: &str, said: Option<f64>, found: f64, less: f64| {
        let Some(said) = said else { return };
        if (said - found).abs() > APART * said.abs().max(found.abs()) + less {
            out.push(format!("{what} {said:.3} / {found:.3}"));
        }
    };
    // A house without a foundation has no bill of its concrete.
    hold(
        "model.ifc m3",
        q["concrete_m3"].as_f64(),
        drawn.concrete_m3,
        0.02,
    );
    if m["options"]["rebar"] == "full" && drawn.steel_kg > 0.0 {
        // Each position is rounded by itself.
        hold("model.ifc kg", q["steel_kg"].as_f64(), drawn.steel_kg, 5.0);
    }
    out
}

/// The finding for differences.
pub fn mismatch(differences: &[String]) -> Issue {
    let detail = [("detail", differences.join("; "))];
    Issue::new(Code::QuantityMismatch, Vec::new(), &detail)
        .with_data("differences", json!(differences))
}

/// How much concrete is poured for a house, mm3. The bars do not reach into the steps of a stair:
/// [`Concrete`] has none, and they are added here.
pub fn poured(p: &Project) -> f64 {
    let own = steps(p).iter().map(|s| s.1).sum::<f64>();
    Concrete::new(p).poured(&heads(p), &wall_feet(p)) + own
}

/// The same of the frame and the foundation alone.
pub(crate) fn framed(p: &Project) -> f64 {
    Concrete::frame(p).poured(&heads(p), &[])
}

/// The concrete of the steps of each stair over its flights, mm3.
pub(crate) fn steps(p: &Project) -> Vec<(&str, f64)> {
    let level = |id: &sikkatu_model::LvlId| p.levels.iter().find(|l| &l.id == id);
    let of = |s: &'_ sikkatu_model::Stair| {
        let (a, b) = (level(&s.from)?, level(&s.to)?);
        let high = b.elevation_mm.0 - a.elevation_mm.0;
        let one = high as f64 / f64::from(s.risers.max(1)) * s.tread_mm.0 as f64 / 2.0;
        let n: u32 = flights(s.kind, s.risers, high).iter().map(|n| n - 1).sum();
        Some(one * f64::from(n) * s.width_mm.0 as f64)
    };
    let all = p.arch.stairs.iter();
    all.filter_map(|s| Some((s.id.as_str(), of(s)?))).collect()
}

/// The heads of the piles in the caps.
fn heads(p: &Project) -> Vec<Block> {
    let size = |id: &SecId| {
        let s = p.lib.sections.iter().find(|s| &s.id == id);
        s.map_or([0.0; 2], |s| [s.b_mm.0 as f64, s.h_mm.0 as f64])
    };
    let of = |q: &sikkatu_model::Pile| {
        let ([b, h], head) = (size(&q.section), q.head_z_mm.0 as f64);
        let (x, y) = (q.x_mm.0 as f64, q.y_mm.0 as f64);
        let c = |u: f64, v: f64| [x + u * b / 2.0, y + v * h / 2.0];
        Block::Plan {
            contour: vec![c(-1.0, -1.0), c(1.0, -1.0), c(1.0, 1.0), c(-1.0, 1.0)],
            holes: Vec::new(),
            z: [head - q.length_mm.0 as f64, head],
        }
    };
    p.structure.piles.iter().map(of).collect()
}

/// The walls of the lowest storey where they go down to the grade beams under them.
fn wall_feet(p: &Project) -> Vec<Block> {
    let axis = |id: &GrdId| {
        let g = p.grid.iter().find(|g| &g.id == id);
        g.map_or(0, |g| g.pos_mm.0)
    };
    let node = |n: &Node| [axis(&n.x), axis(&n.y)];
    let Some(low) = p.levels.iter().min_by_key(|l| l.elevation_mm.0) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for w in p.arch.walls.iter().filter(|w| w.level == low.id) {
        let Some(ty) = type_of(p, w) else { continue };
        let (a, b) = ([w.a.0 .0, w.a.1 .0], [w.b.0 .0, w.b.1 .0]);
        let k = usize::from(a[0] == b[0]);
        for f in p
            .structure
            .footings
            .iter()
            .filter(|f| f.kind == FootingKind::GradeBeam)
        {
            let (Some(c), Some(d)) = (f.a.as_ref().map(node), f.b.as_ref().map(node)) else {
                continue;
            };
            if c[1 - k] != d[1 - k] || c[1 - k] != a[1 - k] || a[1 - k] != b[1 - k] {
                continue;
            }
            let from = a[k].min(b[k]).max(c[k].min(d[k])) as f64;
            let to = a[k].max(b[k]).min(c[k].max(d[k])) as f64;
            if from >= to {
                continue;
            }
            // The rooms are on the left of the way from `a` to `b`.
            let [inside, outside] = ty.faces();
            let (less, more) = match (a[k] < b[k]) == (k == 0) {
                true => (outside, inside),
                false => (inside, outside),
            };
            let line = a[1 - k] as f64;
            let at = |u: f64, v: f64| if k == 0 { [u, v] } else { [v, u] };
            out.push(Block::Plan {
                contour: vec![
                    at(from, line - less),
                    at(to, line - less),
                    at(to, line + more),
                    at(from, line + more),
                ],
                holes: Vec::new(),
                z: [f.top_z_mm.0 as f64, low.elevation_mm.0 as f64],
            });
        }
    }
    out
}

/// The floor of every storey within the outer faces of its walls, and its rooms, m2.
fn outlines(p: &Project) -> BTreeMap<&str, [f64; 2]> {
    let one = |l: &Level| -> [f64; 2] {
        let closed = |s: &&Space| s.level == l.id && kind_data(s.kind).use_class != UseClass::Open;
        let rooms: Vec<&Space> = p.arch.spaces.iter().filter(closed).collect();
        let nufa = rooms.iter().map(|s| s.net_area_m2.0).sum();
        let walls = p
            .arch
            .walls
            .iter()
            .filter(|w| w.level == l.id && w.external);
        let out = walls.filter_map(|w| Some(type_of(p, w)?.out_mm())).max();
        let out = out.unwrap_or(0) as f64;
        let all: Vec<Poly> = rooms.iter().map(|s| poly(&s.contour)).collect();
        // An outline of right angles moved out by `d` grows by its length times that, and by a
        // square for every corner it has more outwards than inwards.
        let area: f64 = all.iter().map(|q| q.area() as f64).sum();
        let sides: Vec<(usize, Pt, Pt)> = all
            .iter()
            .enumerate()
            .flat_map(|(i, q)| q.sides().map(move |(a, b)| (i, a, b)))
            .collect();
        let long = |a: Pt, b: Pt| ((a.x - b.x).abs() + (a.y - b.y).abs()) as f64;
        let mut round: f64 = sides.iter().map(|s| long(s.1, s.2)).sum();
        // What two rooms share is no outline; each of the two has it.
        for (i, a, b) in &sides {
            for (_, c, d) in sides.iter().filter(|s| s.0 != *i) {
                let along = |p: &Pt, on_x: bool| if on_x { p.x } else { p.y };
                for on_x in [true, false] {
                    let line = |p: &Pt| along(p, !on_x);
                    if line(a) == line(b) && line(b) == line(c) && line(c) == line(d) {
                        let ends = |p: &Pt, q: &Pt| {
                            let (u, v) = (along(p, on_x), along(q, on_x));
                            (u.min(v), u.max(v))
                        };
                        let (u, v) = (ends(a, b), ends(c, d));
                        round -= (u.1.min(v.1) - u.0.max(v.0)).max(0) as f64;
                    }
                }
            }
        }
        let points: BTreeSet<(i64, i64)> = sides.iter().map(|s| (s.1.x, s.1.y)).collect();
        let corner = |(x, y): &(i64, i64)| -> i32 {
            let near = [(-1, -1), (1, -1), (1, 1), (-1, 1)];
            let taken = near.iter().filter(|(u, v)| {
                let at = Pt::new(x + u, y + v);
                all.iter().any(|q| q.contains(at))
            });
            match taken.count() {
                1 => 1,
                3 => -1,
                _ => 0,
            }
        };
        let corners: i32 = points.iter().map(corner).sum();
        let gfa = area + round * out + f64::from(corners) * out * out;
        [gfa / 1e6, nufa]
    };
    p.levels.iter().map(|l| (l.id.as_str(), one(l))).collect()
}
