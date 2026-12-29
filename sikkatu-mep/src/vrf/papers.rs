// SPDX-License-Identifier: AGPL-3.0-or-later
//! The papers of the makers a choice is made by (PR 8.5): every outdoor unit with the indoor
//! units, the boxes and the limits that go with it.

use std::collections::BTreeSet;

use sikkatu_vendor::find::{known, Known};
use sikkatu_vendor::kinds::Kind;
use sikkatu_vendor::pack::Pack;

use super::boxes::BoxKind;
use super::indoor::Unit;
use super::outdoor::{number, Outdoor};
use super::rules::placement;
use super::yard::Free;

/// What a joint and a box count for as straight pipe where nobody tells it, m.
const JOINT_M: f64 = 0.5;
const THROUGH_BOX_M: f64 = 1.0;

/// How long the pipes of a system may be and how much of its refrigerant a room may hold.
#[derive(Clone, Debug, PartialEq)]
pub struct Limits {
    /// From the outdoor unit to the farthest indoor one, m: as they lie, and as if straight.
    pub far_m: Option<f64>,
    pub far_equal_m: Option<f64>,
    /// From a box to a unit, m.
    pub box_m: Option<f64>,
    /// How high the outdoor unit may stand over the indoor ones, and under them, m.
    pub up_m: Option<f64>,
    pub down_m: Option<f64>,
    /// What a joint and a box count for as straight pipe, m.
    pub joint_m: f64,
    pub through_box_m: f64,
    /// kg of refrigerant in a cubic metre of the smallest room.
    pub gas_kg_m3: Option<f64>,
    /// What a metre of the pipe of the liquid holds, by its size, mm and kg.
    pipe_kg_m: Vec<[f64; 2]>,
    /// What is added at the site for an outdoor unit, by its size.
    outdoor_kg: Vec<[f64; 2]>,
}

impl Limits {
    /// Where there is no paper of the pipes.
    pub fn unknown() -> Limits {
        Limits {
            far_m: None,
            far_equal_m: None,
            box_m: None,
            up_m: None,
            down_m: None,
            joint_m: JOINT_M,
            through_box_m: THROUGH_BOX_M,
            gas_kg_m3: None,
            pipe_kg_m: Vec::new(),
            outdoor_kg: Vec::new(),
        }
    }

    fn of(pack: &Pack) -> Limits {
        let limits = pack.records("limits").iter();
        let own = limits.clone().find(|r| {
            let with = r.get("with").and_then(|v| v.v.as_str());
            with == Some("indoor")
        });
        let own = own.or_else(|| limits.clone().next());
        let limit = |field: &str| own.and_then(|r| number(r, field));
        let rules = pack.records("rules").first();
        let rule = |field: &str| rules.and_then(|r| number(r, field));
        let two = |part: &str, a: &str, b: &str| -> Vec<[f64; 2]> {
            let all = pack.records(part).iter();
            all.filter_map(|r| Some([number(r, a)?, number(r, b)?]))
                .collect()
        };
        Limits {
            far_m: limit("far_m"),
            far_equal_m: limit("far_equiv_m"),
            box_m: limit("box_m"),
            up_m: limit("up_m"),
            down_m: limit("down_m"),
            joint_m: rule("joint_equiv_m").unwrap_or(JOINT_M),
            through_box_m: rule("box_equiv_m").unwrap_or(THROUGH_BOX_M),
            gas_kg_m3: rule("concentration_kg_m3"),
            pipe_kg_m: two("charge_pipe", "mm", "kg_m"),
            outdoor_kg: two("charge_outdoor", "hp", "kg"),
        }
    }

    /// What a metre of a pipe of `mm` holds.
    pub fn holds_kg_m(&self, mm: f64) -> Option<f64> {
        let far = |r: &&[f64; 2]| (r[0] - mm).abs();
        let own = self
            .pipe_kg_m
            .iter()
            .min_by(|a, b| far(a).total_cmp(&far(b)))?;
        ((own[0] - mm).abs() < 0.5).then_some(own[1])
    }

    /// What is added for the units of a set.
    pub fn adds_kg(&self, modules: &[f64]) -> f64 {
        let of = |hp: &f64| {
            self.outdoor_kg
                .iter()
                .find(|r| r[0] == *hp)
                .map_or(0.0, |r| r[1])
        };
        modules.iter().map(of).sum()
    }
}

/// An outdoor unit of a maker and all that can hang on it.
#[derive(Clone, Debug, PartialEq)]
pub struct Family {
    pub pack: String,
    pub outdoor: Outdoor,
    pub free: Free,
    /// Nobody has said how much free ground the maker asks for: `free` is what is usual.
    pub free_usual: bool,
    pub units: Vec<Unit>,
    pub boxes: Vec<BoxKind>,
    /// None where nobody has given the paper of the pipes.
    pub limits: Option<Limits>,
}

/// Why no choice can be made by the papers there are.
#[derive(Clone, Debug, PartialEq)]
pub enum NoPapers {
    /// There is none of these kinds.
    None(Vec<Kind>),
    /// The pack does not tell this, by its paths.
    Missing(String, Vec<String>),
}

