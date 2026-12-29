// SPDX-License-Identifier: AGPL-3.0-or-later
//! The layers in front of the outside walls (PR 4.9): each is an `IfcCovering` of its wall in
//! its storey, `INSULATION` or `CLADDING`, with its own material and its true body, cut round
//! the columns and the beams that come into it and round the doors and windows. The air between
//! them is no element: one sees how wide it is by where they are.

use super::*;
use sikkatu_model::facade::{skins, Skin};

impl Writer<'_> {
    /// The layers of the outside walls, after the walls, and which wall they cover.
    pub(super) fn coverings(&mut self) {
        let mut covers: BTreeMap<String, Vec<EntityId>> = BTreeMap::new();
        let mut walls: Vec<&str> = Vec::new();
        for s in skins(self.p) {
            let id = s.wall.id.as_str();
            let Some(e) = self.covering(&s) else {
                continue;
            };
            if !walls.contains(&id) {
                walls.push(id);
            }
            covers.entry(id.to_string()).or_default().push(e);
        }
        for id in walls {
            let Some(host) = self.hosts.get(id).map(|h| h.entity) else {
                continue;
            };
            let gid = self.gid(&["covers", id]);
            self.ent(
                "IfcRelCoversBldgElements",
                vec![
                    ("GlobalId", t(&gid)),
                    ("RelatingBuildingElement", r(host)),
                    ("RelatedCoverings", refs(&covers[id])),
                ],
            );
        }
    }

    fn covering(&mut self, s: &Skin) -> Option<EntityId> {
        let key = map::covering_key(s)?;
        let w = s.wall;
        let (storey, _) = self.storey(w.level.as_str())?;
        let (a, b) = (xy(&w.a), xy(&w.b));
        let along = [b[0] - a[0], b[1] - a[1], 0.0];
        let place = self.place(Some(storey), [a[0], a[1], 0.0], Some(UP), Some(along));
        let points = |ring: &[(i64, i64)]| -> Vec<[f64; 2]> {
            ring.iter().map(|q| [mm(q.0), mm(q.1)]).collect()
        };
        let mut solids = Vec::new();
        for slab in s.slabs(self.p) {
            for (outer, holes) in &slab.parts {
                let holes: Vec<Vec<[f64; 2]>> = holes.iter().map(|h| points(h)).collect();
                let profile = self.outline(&points(outer), &holes);
                // Its side in the plane of the wall, swept outwards: the outside is on the right
                // of the axis.
                let at = [0.0, 0.0 - slab.out[0], 0.0];
                let pos = self.axis(at, Some([0.0, -1.0, 0.0]), Some(X));
                solids.push(self.extrude(profile, slab.out[1] - slab.out[0], Some(pos)));
            }
        }
        let m = self.material(s.layer.material.as_ref()?)?;
        let body = self.body(&solids);
        let kind = map::covering_type(s.layer.of);
        let name = format!("{} {}", w.id.as_str(), kind.to_lowercase());
        let gid = self.gid(&key.iter().map(String::as_str).collect::<Vec<_>>());
        let e = self.occ(table::IFCCOVERING, &gid, kind, &name, place, Some(body));
        let thick = s.layer.thickness_mm.0;
        let key = format!("layer {thick} {}", s.layer.material.as_ref()?.as_str());
        let set = match self.associations.get(&key) {
            Some((set, _)) => *set,
            None => {
                let of = vec![("Material", r(m)), ("LayerThickness", f(mm(thick)))];
                let layer = self.ent("IfcMaterialLayer", of);
                let layers = vec![("MaterialLayers", refs(&[layer]))];
                self.ent("IfcMaterialLayerSet", layers)
            }
        };
        self.associate(key, set, e);
        let outside = vec![("IsExternal", Prop::Bool(true))];
        self.common(CommonSet::new("Pset_CoveringCommon", outside), e);
        self.contain(w.level.as_str(), e);
        self.measures(&format!("{}/{}", w.id, s.at + 1), &[e]);
        Some(e)
    }
}
