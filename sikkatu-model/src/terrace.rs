// SPDX-License-Identifier: AGPL-3.0-or-later
//! A terrace on the roof of the storey below (PR 5.7): a room of the upper storey with nothing
//! over it ([`crate::OpenSky`]). It is a roof people walk on, so it has what a roof has, falls,
//! waterproofing and drains, and what a floor has, a paving and a guard.
//!
//! * Its open sides have a parapet: an outside wall of concrete poured in one with the slab,
//!   `parapet.over_mm` above the paving. The facing of the wall under it goes on over it.
//! * All that lies on the slab ([`Buildup`]) and the sill of the door come under the floor of the
//!   rooms beside it, so the slab lies lower than their floor ([`drop_mm`]).
//! * The screed rises alike to every side from each drain. Seen from above its lowest lines leave
//!   the drains at 45 degrees; it is thickest where the nearest drain is the farthest.
//! * When leaves stop the drains the water rises to the overflow and a little over its foot
//!   ([`water_mm`]).
//!
//! The numbers are in `data/terrace.json`; the generator of plans, the frame, the loads, the
//! drawings and the checks read them here.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::Deserialize;
use sikkatu_geom::{Location, Poly, Pt};

use crate::units::poly;
use crate::{Drain, DrainKind, Level, OpenSky, Paving, Project, Space, Wall};

/// Where a number comes from: a document of the file and its clause.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct From {
    pub doc: String,
    pub clause: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Document {
    pub doc: String,
    pub edition: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Parapet {
    pub over_mm: i64,
    pub thickness_mm: i64,
    pub source: From,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Room {
    pub least: i64,
    pub source: From,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Screed {
    pub on_slab: i64,
    pub on_insulation: i64,
    pub source: From,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Wool {
    pub mm: i64,
    /// The same on the inner face of the parapet, under the waterproofing.
    pub parapet_mm: i64,
    pub kg_m3: f64,
    pub source: From,
}

/// A layer of one thickness.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Even {
    pub mm: i64,
    pub kg_m2: f64,
}

/// What people walk on, with the mortar, the supports or the joists under it.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PavingData {
    pub mm: i64,
    pub kg_m2: f64,
    /// Water runs under it over a mat.
    pub mat: bool,
    /// Level, whatever is under it.
    pub level: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Drains {
    /// So many gullies at the least.
    pub least: usize,
    /// One opening through the parapet for so much of the roof.
    pub each_m2: f64,
    pub from_parapet_mm: i64,
    pub bore_mm: i64,
    pub source: From,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Overflow {
    /// How much higher than the lowest drain its foot is.
    pub over_mm: i64,
    pub high_mm: i64,
    pub wide_mm: i64,
    /// How high the water stands in it while it runs.
    pub head_mm: i64,
    /// The factor that makes a design load of the weight of that water.
    pub gamma_f: f64,
    pub source: From,
}

/// How far the waterproofing goes up the walls and the parapet over the paving.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Upstand {
    pub mm: i64,
    pub source: From,
}

/// The cap of the parapet: past its faces, and lower towards the terrace.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cap {
    pub over_mm: i64,
    pub fall_pct: f64,
    pub source: From,
}

/// The channel with a grating before the door, that lets its sill be low.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DoorData {
    pub grate_mm: i64,
    pub source: From,
}

/// Round a gully the waterproofing lies lower.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Round {
    pub within_mm: i64,
    pub lower_mm: i64,
    pub source: From,
}

/// Where the screed is parted.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Joints {
    pub each_mm: i64,
    pub wide_mm: i64,
    pub source: From,
}

/// `data/terrace.json`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TerraceRules {
    #[allow(dead_code)]
    note: String,
    pub documents: BTreeMap<String, Document>,
    pub parapet: Parapet,
    /// How high the rooms under a terrace are at the least.
    pub room_mm: Room,
    /// The paving is so much under the sill of the door.
    pub sill_mm: i64,
    /// What lies on the slabs of the rooms.
    pub floor_mm: i64,
    pub fall_pct: f64,
    pub screed_mm: Screed,
    pub insulation: Wool,
    pub barrier: Even,
    pub membrane: Even,
    pub mat: Even,
    pub screed_kg_m3: f64,
    pub paving: BTreeMap<Paving, PavingData>,
    pub drains: Drains,
    pub upstand: Upstand,
    pub cap: Cap,
    pub door: DoorData,
    pub gully: Round,
    pub joints: Joints,
    /// The wedge in the corner under the waterproofing.
    pub cant_mm: i64,
    /// The tiles that lie on supports.
    pub tile_mm: i64,
    pub overflow: Overflow,
}

pub fn terrace_rules() -> &'static TerraceRules {
    static R: OnceLock<TerraceRules> = OnceLock::new();
    R.get_or_init(|| {
        serde_json::from_str(include_str!("../../data/terrace.json"))
            .unwrap_or_else(|e| panic!("data/terrace.json: {e}"))
    })
}

