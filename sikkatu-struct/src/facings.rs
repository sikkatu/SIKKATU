// SPDX-License-Identifier: AGPL-3.0-or-later
//! Where the weight of a facing that stands by itself comes down (PR 4.9).
//!
//! A wall of facing bricks goes up in front of the frame from the foundation to the roof and is
//! only tied to the wall behind it: no floor carries it. So the bricks of every storey bear on
//! those of the storey below, and all of them on the foundation, beside the beam under the wall.
//! Where the storey below has no outside wall in the same line, or a floor goes out past the wall
//! between the two, the facing rests on that floor. Over an opening too wide for a steel angle (`facing_span_mm` of `data/walls.json`)
//! it hangs on the beam over that opening, with all that is above.
//!
//! The first estimate of what comes to the columns ([`crate::loads`]) and the loads of the
//! analysis ([`crate::cases`]) take it from here.

use sikkatu_model::catalog::wall_data;
use sikkatu_model::facade::{skins, ways, Skin};
use sikkatu_model::{Level, Project};

use crate::map::G;

/// A stretch of a line with what lies on it, kN/m at its two ends; mm along the axis of the
/// house the line is parallel to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Run {
    pub from: f64,
    pub to: f64,
    pub q: [f64; 2],
}

impl Run {
    fn at(&self, t: f64) -> f64 {
        self.q[0] + (self.q[1] - self.q[0]) * (t - self.from) / (self.to - self.from)
    }

    pub fn kn(&self) -> f64 {
        (self.q[0] + self.q[1]) / 2.0 * (self.to - self.from) / 1000.0
    }

    /// The part of it between `lo` and `hi`.
    fn part(&self, lo: f64, hi: f64) -> Option<Run> {
        let (from, to) = (self.from.max(lo), self.to.min(hi));
        (to - from > 0.5).then(|| Run {
            from,
            to,
            q: [self.at(from), self.at(to)],
        })
    }
}

/// The facing of a wall, or a part of it, where it comes down.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Rest {
    /// The wall it is in front of.
    pub wall: String,
    /// The floor it rests on, by the storeys from the lowest up: 0 is the foundation, and as many
    /// as there are storeys the roof over the highest.
    pub floor: usize,
    pub along_x: bool,
    /// The axis of the wall.
    pub pos: i64,
    /// In their order along the axis of the house.
    pub runs: Vec<Run>,
    /// How far from the axis its middle is, along the other axis of the house.
    pub out: f64,
}

/// The lines the facings stand in: parallel to X or not, the axis, the side the outside is on.
type Line = (bool, i64, bool);

struct Leaf<'a> {
    skin: Skin<'a>,
    storey: usize,
    line: Line,
}

