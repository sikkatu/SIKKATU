// SPDX-License-Identifier: AGPL-3.0-or-later
//! Writes a candidate into the model (PR 8.5): the outdoor units, the boxes and the indoor units
//! with the numbers they were chosen by, a net for every system, and by what loads all of it was
//! made. What an earlier choice left goes first, its pipes and the openings for them too: those
//! led to other machines. Nothing a person has frozen is touched.

use std::collections::BTreeSet;

use sikkatu_model::mep::{
    basis, ByLoads, Equipment, EquipmentKind, Net, NetKind, Outlet, ServedId,
};
use sikkatu_model::vrf::{Candidate, Place, Stands, VrfChoice};
use sikkatu_model::{EqpId, Mm, NetId, Origin, Project, Real};

/// What has been written, by its ids.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Written {
    pub outdoor: Vec<EqpId>,
    pub boxes: Vec<EqpId>,
    pub indoor: Vec<EqpId>,
    pub nets: Vec<NetId>,
    /// Machines, pipes and openings of an earlier choice that went.
    pub removed: usize,
}

/// Why nothing has been written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotWritten {
    /// A person has frozen these.
    Locked(Vec<String>),
    /// Nobody knows where the outdoor unit of this system stands.
    NoGround(String),
    /// Its outdoor unit has no place of this number.
    NoPlace,
    Basis(String),
}

/// The machines of an air conditioning system.
fn of_vrf(kind: EquipmentKind) -> bool {
    matches!(
        kind,
        EquipmentKind::Odu | EquipmentKind::Idu | EquipmentKind::Ms
    )
}

/// The nets between them: they were laid for the machines there were.
fn between(kind: NetKind) -> bool {
    matches!(
        kind,
        NetKind::Refrigerant | NetKind::Condensate | NetKind::Control
    )
}

/// Takes away what an earlier choice has left, and says how much that was; or what of it is
/// frozen.
fn clear(p: &mut Project) -> Result<usize, NotWritten> {
    let m = &p.mep;
    let old: BTreeSet<EqpId> = m
        .equipment
        .iter()
        .filter(|e| of_vrf(e.kind))
        .map(|e| e.id.clone())
        .collect();
    let nets: BTreeSet<NetId> = m
        .nets
        .iter()
        .filter(|n| between(n.kind))
        .map(|n| n.id.clone())
        .collect();
    let runs = m.segments.iter().filter(|s| nets.contains(&s.net));
    let runs: BTreeSet<_> = runs.map(|s| s.id.clone()).collect();
    let gone = |id: &ServedId| match id {
        ServedId::Equipment(e) => old.contains(e),
        ServedId::Segment(s) => runs.contains(s),
    };
    let frozen = m
        .equipment
        .iter()
        .filter(|e| e.locked && old.contains(&e.id));
    let mut locked: Vec<String> = frozen.map(|e| e.id.to_string()).collect();
    let holes = m
        .openings
        .iter()
        .filter(|o| o.locked && o.serves.iter().any(gone));
    locked.extend(holes.map(|o| o.id.to_string()));
    if !locked.is_empty() {
        return Err(NotWritten::Locked(locked));
    }
    let had = p.mep.element_count();
    let m = &mut p.mep;
    for o in &mut m.openings {
        o.serves.retain(|id| !gone(id));
    }
    m.openings.retain(|o| !o.serves.is_empty());
    m.fittings.retain(|f| !nets.contains(&f.net));
    m.segments.retain(|s| !nets.contains(&s.net));
    m.nets.retain(|n| !nets.contains(&n.id));
    m.equipment.retain(|e| !old.contains(&e.id));
    Ok(had - p.mep.element_count())
}

/// The next number of a kind of id.
fn next(p: &mut Project, prefix: &str) -> u64 {
    let n = p.meta.next_id.entry(prefix.to_string()).or_insert(1);
    let now = (*n).max(1);
    *n = now + 1;
    now
}

/// A machine as it is written: where it is and of what papers.
fn machine(
    p: &mut Project,
    kind: EquipmentKind,
    pack: &str,
    model: &str,
    at: &Stands,
    size: [i64; 3],
    op: u64,
) -> Equipment {
    Equipment {
        id: EqpId::new(next(p, "eqp")),
        kind,
        valve: None,
        pack: Some(pack.to_string()),
        model: Some(model.to_string()),
        room: None,
        pos_mm: at.pos_mm,
        rot_deg: at.rot_deg,
        size_mm: Some(size.map(Mm)),
        form: None,
        chosen: None,
        net: None,
        port: None,
        ports: Default::default(),
        locked: false,
        origin: Some(Origin::new(op, "vrf.apply")),
    }
}