/// The terraces on the roofs of a house, with what makes them roofs.
pub fn terraces(p: &Project) -> impl Iterator<Item = (&Space, &OpenSky)> {
    let all = p.arch.spaces.iter();
    all.filter_map(|s| Some((s, s.open_sky.as_ref()?)))
}

/// The terrace the wall `w` is the parapet of: an outside wall with the terrace on its left, where
/// the inside of an outside wall is.
pub fn parapet_of<'a>(p: &'a Project, w: &Wall) -> Option<&'a Space> {
    if !w.external {
        return None;
    }
    let (a, b) = ((w.a.0 .0, w.a.1 .0), (w.b.0 .0, w.b.1 .0));
    let (dx, dy) = ((b.0 - a.0).signum(), (b.1 - a.1).signum());
    // A little to the left of its middle.
    let q = Pt::new((a.0 + b.0) / 2 - 10 * dy, (a.1 + b.1) / 2 + 10 * dx);
    let on = |s: &&Space| s.level == w.level && s.open_sky.is_some();
    p.arch
        .spaces
        .iter()
        .filter(on)
        .find(|s| poly(&s.contour).locate(q) == Location::Inside)
}

/// A layer on the slab of a terrace, from the slab up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Laid {
    /// Its name among the layers of the loads.
    pub key: &'static str,
    /// How thick it is where the falls begin and where they end.
    pub mm: [i64; 2],
    /// By the square metre, where the screed is as thick as it is on average.
    pub kg_m2: f64,
}

/// All that lies on the slab of a terrace.
#[derive(Clone, Debug, PartialEq)]
pub struct Buildup {
    pub layers: Vec<Laid>,
    /// From the slab to the top of the paving at its highest.
    pub mm: i64,
}

impl Buildup {
    pub fn kg_m2(&self) -> f64 {
        self.layers.iter().map(|l| l.kg_m2).sum()
    }

    /// The waterproofing over the slab where the falls have risen `rise_mm`.
    pub fn wet_mm(&self, rise_mm: i64) -> i64 {
        let till = self.layers.iter().position(|l| l.key == "membrane");
        let under = &self.layers[..=till.unwrap_or(0)];
        under.iter().map(|l| l.mm[0]).sum::<i64>() + rise_mm
    }
}

/// How far a point is from the nearest of the drains the falls go to, by the longer of the two ways
/// along x and along y.
fn away(low: &[(i64, i64)], q: (i64, i64)) -> i64 {
    let far = |d: &(i64, i64)| (q.0 - d.0).abs().max((q.1 - d.1).abs());
    low.iter().map(far).min().unwrap_or(0)
}

/// The falls of a terrace: how much its screed has risen over that at the drains.
#[derive(Clone, Debug)]
pub struct Falls {
    low: Vec<(i64, i64)>,
    /// How much it rises at most, and on average.
    pub most_mm: i64,
    pub mean_mm: f64,
}

impl Falls {
    pub fn of(contour: &Poly, drains: &[Drain]) -> Falls {
        let low = drains.iter().filter(|d| d.kind != DrainKind::Overflow);
        let mut f = Falls {
            low: low.map(|d| (d.at.0 .0, d.at.1 .0)).collect(),
            most_mm: 0,
            mean_mm: 0.0,
        };
        // The ridges between the drains lie on no line of the plan, so the falls are looked at in
        // the corners and in a net of points.
        let corners = contour.points().iter().map(|q| away(&f.low, (q.x, q.y)));
        let mut most = corners.max().unwrap_or(0);
        let (mut sum, mut count) = (0i128, 0i128);
        let of = |v: fn(&Pt) -> i64| {
            let all = || contour.points().iter().map(v);
            [all().min().unwrap_or(0), all().max().unwrap_or(0)]
        };
        let ([x0, x1], [y0, y1]) = (of(|q| q.x), of(|q| q.y));
        for y in (y0 + 50..y1).step_by(100) {
            for x in (x0 + 50..x1).step_by(100) {
                if contour.locate(Pt::new(x, y)) != Location::Outside {
                    let d = away(&f.low, (x, y));
                    most = most.max(d);
                    sum += i128::from(d);
                    count += 1;
                }
            }
        }
        f.most_mm = rise(most);
        f.mean_mm = terrace_rules().fall_pct / 100.0 * sum as f64 / count.max(1) as f64;
        f
    }

    /// The rise at a point.
    pub fn at(&self, q: (i64, i64)) -> i64 {
        rise(away(&self.low, q))
    }
}

/// The falls over `mm` of the plan, whole millimetres up.
fn rise(mm: i64) -> i64 {
    (terrace_rules().fall_pct / 100.0 * mm as f64 - 1e-9).ceil() as i64
}