impl Leaf<'_> {
    /// From along the wall to along the axis of the house.
    fn global(&self, t: f64) -> f64 {
        let w = self.skin.wall;
        let (a, b) = match self.line.0 {
            true => (w.a.0 .0, w.b.0 .0),
            false => (w.a.1 .0, w.b.1 .0),
        };
        a as f64 + if a <= b { t } else { -t }
    }

    fn ends(&self) -> [f64; 2] {
        let (a, b) = (self.global(self.skin.from_mm), self.global(self.skin.to_mm));
        [a.min(b), a.max(b)]
    }

    /// The openings no angle spans, along the axis of the house.
    fn wide(&self) -> Vec<[f64; 2]> {
        let span = wall_data().facing_span_mm as f64;
        let wide = self.skin.holes.iter().filter(|h| h[1] - h[0] > span);
        wide.map(|h| {
            let (a, b) = (self.global(h[0]), self.global(h[1]));
            [a.min(b), a.max(b)]
        })
        .collect()
    }

    /// Where a floor goes out over it, along the axis of the house: nothing stands on it there.
    fn roofed(&self) -> Vec<[f64; 2]> {
        let of = |o: &[f64; 3]| {
            let (a, b) = (self.global(o[0]), self.global(o[1]));
            [a.min(b), a.max(b)]
        };
        self.skin.over.iter().map(of).collect()
    }

    /// What of it comes to its foot, and what hangs over its wide openings; `q` is the weight of
    /// a millimetre of its height, kN/m.
    fn weight(&self, q: f64) -> (Vec<Run>, Vec<Run>) {
        let s = &self.skin;
        let span = wall_data().facing_span_mm as f64;
        let mut at = s.breaks();
        at.extend(s.holes.iter().flat_map(|h| [h[0], h[1]]));
        at.retain(|t| (s.from_mm..=s.to_mm).contains(t));
        at.sort_by(f64::total_cmp);
        at.dedup();
        let (mut down, mut hung) = (Vec::new(), Vec::new());
        for w in at.windows(2).filter(|w| w[1] - w[0] > 0.5) {
            let mid = (w[0] + w[1]) / 2.0;
            let here = || s.holes.iter().filter(|h| h[0] < mid && mid < h[1]);
            // The top of a gable may come down into the head of a window beside it.
            let clear = |t: f64, from: f64| {
                let top = s.top_near(t, mid);
                let holes = here().map(|h| (h[3].min(top) - h[2].max(from)).max(0.0));
                (top - from - holes.sum::<f64>()).max(0.0)
            };
            let wide = here().filter(|h| h[1] - h[0] > span);
            let head = wide.map(|h| h[3]).reduce(f64::max);
            let over = |t: f64| head.map_or(0.0, |z| clear(t, z));
            let run = |f: &dyn Fn(f64) -> f64| {
                let (a, b) = (self.global(w[0]), self.global(w[1]));
                let (qa, qb) = (f(w[0]) * q, f(w[1]) * q);
                match a <= b {
                    true => Run {
                        from: a,
                        to: b,
                        q: [qa, qb],
                    },
                    false => Run {
                        from: b,
                        to: a,
                        q: [qb, qa],
                    },
                }
            };
            down.push(run(&|t| clear(t, s.foot_mm) - over(t)));
            if head.is_some() {
                hung.push(run(&over));
            }
        }
        let some = |v: Vec<Run>| -> Vec<Run> { v.into_iter().filter(|r| r.kn() > 0.0).collect() };
        (some(down), some(hung))
    }
}

/// The parts of `runs` inside the stretches `of`, and the parts outside them.
fn split(runs: &[Run], of: &[[f64; 2]]) -> (Vec<Run>, Vec<Run>) {
    let (mut inside, mut outside) = (Vec::new(), Vec::new());
    let mut of = of.to_vec();
    of.sort_by(|a, b| a[0].total_cmp(&b[0]));
    for r in runs {
        let mut at = r.from;
        for [lo, hi] in &of {
            if *hi <= at {
                continue;
            }
            outside.extend(r.part(at, *lo));
            inside.extend(r.part(lo.max(at), *hi));
            at = at.max(*hi);
        }
        outside.extend(r.part(at, r.to));
    }
    (inside, outside)
}

/// Whether the facing of each storey has a support of its own on the floor under it: where a wall
/// of bricks from the support under it would be higher than one may stand without a joint
/// (`facing_height_mm` of `data/walls.json`), by the tops of the storeys.
fn supported(p: &Project, levels: &[Level]) -> Vec<bool> {
    let most = wall_data().facing_height_mm;
    let mut from = sikkatu_model::facade::foundation_top(p);
    let mut out = Vec::new();
    for l in levels {
        let (low, high) = (l.elevation_mm.0, l.elevation_mm.0 + l.height_mm.0);
        let base = *from.get_or_insert(low);
        let own = high - base > most && base < low;
        if own {
            from = Some(low);
        }
        out.push(own);
    }
    out
}

/// The storeys over whose floor the facing of `p` has a support of its own, by their names.
pub fn facing_floors(p: &Project) -> Vec<String> {
    let mut levels: Vec<Level> = p.levels.clone();
    levels.sort_by_key(|l| (l.elevation_mm.0, l.id.number()));
    let own = supported(p, &levels);
    let on = levels
        .iter()
        .zip(own)
        .enumerate()
        .filter(|(_, (_, own))| *own);
    // The beam is over the storey below.
    on.filter_map(|(k, _)| Some(levels.get(k.checked_sub(1)?)?.name.clone()))
        .collect()
}