/// The documents of a pack the program knows: by the files it was read from, or, of another
/// edition, by the maker and the series.
fn documents(pack: &Pack) -> Vec<&'static Known> {
    let same = |a: &str, b: &str| a.trim().to_lowercase() == b.trim().to_lowercase();
    let by_file = |d: &&Known| {
        let sha = d.sha256.as_ref();
        pack.sources.iter().any(|s| Some(&s.sha256) == sha)
    };
    let by_name = |d: &&Known| {
        same(&d.maker, &pack.maker) && same(&d.series, &pack.series) && d.kinds.contains(&pack.kind)
    };
    let own: Vec<&Known> = known().iter().filter(by_file).collect();
    match own.is_empty() {
        true => known().iter().filter(by_name).collect(),
        false => own,
    }
}

/// The families of units the documents of a pack are known to go with.
fn goes_with(pack: &Pack) -> BTreeSet<String> {
    let own = documents(pack).into_iter();
    own.filter_map(|d| d.suits.clone()).collect()
}

/// Whether the units of two packs talk to each other: of families known to go together, whoever
/// sells them, or of one maker where nothing is known against it.
fn together(a: &Pack, b: &Pack) -> bool {
    let (one, two) = (goes_with(a), goes_with(b));
    let same = a.maker.trim().to_lowercase() == b.maker.trim().to_lowercase();
    !one.is_disjoint(&two) || same && (one.is_empty() || two.is_empty())
}

/// The free ground round an outdoor unit, and whether it is only what is usual: the maker's own
/// words first, then what is known of the drawing in his document, for the tables do not say it.
fn free_round(pack: &Pack) -> (Free, bool) {
    let own = pack.records("space").first();
    let own = |field: &str| own.and_then(|r| number(r, field));
    let told = [
        own("front_mm"),
        own("back_mm"),
        own("side_mm"),
        own("between_mm"),
    ];
    let drawn = documents(pack).iter().find_map(|d| d.drawn);
    let usual = placement().outdoor_mm;
    let or = match drawn {
        Some(d) => [d.front_mm, d.back_mm, d.side_mm, d.between_mm].map(f64::from),
        None => [usual.front, usual.back, usual.side, usual.between].map(|v| v as f64),
    };
    let of = |i: usize| told[i].unwrap_or(or[i]);
    let free = Free {
        front: of(0),
        back: of(1),
        side: of(2),
        between: of(3),
    };
    (free, drawn.is_none() && told[..3].contains(&None))
}

/// The packs of a kind that go with the outdoor unit `with`: of its own series first.
fn beside<'a>(packs: &'a [Pack], kind: Kind, with: &Pack) -> Vec<&'a Pack> {
    let all = packs.iter().filter(|p| p.kind == kind && together(p, with));
    let mut all: Vec<&Pack> = all.collect();
    all.sort_by_key(|p| (p.series != with.series, p.pack.clone()));
    all
}

/// What the packs give for a choice.
pub fn families(packs: &[Pack]) -> Result<Vec<Family>, NoPapers> {
    let there = |kind: Kind| packs.iter().any(|p| p.kind == kind);
    let gone: Vec<Kind> = [Kind::VrfOutdoor, Kind::VrfIndoor]
        .into_iter()
        .filter(|k| !there(*k))
        .collect();
    if !gone.is_empty() {
        return Err(NoPapers::None(gone));
    }
    let mut out = Vec::new();
    let mut lacks: BTreeSet<Kind> = BTreeSet::new();
    // Papers that say too little are passed over while there are others.
    let mut lame: Vec<NoPapers> = Vec::new();
    for pack in packs.iter().filter(|p| p.kind == Kind::VrfOutdoor) {
        let before = lame.len();
        let mut missing =
            |p: &Pack, all: Vec<String>| lame.push(NoPapers::Missing(p.pack.clone(), all));
        let outdoor = match Outdoor::of(pack) {
            Ok(outdoor) => outdoor,
            Err(all) => {
                missing(pack, all);
                continue;
            }
        };
        let mut units = Vec::new();
        for p in beside(packs, Kind::VrfIndoor, pack) {
            match Unit::all_of(p) {
                Ok(all) => units.extend(all),
                Err(all) => missing(p, all),
            }
        }
        let mut boxes = Vec::new();
        if outdoor.three_pipes && !units.is_empty() {
            for p in beside(packs, Kind::VrfMs, pack) {
                match BoxKind::all_of(p) {
                    Ok(all) => {
                        boxes = all;
                        break;
                    }
                    Err(all) => missing(p, all),
                }
            }
        }
        let gone = match units.is_empty() {
            true => Some(Kind::VrfIndoor),
            false => (outdoor.three_pipes && boxes.is_empty()).then_some(Kind::VrfMs),
        };
        if let Some(kind) = gone {
            // There are such papers, and they lack a number: that is told.
            if lame.len() == before {
                lacks.insert(kind);
            }
            continue;
        }
        let (free, free_usual) = free_round(pack);
        out.push(Family {
            pack: pack.pack.clone(),
            free,
            free_usual,
            outdoor,
            units,
            boxes,
            limits: beside(packs, Kind::VrfDesign, pack)
                .first()
                .map(|p| Limits::of(p)),
        });
    }
    match lame.into_iter().next() {
        _ if !out.is_empty() => Ok(out),
        Some(e) if lacks.is_empty() => Err(e),
        _ => Err(NoPapers::None(lacks.into_iter().collect())),
    }
}