/// Writes `c` of `choice` into the model, by the line `op` of the journal. `place` is the number
/// of the place of the first outdoor unit, from 1; the others take their best.
pub fn write(
    p: &mut Project,
    choice: &VrfChoice,
    c: &Candidate,
    place: usize,
    op: u64,
) -> Result<Written, NotWritten> {
    let mut stands: Vec<&Place> = Vec::new();
    for (i, s) in c.systems.iter().enumerate() {
        if s.outdoor.places.is_empty() {
            return Err(NotWritten::NoGround(s.name.clone()));
        }
        let n = if i == 0 { place.max(1) } else { 1 };
        stands.push(s.outdoor.places.get(n - 1).ok_or(NotWritten::NoPlace)?);
    }
    let mut out = Written {
        removed: clear(p)?,
        ..Written::default()
    };
    for (s, stand) in c.systems.iter().zip(stands) {
        let net = NetId::new(next(p, "net"));
        p.mep.nets.push(Net {
            id: net.clone(),
            kind: NetKind::Refrigerant,
            system: Some(s.name.clone()),
            pack: Some(s.outdoor.pack.clone()),
            charge_kg: None,
            origin: Some(Origin::new(op, "vrf.apply")),
        });
        let o = &s.outdoor;
        let modules = o.modules.iter().zip(&o.size_mm).zip(&stand.modules);
        for (i, ((model, size), at)) in modules.enumerate() {
            let mut e = machine(p, EquipmentKind::Odu, &o.pack, model, at, *size, op);
            e.net = Some(net.clone());
            if i == 0 {
                let mut chosen = o.chosen.clone();
                chosen.gives_w = stand.gives_w;
                if let Some(of) = &mut chosen.of_system {
                    of.keeps = Real(stand.keeps);
                    of.equal_m = Real(stand.equal_m);
                    of.up_m = Real(stand.up_m);
                }
                e.chosen = Some(chosen);
            }
            out.outdoor.push(e.id.clone());
            p.mep.equipment.push(e);
        }
        let mut boxes: Vec<EqpId> = Vec::new();
        for b in &s.boxes {
            let mut e = machine(
                p,
                EquipmentKind::Ms,
                &b.pack,
                &b.model,
                &b.at,
                b.size_mm,
                op,
            );
            e.net = Some(net.clone());
            e.room.clone_from(&b.room);
            boxes.push(e.id.clone());
            p.mep.equipment.push(e);
        }
        for u in &s.units {
            let mut e = machine(
                p,
                EquipmentKind::Idu,
                &u.pack,
                &u.model,
                &u.at,
                u.size_mm,
                op,
            );
            e.net = Some(net.clone());
            e.room = Some(u.room.clone());
            e.form = Some(u.form);
            e.chosen = Some(u.chosen.clone());
            e.port = u.on_box.and_then(|[n, port]| {
                let of = boxes.get(n as usize - 1)?.clone();
                Some(Outlet {
                    of,
                    n: u8::try_from(port).ok()?,
                })
            });
            out.indoor.push(e.id.clone());
            p.mep.equipment.push(e);
        }
        out.boxes.extend(boxes);
        out.nets.push(net);
    }
    p.mep.by_loads = Some(ByLoads {
        made_from: choice.loads.made_from.clone(),
        preliminary: choice.loads.preliminary,
    });
    p.mep.derived_from = Some(basis(p).map_err(|e| NotWritten::Basis(e.to_string()))?);
    p.mep.normalize();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sikkatu_model::mep::{Hole, HostId, MepOpening, OpeningFor, RectHole, Segment, UnitForm};
    use sikkatu_model::{MopId, SegId, Severity, WalId};

    use super::super::rooms::tests::project;
    use super::super::select::tests::{choice, midea};

    fn pipe(net: &NetId) -> Segment {
        serde_json::from_value(serde_json::json!({
            "id": "seg-1", "net": net, "pipe": "liquid", "d_mm": 9.53, "material": "copper",
            "path": [[0, 0, 2600], [1000, 0, 2600]]
        }))
        .unwrap()
    }

    fn hole(id: u64, serves: Vec<ServedId>) -> MepOpening {
        MepOpening {
            id: MopId::new(id),
            host: HostId::Wall(WalId::new(1)),
            kind: OpeningFor::Refrig,
            shape: Hole::Rect(RectHole {
                w_mm: Mm(200),
                h_mm: Mm(100),
            }),
            offset_mm: Some(Mm(500)),
            axis_z_mm: Some(Mm(2600)),
            x_mm: None,
            y_mm: None,
            sleeve: None,
            serves,
            locked: false,
            origin: None,
        }
    }

    #[test]
    fn a_candidate_becomes_the_machines_of_the_house() {
        let mut p = project("house-b");
        let c = choice(&p, &midea(&["t2", "g"])).unwrap();
        let first = &c.candidates[0];
        let own = &first.systems[0];
        let done = write(&mut p, &c, first, 1, 7).unwrap();
        assert_eq!((done.removed, done.nets.len()), (0, 1));
        assert_eq!(done.indoor.len(), own.units.len());
        let of = |id: &EqpId| p.mep.equipment.iter().find(|e| &e.id == id).unwrap();
        let outdoor = of(&done.outdoor[0]);
        let of_system = outdoor.chosen.as_ref().unwrap().of_system.as_ref().unwrap();
        assert_eq!(of_system.units as usize, own.units.len());
        // Every indoor unit hangs on an outlet of a box of its own storey, and no two rooms on one.
        let mut ports = BTreeSet::new();
        for id in &done.indoor {
            let e = of(id);
            assert!(e.form.is_some() && e.chosen.is_some());
            let port = e.port.clone().unwrap();
            assert!(done.boxes.contains(&port.of));
            assert!(ports.insert(String::from(port)));
        }
        assert!(p.mep.by_loads.as_ref().unwrap().preliminary);
        assert_eq!(p.mep.derived_from, basis(&p).ok());
        // The model is whole.
        let wrong = sikkatu_model::validate(&p);
        let wrong: Vec<_> = wrong
            .iter()
            .filter(|i| i.severity == Severity::Error)
            .collect();
        assert!(wrong.is_empty(), "{wrong:?}");
        assert!(matches!(
            of(&done.indoor[0]).form,
            Some(UnitForm::Duct | UnitForm::Cassette)
        ));
    }

    /// Another choice takes the place of the first with its pipes and its holes; what serves
    /// something else stays, and nothing frozen goes.
    #[test]
    fn another_choice_takes_the_place_of_the_first() {
        let mut p = project("house-b");
        let c = choice(&p, &midea(&["t2", "g"])).unwrap();
        let done = write(&mut p, &c, &c.candidates[0], 1, 7).unwrap();
        let unit = ServedId::Equipment(done.indoor[0].clone());
        p.mep.segments.push(pipe(&done.nets[0]));
        p.mep.openings.push(hole(1, vec![unit.clone()]));
        p.mep
            .openings
            .push(hole(2, vec![ServedId::Segment(SegId::new(1))]));
        let before = p.clone();

        let second = write(&mut p, &c, &c.candidates[1], 1, 8).unwrap();
        // The machines, their net, the pipe and both holes.
        let machines = done.outdoor.len() + done.boxes.len() + done.indoor.len();
        assert_eq!(second.removed, machines + 4);
        assert!(p.mep.segments.is_empty() && p.mep.openings.is_empty());
        assert!(second.indoor.iter().all(|id| !done.indoor.contains(id)));

        let mut frozen = before.clone();
        frozen.mep.openings[0].locked = true;
        let same = frozen.clone();
        let no = write(&mut frozen, &c, &c.candidates[1], 1, 8).unwrap_err();
        assert_eq!(no, NotWritten::Locked(vec!["mop-1".into()]));
        assert_eq!(frozen, same);
        let mut frozen = before;
        frozen.mep.equipment[0].locked = true;
        assert!(matches!(
            write(&mut frozen, &c, &c.candidates[1], 1, 8),
            Err(NotWritten::Locked(_))
        ));
    }

    #[test]
    fn it_stands_in_the_place_one_names() {
        let mut p = project("house-b");
        let c = choice(&p, &midea(&["t2", "g"])).unwrap();
        let first = &c.candidates[0];
        let places = &first.systems[0].outdoor.places;
        assert!(places.len() > 1);
        let done = write(&mut p, &c, first, 2, 7).unwrap();
        let e = p
            .mep
            .equipment
            .iter()
            .find(|e| e.id == done.outdoor[0])
            .unwrap();
        assert_eq!(e.pos_mm, places[1].modules[0].pos_mm);
        assert_eq!(e.chosen.as_ref().unwrap().gives_w, places[1].gives_w);
        assert_eq!(write(&mut p, &c, first, 9, 8), Err(NotWritten::NoPlace));
        let mut none = c.clone();
        none.candidates[0].systems[0].outdoor.places.clear();
        assert_eq!(
            write(&mut p, &none, &none.candidates[0], 1, 8),
            Err(NotWritten::NoGround("VRF-1".into()))
        );
    }
}
