// SPDX-License-Identifier: AGPL-3.0-or-later
//! The heavy things of the user as loads (PR 4.8): a tank, a piano or a stove on the slab
//! under it, solar panels and a green roof over the whole roof. Both the loads that choose
//! the piles and those the house is analysed under take them from here.

use sikkatu_geom::ortho::Rect;
use sikkatu_model::things::{over_roofs, places, Nowhere, OverRoof};
use sikkatu_model::{Level, Mm, Project, Real, Roof, Source, Thing, ThingKind};
use sikkatu_norms::things::things;
use sikkatu_norms::weights::G;

/// A thing that stands somewhere, as a load.
pub(crate) struct Stands<'a> {
    pub thing: &'a Thing,
    pub rect: Rect,
    /// The storey of its room, from the lowest; on the roof, the storey under it.
    pub level: usize,
    pub kn: f64,
}

/// The things that stand on the floors and the roofs of `p`, whose storeys are `levels`;
/// one without a place is left out ([`homeless`]).
pub(crate) fn standing<'a>(p: &'a Project, levels: &[&Level]) -> Vec<Stands<'a>> {
    let all = places(p).into_iter().filter_map(|(thing, place)| {
        let x = place.ok()?;
        let (a, b) = (x.rect.min, x.rect.max);
        Some(Stands {
            thing,
            rect: Rect::new(a.0 .0, a.1 .0, b.0 .0, b.1 .0),
            level: levels.iter().position(|l| &l.id == x.level)?,
            kn: thing.mass_kg.map_or(0.0, |m| m.0) * G / 1000.0,
        })
    });
    all.collect()
}

/// What `t` weighs over the roof `r` by the square metre of its slope, kPa; none where it
/// cannot lie there.
pub(crate) fn over(t: &OverRoof, r: &Roof) -> Option<f64> {
    let usual = things().over_roof(t.kind, r.kind, None)?;
    Some(t.kg_m2.map_or(usual, |m| m.0) * G / 1000.0)
}

/// The things that find no place in the plan of `p`, and why.
pub fn homeless(p: &Project) -> Vec<(&Thing, Nowhere)> {
    let stands = places(p).into_iter();
    let mut out: Vec<(&Thing, Nowhere)> = stands
        .filter_map(|(t, place)| Some((t, place.err()?)))
        .collect();
    for t in p
        .design_settings
        .things()
        .iter()
        .filter(|t| t.kind.over_roof())
    {
        let fits = |x: &OverRoof| p.arch.roofs.iter().any(|r| over(x, r).is_some());
        if !over_roofs(p).any(|x| x.thing == Some(&t.id) && fits(&x)) {
            out.push((t, Nowhere::Pitched));
        }
    }
    out
}

/// A thing with the next id of `p` and nothing said of it.
pub fn blank(p: &mut Project, kind: ThingKind, source: Source) -> Thing {
    let next = p.meta.next_id.entry("thg".to_string()).or_insert(1);
    let n = (*next).max(1);
    *next = n + 1;
    Thing {
        id: sikkatu_model::ThgId::new(n),
        kind,
        name: None,
        mass_kg: None,
        kg_m2: None,
        size_mm: None,
        on_roof: false,
        room: None,
        at: None,
        source,
    }
}

/// The mass and the sides of a thing as the model holds them.
pub fn sized(kg: f64, size_mm: [i64; 3]) -> (Option<Real>, Option<[Mm; 3]>) {
    (Some(Real(kg)), Some(size_mm.map(Mm)))
}