/// What lies on the slab of the terrace `s`.
pub fn buildup(s: &Space, sky: &OpenSky) -> Buildup {
    let r = terrace_rules();
    let falls = Falls::of(&poly(&s.contour).to_ccw(), &sky.drains);
    let paving = r.paving[&sky.paving];
    let even = |key: &'static str, e: Even| Laid {
        key,
        mm: [e.mm; 2],
        kg_m2: e.kg_m2,
    };
    let mut layers = Vec::new();
    let wool = sky.insulation_mm.0;
    if wool > 0 {
        layers.push(even("barrier", r.barrier));
        layers.push(Laid {
            key: "insulation",
            mm: [wool; 2],
            kg_m2: r.insulation.kg_m3 * wool as f64 / 1000.0,
        });
    }
    let least = match wool {
        0 => r.screed_mm.on_slab,
        _ => r.screed_mm.on_insulation,
    };
    layers.push(Laid {
        key: "falls",
        mm: [least, least + falls.most_mm],
        kg_m2: r.screed_kg_m3 * (least as f64 + falls.mean_mm) / 1000.0,
    });
    layers.push(even("membrane", r.membrane));
    if paving.mat {
        layers.push(even("drainage", r.mat));
    }
    layers.push(Laid {
        key: sky.paving.as_str(),
        mm: match paving.level {
            true => [paving.mm + falls.most_mm, paving.mm],
            false => [paving.mm; 2],
        },
        kg_m2: paving.kg_m2,
    });
    Buildup {
        mm: layers.iter().map(|l| l.mm[1]).sum(),
        layers,
    }
}

/// How much lower than the floor of its storey the slab of the terrace `s` is: what lies on it and
/// the sill of the door, less what lies on the slabs of the rooms; whole centimetres up.
pub fn drop_mm(s: &Space, sky: &OpenSky) -> i64 {
    let r = terrace_rules();
    let mm = buildup(s, sky).mm + r.sill_mm - r.floor_mm;
    (mm + 9).div_euclid(10) * 10
}

/// The top of the parapet over the level of the storey: over the paving, and that is lower than the
/// floor of the rooms by the sill. The same for every terrace; whole centimetres up.
pub fn parapet_top_mm() -> i64 {
    let r = terrace_rules();
    (r.parapet.over_mm + r.floor_mm - r.sill_mm + 9).div_euclid(10) * 10
}

/// How thick the insulation on the inner face of the parapet of a terrace is: some where there is a
/// winter.
pub fn on_parapet_mm(sky: &OpenSky) -> i64 {
    match sky.insulation_mm.0 {
        0 => 0,
        _ => terrace_rules().insulation.parapet_mm,
    }
}

/// The foot of the overflow over the waterproofing at the lowest drain: so much, or as high as the
/// falls are there.
pub fn overflow_mm(s: &Space, sky: &OpenSky) -> i64 {
    let falls = Falls::of(&poly(&s.contour).to_ccw(), &sky.drains);
    let over = sky.drains.iter().filter(|d| d.kind == DrainKind::Overflow);
    let there = over.map(|d| falls.at((d.at.0 .0, d.at.1 .0))).min();
    terrace_rules().overflow.over_mm.max(there.unwrap_or(0))
}

/// How deep the water stands over the lowest drain when all of them are stopped and it runs out by
/// the overflow; without one, to the top of the parapet.
pub fn water_mm(s: &Space, sky: &OpenSky) -> i64 {
    let r = terrace_rules();
    let any = sky.drains.iter().any(|d| d.kind == DrainKind::Overflow);
    match any {
        true => overflow_mm(s, sky) + r.overflow.head_mm,
        false => {
            let b = buildup(s, sky);
            b.mm - b.wet_mm(0) + r.parapet.over_mm
        }
    }
}

/// Where the water of a terrace goes out through a parapet: a spout or an overflow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Through {
    /// Its middle, by the coordinate that changes along the parapet.
    pub at: i64,
    pub wide_mm: i64,
    /// From its foot to its top, over the level of the storey.
    pub z: [i64; 2],
}