/// Where the facings of `p` come down; `levels` from the lowest up.
pub(crate) fn rests(p: &Project, levels: &[Level]) -> Vec<Rest> {
    let mut leaves: Vec<Leaf> = Vec::new();
    for skin in skins(p).into_iter().filter(|s| s.layer.stands) {
        let w = skin.wall;
        let storey = levels.iter().position(|l| l.id == w.level);
        let (Some(storey), Some((along, out))) = (storey, ways(w)) else {
            continue;
        };
        let line = match along[0].abs() > 0.5 {
            true => (true, w.a.1 .0, out[1] > 0.0),
            false => (false, w.a.0 .0, out[0] > 0.0),
        };
        leaves.push(Leaf { skin, storey, line });
    }
    let own = supported(p, levels);
    let mut all = Vec::new();
    for leaf in &leaves {
        let s = &leaf.skin;
        let m = s.layer.material.as_ref();
        let m = m.and_then(|id| p.lib.materials.iter().find(|m| &m.id == id));
        let density = m.map_or(0.0, |m| m.density_kg_m3.0);
        let thick = s.out[1] - s.out[0];
        let middle = (s.out[0] + s.out[1]) / 2.0;
        let mut put = |floor: usize, mut runs: Vec<Run>| {
            // A wall may go the other way.
            runs.sort_by(|a, b| a.from.total_cmp(&b.from));
            if !runs.is_empty() {
                all.push(Rest {
                    wall: s.wall.id.to_string(),
                    floor,
                    along_x: leaf.line.0,
                    pos: leaf.line.1,
                    runs,
                    out: if leaf.line.2 { middle } else { -middle },
                });
            }
        };
        let (mut runs, hung) = leaf.weight(density * G * 1e-12 * thick * 1000.0);
        put(leaf.storey + 1, hung);
        // The lowest floor it does not go past.
        let floor = (0..=leaf.storey).rev().find(|k| own[*k]).unwrap_or(0);
        for below in (floor..leaf.storey).rev() {
            let under = || {
                leaves
                    .iter()
                    .filter(|u| u.storey == below && u.line == leaf.line)
            };
            let (on, off) = split(&runs, &under().map(Leaf::ends).collect::<Vec<_>>());
            let wide: Vec<[f64; 2]> = under().flat_map(Leaf::wide).collect();
            let (over, on) = split(&on, &wide);
            let roofed: Vec<[f64; 2]> = under().flat_map(Leaf::roofed).collect();
            let (floor, on) = split(&on, &roofed);
            put(below + 1, [off, over, floor].concat());
            runs = on;
        }
        put(floor, runs);
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use sikkatu_model::walls::{lay, made, Facing, FacingSaid, WallsSaid};
    use sikkatu_model::{Mm, Origin, Source};

    /// `house-a` with a facing of bricks 120 mm thick.
    fn faced() -> Project {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../tests/fixtures/house-a/project.json"
        );
        let text = std::fs::read_to_string(path).unwrap();
        let mut p = sikkatu_model::from_json_str(&text).unwrap();
        p.design_settings.wall_layers = Some(WallsSaid {
            outer: None,
            inner: None,
            insulation: None,
            gap_mm: None,
            facing: Some(FacingSaid {
                of: Facing::Brick,
                thickness_mm: None,
                kg_m2: None,
                frame: None,
            }),
            source: Source::Assumption {
                reason: "test".into(),
            },
        });
        let m = made(&p);
        lay(&mut p, &m, &Origin::new(1, "walls.set"));
        p
    }

    fn sorted(p: &Project) -> Vec<Level> {
        let mut levels = p.levels.clone();
        levels.sort_by_key(|l| l.elevation_mm.0);
        levels
    }

    /// The bricks of the house by hand: 0.12 m of 1800 kg/m³.
    fn weighs(p: &Project) -> f64 {
        let all = skins(p);
        let of = all.iter().filter(|s| s.layer.stands);
        of.map(|s| s.area() * 1e-6 * 0.12 * 1800.0 * G / 1000.0)
            .sum()
    }

    fn kn(all: &[Rest], floor: usize) -> f64 {
        let on = all.iter().filter(|r| r.floor == floor);
        on.flat_map(|r| &r.runs).map(Run::kn).sum()
    }

    /// A house of two storeys: all of its bricks stand on the foundation, those of the upper
    /// storey on those of the lower one, and none is lost.
    #[test]
    fn bricks_stand_on_the_foundation() {
        let p = faced();
        let all = rests(&p, &sorted(&p));
        let hand = weighs(&p);
        assert!(hand > 100.0);
        assert!(
            (kn(&all, 0) - hand).abs() < 1e-3 * hand,
            "{} {hand}",
            kn(&all, 0)
        );
        assert!(all.iter().all(|r| r.floor == 0), "{all:?}");
        for r in &all {
            assert!(
                r.runs.windows(2).all(|w| w[0].to <= w[1].from + 0.5),
                "{r:?}"
            );
        }
        // The columns come 150 mm out: 40 of air before them and the middle of the bricks.
        assert!(all.iter().all(|r| r.out.abs() == 250.0), "{all:?}");
        assert!(facing_floors(&p).is_empty());
    }

    /// Bricks higher than 9 m get a support on a floor: the storeys from there on stand on it.
    #[test]
    fn high_bricks_stand_on_a_floor_too() {
        let mut p = faced();
        let levels = sorted(&p);
        for (k, l) in levels.iter().enumerate() {
            let own = p.levels.iter_mut().find(|x| x.id == l.id).unwrap();
            (own.elevation_mm, own.height_mm) = (Mm(5000 * k as i64), Mm(5000));
        }
        for w in &mut p.arch.walls {
            w.height_mm = Mm(5000);
        }
        let levels = sorted(&p);
        let all = rests(&p, &levels);
        let hand = weighs(&p);
        assert!((kn(&all, 0) + kn(&all, 1) - hand).abs() < 1e-3 * hand);
        assert!(kn(&all, 1) > 0.4 * hand, "{} of {hand}", kn(&all, 1));
        assert_eq!(facing_floors(&p), [levels[0].name.clone()]);
    }

    /// Over an opening of 3.2 m the bricks hang on the beam of their storey, with those of the
    /// storey above; over one of 2 m an angle holds them and all goes down beside it.
    #[test]
    fn bricks_over_a_wide_opening_hang_on_the_beam() {
        let p = faced();
        let levels = sorted(&p);
        let low = p.arch.walls.iter().find(|w| {
            let wide = w.external && w.level == levels[0].id && w.length() >= 3600.0;
            let over =
                p.arch.walls.iter().any(|v| {
                    v.external && v.level == levels[1].id && v.a.1 == w.a.1 && v.b.1 == w.b.1
                });
            wide && over && w.a.1 == w.b.1
        });
        let Some(low) = low.cloned() else {
            panic!("house-a has no long wall along X on both storeys");
        };
        let with = |mm: i64| -> (f64, f64) {
            let mut p = p.clone();
            p.arch.openings.retain(|o| o.host != low.id);
            let mut o = p.arch.openings[0].clone();
            o.host = low.id.clone();
            (o.offset_mm, o.width_mm) = (Mm(200), Mm(mm));
            (o.sill_mm, o.head_mm) = (Mm(0), Mm(2400));
            p.arch.openings.push(o);
            let all = rests(&p, &levels);
            let whole = weighs(&p);
            let (base, hung) = (kn(&all, 0), kn(&all, 1));
            assert!((base + hung - whole).abs() < 1e-3 * whole);
            (base, hung)
        };
        assert_eq!(with(2000).1, 0.0);
        let (_, hung) = with(3200);
        // Over the opening: 0.7 m of its own storey and the whole of the storey above, less
        // its windows there: at the least the first, at the most both.
        let one = 3.2 * 0.12 * 1.8 * G;
        assert!(hung > 0.6 * one && hung < 3.9 * one, "{hung} {one}");
    }
}
