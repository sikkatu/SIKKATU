// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the walls of a house are built of (PR 4.3). They only fill the frame, yet weigh a
//! fifth to a third of the house: blocks of aerated concrete or solid brick make another
//! foundation. Until the user has said it, the generator's own blocks are taken, and the
//! answers of `struct.derive` and `loads.build` say so.

use sikkatu_model::catalog::{default_masonry, masonry_name, wall_density};
use sikkatu_model::{Masonry, Material, MaterialKind, Project, Real};

/// The masonry the walls of the plan are built of.
pub fn masonry_of(p: &Project) -> Vec<&Material> {
    let types: Vec<_> = p.arch.walls.iter().map(|w| &w.wall_type).collect();
    let used = |m: &Material| {
        let of = p.lib.wall_types.iter().filter(|t| t.material == m.id);
        m.kind == MaterialKind::Masonry && of.into_iter().any(|t| types.contains(&&t.id))
    };
    p.lib.materials.iter().filter(|m| used(m)).collect()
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
    p.design_settings.walls.is_none() && masonry_of(p).iter().any(ours)
}

/// Builds the walls of `kind`: their masonry gets its name and its density; walls of
/// another material, as of concrete, stay what they are.
pub fn build_walls(p: &mut Project, kind: Masonry) {
    p.design_settings.walls = Some(kind);
    for m in &mut p.lib.materials {
        if m.kind == MaterialKind::Masonry {
            m.grade = masonry_name(kind).to_string();
            m.norm_class = "masonry".into();
            m.density_kg_m3 = Real(wall_density(kind));
        }
    }
}