/// The ways of the water through the parapet `w`.
pub fn through(p: &Project, w: &Wall) -> Vec<Through> {
    let of = parapet_of(p, w).and_then(|s| Some((s, s.open_sky.as_ref()?)));
    let Some((s, sky)) = of else {
        return Vec::new();
    };
    let r = terrace_rules();
    let falls = Falls::of(&poly(&s.contour).to_ccw(), &sky.drains);
    let (laid, down) = (buildup(s, sky), drop_mm(s, sky));
    let wet = |q: (i64, i64)| laid.wet_mm(falls.at(q)) - down;
    let place = |d: &Drain| (d.at.0 .0, d.at.1 .0);
    let low = sky.drains.iter().filter(|d| d.kind != DrainKind::Overflow);
    let low = low.map(|d| wet(place(d))).min().unwrap_or(0);
    let [a, b] = [(w.a.0 .0, w.a.1 .0), (w.b.0 .0, w.b.1 .0)];
    let along_x = a.1 == b.1;
    let turned = |q: (i64, i64)| if along_x { q } else { (q.1, q.0) };
    let ([a, b], mut out) = ([a, b].map(turned), Vec::new());
    for d in &sky.drains {
        let (at, across) = turned(place(d));
        if across != a.1 || at < a.0.min(b.0) || at > a.0.max(b.0) {
            continue;
        }
        let (wide_mm, foot, high) = match d.kind {
            DrainKind::Gully => continue,
            DrainKind::Spout => {
                let bore = r.drains.bore_mm;
                (bore, wet(place(d)) - r.membrane.mm, bore)
            }
            DrainKind::Overflow => {
                let o = &r.overflow;
                (o.wide_mm, low + overflow_mm(s, sky), o.high_mm)
            }
        };
        out.push(Through {
            at,
            wide_mm,
            z: [foot, foot + high],
        });
    }
    out
}

/// The room under the slab of a terrace, mm: from the floor of the storey `below` to the ceiling
/// under a slab `slab_mm` thick, both with what lies on them.
pub fn room_under(below: &Level, drop: i64, slab_mm: i64, ceiling_mm: i64) -> i64 {
    below.height_mm.0 - drop - slab_mm - ceiling_mm - terrace_rules().floor_mm
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Mm, Real, RoomKind, Xy};

    fn wing(paving: Paving, wool: i64, drains: &[(DrainKind, i64, i64)]) -> (Space, OpenSky) {
        let c = [(0, 0), (6000, 0), (6000, 6000), (0, 6000)];
        let sky = OpenSky {
            paving,
            insulation_mm: Mm(wool),
            drains: drains
                .iter()
                .map(|d| Drain {
                    kind: d.0,
                    at: Xy::new(d.1, d.2),
                })
                .collect(),
        };
        let s = Space {
            id: crate::SpcId::new(1),
            level: crate::LvlId::new(2),
            kind: RoomKind::Terrace,
            name: "Terrace".into(),
            contour: c.iter().map(|q| Xy::new(q.0, q.1)).collect(),
            net_area_m2: Real(36.0),
            open_sides: Vec::new(),
            open_sky: Some(sky.clone()),
            origin: None,
        };
        (s, sky)
    }

    /// Two gullies 0.6 m from the parapets halfway along a wing of 6 by 6 m: the farthest place is
    /// 3 m away, so the screed rises 60 mm; from slab to paving 4 + 150 + 40 + 60 + 8 + 60.
    #[test]
    fn what_lies_on_a_terrace_by_hand() {
        let two = [
            (DrainKind::Gully, 600, 3000),
            (DrainKind::Gully, 5400, 3000),
        ];
        let (s, sky) = wing(Paving::Pedestals, 150, &two);
        let falls = Falls::of(&poly(&s.contour), &sky.drains);
        assert_eq!(falls.most_mm, 60);
        assert_eq!(falls.at((600, 3000)), 0);
        assert_eq!(falls.at((3000, 3000)), 48);
        let b = buildup(&s, &sky);
        assert_eq!(b.mm, 322);
        // A door sill of 50 mm, and 62 mm of floor in the room behind it.
        assert_eq!(drop_mm(&s, &sky), 310);
        // Under tiles that lie level the screed and their supports are as thick together everywhere.
        let of = |k: usize| b.layers.iter().map(|l| l.mm[k]).sum::<i64>();
        assert_eq!(of(0), of(1));
        // By hand: over half of the wing, 3 by 6 m round a gully 0.6 m from its edge, the longer
        // way to the gully is 1.76 m on average.
        assert!((falls.mean_mm - 35.2).abs() < 0.5, "{}", falls.mean_mm);
        assert_eq!(parapet_top_mm(), 1220);
    }

    /// Without a winter: one opening through the parapet, no insulation. The water stands to the
    /// foot of the overflow beside it and 50 mm more.
    #[test]
    fn water_goes_out_by_the_overflow() {
        let out = [(DrainKind::Spout, 3000, 0), (DrainKind::Overflow, 4500, 0)];
        let (s, sky) = wing(Paving::Mortar, 0, &out);
        // 6 m to the far side.
        assert_eq!(buildup(&s, &sky).mm, 30 + 120 + 8 + 10 + 60);
        assert_eq!(overflow_mm(&s, &sky), 50);
        assert_eq!(water_mm(&s, &sky), 100);
        // One with the opening alone fills up to the top of the parapet.
        let (s, sky) = wing(Paving::Mortar, 0, &out[..1]);
        assert_eq!(water_mm(&s, &sky), 120 + 10 + 60 + 1200);
    }
}