#[cfg(test)]
mod tests {
    use super::super::tables::tests::pack;
    use super::*;

    fn midea() -> Vec<Pack> {
        [
            "midea-v6r-vrf-outdoor",
            "midea-v6r-vrf-ms",
            "midea-v6r-vrf-design",
            "midea-mi2-t2-vrf-indoor",
            "midea-mi2-g-vrf-indoor",
        ]
        .map(pack)
        .to_vec()
    }

    #[test]
    fn an_outdoor_unit_comes_with_all_that_hangs_on_it() {
        let all = families(&midea()).unwrap();
        assert_eq!(all.len(), 1);
        let f = &all[0];
        assert!(f.outdoor.three_pipes);
        assert_eq!((f.units.len(), f.boxes.len()), (18, 6));
        assert_eq!(f.free.back, 1000.0);
        let l = f.limits.as_ref().unwrap();
        assert_eq!((l.box_m, l.gas_kg_m3), (Some(40.0), Some(0.44)));
        assert_eq!(l.holds_kg_m(12.7), Some(0.11));
        assert_eq!(l.holds_kg_m(80.0), None);
        assert_eq!(l.adds_kg(&[14.0, 8.0]), 6.9);
    }

    #[test]
    fn what_is_not_there_is_named() {
        let only = |kinds: &[Kind]| -> Vec<Pack> {
            midea()
                .into_iter()
                .filter(|p| kinds.contains(&p.kind))
                .collect()
        };
        assert_eq!(
            families(&[]),
            Err(NoPapers::None(vec![Kind::VrfOutdoor, Kind::VrfIndoor]))
        );
        // Three pipes and nothing to switch them.
        assert_eq!(
            families(&only(&[Kind::VrfOutdoor, Kind::VrfIndoor])),
            Err(NoPapers::None(vec![Kind::VrfMs]))
        );
        // Units of another maker do not talk to it; the same ones under another name do.
        let sold = |maker: &str, known: bool| {
            let mut all = midea();
            for p in all.iter_mut().filter(|p| p.kind == Kind::VrfIndoor) {
                p.maker = maker.to_string();
                if !known {
                    p.sources.clear();
                }
            }
            families(&all).map(|f| f[0].units.len())
        };
        assert_eq!(
            sold("Daikin", false),
            Err(NoPapers::None(vec![Kind::VrfIndoor]))
        );
        assert_eq!(sold("Mundoclima", true), Ok(18));
        // Without the paper of the pipes the choice is made and its limits are not known.
        let bare = families(&only(&[Kind::VrfOutdoor, Kind::VrfIndoor, Kind::VrfMs])).unwrap();
        assert!(bare[0].limits.is_none());
        let mut lame = midea();
        lame[1].parts.iter_mut().for_each(|(_, r)| r.clear());
        assert_eq!(
            families(&lame),
            Err(NoPapers::Missing(
                "midea-v6r-vrf-ms".into(),
                vec!["items".into()]
            ))
        );
        // Beside papers that say everything they do no harm.
        let mut two = lame.clone();
        two[1].pack = "a-vrf-ms".into();
        two.push(pack("midea-v6r-vrf-ms"));
        assert_eq!(families(&two).unwrap()[0].boxes.len(), 6);
    }

    /// The room round an outdoor unit is as its papers say, else as it is known to be drawn in
    /// them, else what is usual, and that is known of it.
    #[test]
    fn the_room_round_a_unit_is_said_drawn_or_usual() {
        let round = |change: &dyn Fn(&mut Pack)| {
            let mut all = midea();
            change(&mut all[0]);
            let f = &families(&all).unwrap()[0];
            (f.free.front, f.free.back, f.free_usual)
        };
        let mute = |p: &mut Pack| {
            let space = p.parts.iter_mut().find(|(name, _)| name == "space");
            space.unwrap().1.clear();
        };
        assert_eq!(round(&|_| {}), (1000.0, 1000.0, false));
        assert_eq!(round(&mute), (1000.0, 1000.0, false));
        // Another edition of the same manual, and a series nobody knows.
        let other = |p: &mut Pack, series: &str| {
            mute(p);
            p.sources.clear();
            p.series = series.into();
        };
        assert_eq!(round(&|p| other(p, "v6r ")), (1000.0, 1000.0, false));
        let own = placement().outdoor_mm;
        assert_eq!(
            round(&|p| other(p, "V9")),
            (own.front as f64, own.back as f64, true)
        );
    }
}
