// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the walls of the house are built of (PR 4.3) and the layers in front of them (PR 4.9).
//! They fill the frame, and their weight, a third of all that comes down to the piles, depends
//! on it. `struct.derive` takes it in one word, `walls.set` layer by layer; until then the
//! masonry the generator took stands in `lib`, and the answers say so.

use sikkatu_model::catalog::{default_masonry, masonry_name, wall_density};
use sikkatu_model::walls::{lay, made, CoreSaid, WallsSaid};
use sikkatu_model::{Masonry, Material, MaterialKind, Origin, Project, Real, Source};

/// The materials the walls of the plan are built of, from the core outwards.
pub fn masonry_of(p: &Project) -> Vec<&Material> {
    let of_type = |id| p.lib.wall_types.iter().find(move |t| &t.id == id);
    let mut ids = Vec::new();
    for w in &p.arch.walls {
        let Some(t) = of_type(&w.wall_type) else {
            continue;
        };
        let outside = t.outside.iter().filter_map(|l| l.material.as_ref());
        for id in std::iter::once(&t.material).chain(outside) {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
    }
    let frame = |m: &&Material| matches!(m.kind, MaterialKind::Concrete | MaterialKind::Rebar);
    let all = p.lib.materials.iter();
    all.filter(|m| ids.contains(&&m.id) && !frame(m)).collect()
}

/// The density of the masonry `m` is one of `data/walls.json`: that of the wall with its
/// plaster.
pub(crate) fn plastered(m: &Material) -> bool {
    let ours = [Masonry::Aac, Masonry::HollowBlock, Masonry::Brick];
    let same = |kind: Masonry| m.density_kg_m3.0 == wall_density(kind);
    m.norm_class == "masonry" && ours.into_iter().any(same)
}

/// Nobody has said what the walls are built of: the generator's masonry stands in lib.
pub fn walls_unsaid(p: &Project) -> bool {
    let ours = |m: &&Material| {
        m.norm_class == "masonry" && m.density_kg_m3.0 == wall_density(default_masonry())
    };
    let s = &p.design_settings;
    let said = s.walls.is_some() || s.wall_layers.as_ref().is_some_and(|w| w.outer.is_some());
    !said && masonry_of(p).iter().any(ours)
}

/// Builds the walls of `kind`: their masonry gets its name and its density; walls of
/// another material, as of concrete, stay what they are. Panels are no masonry and have a
/// thickness of their own, and so has the core of a wall with layers.
pub fn build_walls(p: &mut Project, kind: Masonry, op: u64) {
    p.design_settings.walls = Some(kind);
    if kind == Masonry::RcPanel && p.design_settings.wall_layers.is_none() {
        let reason = "design_settings.walls".to_string();
        p.design_settings.wall_layers = Some(WallsSaid {
            outer: None,
            inner: None,
            insulation: None,
            gap_mm: None,
            facing: None,
            source: Source::Assumption { reason },
        });
    }
    if let Some(s) = &mut p.design_settings.wall_layers {
        // One word for all of them: a thickness said for another kind goes.
        for c in [&mut s.outer, &mut s.inner] {
            let same = c.take().filter(|c| c.of == kind);
            *c = same.or(Some(CoreSaid {
                of: kind,
                thickness_mm: None,
            }));
        }
        let made = made(p);
        lay(p, &made, &Origin::new(op, "struct.derive"));
        return;
    }
    for m in &mut p.lib.materials {
        if m.kind == MaterialKind::Masonry {
            m.grade = masonry_name(kind).to_string();
            m.norm_class = "masonry".into();
            m.density_kg_m3 = Real(wall_density(kind));
        }
    }
}
