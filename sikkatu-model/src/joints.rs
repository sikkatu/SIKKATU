// SPDX-License-Identifier: AGPL-3.0-or-later
//! What is joined to what in the nets of the building services (PR 8.2): the drawing, the
//! answers and the checks ask this one place.
//!
//! Every end is a point of whole millimetres: the two ends of a run, the ports of a device or
//! an appliance, the point of a fitting. Ends of one net at one point meet ([`meetings`]). A
//! fitting joins all that meet there; without one two ends join each other, and a third has
//! nothing to join it. A millimetre apart is apart: programs that keep a list of connections
//! beside the lines show a pipe as joined while the list says that it is not.
//!
//! One net begins on another: the water that comes back to be heated again leaves the hot line
//! at a fitting of it.

use std::collections::BTreeMap;

use crate::ids::{EqpId, FitId, FxtId, NetId, SegId};
use crate::mep::{Fitting, Line, NetKind, PortName};
use crate::units::Xyz;
use crate::Project;

/// One end of something a medium flows through.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum End<'a> {
    Fitting(&'a FitId),
    Device(&'a EqpId, PortName),
    Appliance(&'a FxtId, PortName),
    /// The first point of a run: what flows comes in here.
    Start(&'a SegId),
    /// The last one: it goes out here.
    Finish(&'a SegId),
}

impl<'a> End<'a> {
    /// The element it is an end of.
    pub fn id(&self) -> &'a str {
        match self {
            End::Fitting(id) => id.as_str(),
            End::Device(id, _) => id.as_str(),
            End::Appliance(id, _) => id.as_str(),
            End::Start(id) | End::Finish(id) => id.as_str(),
        }
    }

    /// The port of a device or an appliance.
    pub fn port(&self) -> Option<PortName> {
        match self {
            End::Device(_, port) | End::Appliance(_, port) => Some(*port),
            _ => None,
        }
    }
}

/// What ends at one point of one net.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Meeting<'a> {
    /// The net; none where only ports meet and no run comes to them.
    pub net: Option<&'a NetId>,
    pub kind: NetKind,
    /// Of refrigerant: the line.
    pub line: Option<Line>,
    pub at: Xyz,
    /// In the order of [`End`]: a fitting first.
    pub ends: Vec<End<'a>>,
}

impl<'a> Meeting<'a> {
    /// The fitting that joins them; none where two stand at one point.
    pub fn fitting(&self) -> Option<&'a FitId> {
        let mut fittings = self.ends.iter().filter_map(|e| match e {
            End::Fitting(id) => Some(*id),
            _ => None,
        });
        let first = fittings.next()?;
        fittings.next().is_none().then_some(first)
    }

    /// The pairs of ends that are joined.
    pub fn joints(&self) -> Vec<(End<'a>, End<'a>)> {
        if self.fitting().is_some() {
            let first = self.ends[0];
            return self.ends[1..].iter().map(|e| (first, *e)).collect();
        }
        match self.ends[..] {
            [a, b] if !matches!(a, End::Fitting(_)) => vec![(a, b)],
            _ => Vec::new(),
        }
    }
}

/// A net with its kind, a line of it and a point.
type Place<'a> = (Option<&'a NetId>, NetKind, Option<Line>, Xyz);

/// Everything that ends somewhere, by the points where it does: in the order of the nets,
/// their lines and the points; ports no run comes to first.
pub fn meetings(p: &Project) -> Vec<Meeting<'_>> {
    const LINES: [Option<Line>; 5] = [
        None,
        Some(Line::Liquid),
        Some(Line::GasLow),
        Some(Line::GasHigh),
        Some(Line::Gas),
    ];
    let nets = &p.mep.nets;
    let kind = |id: &NetId| nets.iter().find(|n| &n.id == id).map(|n| n.kind);
    // The hot line that a return begins on, by its fitting.
    let leaves = |q: &Xyz| -> Option<Place> {
        let hot = |f: &&Fitting| f.pos_mm == *q && kind(&f.net) == Some(NetKind::HotWater);
        let f = p.mep.fittings.iter().find(hot)?;
        Some((Some(&f.net), NetKind::HotWater, None, *q))
    };
    let mut at: BTreeMap<Place, Vec<End>> = BTreeMap::new();
    for s in &p.mep.segments {
        let (Some(k), [first, .., last]) = (kind(&s.net), &s.path[..]) else {
            continue;
        };
        let start = (Some(&s.net), k, s.pipe, *first);
        let start = match k {
            NetKind::HotRecirc => leaves(first).unwrap_or(start),
            _ => start,
        };
        at.entry(start).or_default().push(End::Start(&s.id));
        let finish = (Some(&s.net), k, s.pipe, *last);
        at.entry(finish).or_default().push(End::Finish(&s.id));
    }
    // A fitting joins what it finds at its point, whatever the line.
    for f in &p.mep.fittings {
        let Some(k) = kind(&f.net) else { continue };
        let places = LINES.map(|line| (Some(&f.net), k, line, f.pos_mm));
        let here = places.iter().find(|q| at.contains_key(*q));
        let place = *here.unwrap_or(&places[0]);
        at.entry(place).or_default().push(End::Fitting(&f.id));
    }
    let devices = p.mep.equipment.iter().flat_map(|e| {
        let ports = e.ports.iter();
        ports.map(move |(name, q)| (End::Device(&e.id, *name), *name, *q))
    });
    let appliances = p.mep.fixtures.iter().flat_map(|x| {
        let ports = x.ports.iter();
        ports.map(move |(name, q)| (End::Appliance(&x.id, *name), *name, *q))
    });
    for (end, name, q) in devices.chain(appliances) {
        let (k, line) = (name.kind.net(), name.kind.line());
        // A run that does not say its line is not one a refrigerant port can join.
        let mut places = nets
            .iter()
            .filter(|n| n.kind == k)
            .map(|n| (Some(&n.id), k, line, q));
        let place = places.find(|q| at.contains_key(q));
        let place = place.unwrap_or((None, k, line, q));
        at.entry(place).or_default().push(end);
    }
    at.into_iter()
        .map(|((net, kind, line, at), mut ends)| {
            ends.sort();
            Meeting {
                net,
                kind,
                line,
                at,
                ends,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::{Timestamp, Title, Uuid};

    /// Two sinks on a cold line with a tee, a wc that a pipe misses by a millimetre, and a
    /// pump right on the outlet of a tank.
    fn nets() -> Project {
        let mut p = Project::new(
            Uuid::parse("00000000-0000-4000-8000-000000000001").unwrap(),
            Title::parse("nets").unwrap(),
            Timestamp::parse("2026-01-01T00:00:00Z").unwrap(),
        );
        p.mep = serde_json::from_value(serde_json::json!({
            "inputs": {},
            "openings": [],
            "nets": [
                {"id": "net-1", "kind": "cold_water"},
                {"id": "net-2", "kind": "hot_water"},
                {"id": "net-3", "kind": "refrigerant"},
            ],
            "segments": [
                {"id": "seg-1", "net": "net-1", "path": [[0, 0, 0], [1000, 0, 0]]},
                {"id": "seg-2", "net": "net-1", "path": [[1000, 0, 0], [1000, 0, 800]]},
                {"id": "seg-3", "net": "net-1", "path": [[1000, 0, 0], [2000, 0, 0]]},
                {"id": "seg-4", "net": "net-2", "path": [[1000, 0, 0], [500, 0, 0]]},
                {"id": "seg-5", "net": "net-3", "pipe": "liquid", "path": [[0, 0, 0], [0, 9, 0]]},
            ],
            "fittings": [{"id": "fit-1", "net": "net-1", "kind": "tee", "pos_mm": [1000, 0, 0]}],
            "fixtures": [
                {"id": "fxt-1", "kind": "washbasin", "pos_mm": [1000, 0, 0],
                 "ports": {"cold": [1000, 0, 800]}},
                {"id": "fxt-2", "kind": "wc", "pos_mm": [2000, 0, 0],
                 "ports": {"cold": [2001, 0, 0], "waste": [2000, 0, 0]}},
            ],
            "equipment": [
                {"id": "eqp-1", "kind": "tank", "pos_mm": [5000, 0, 0],
                 "ports": {"hot": [5000, 0, 900]}},
                {"id": "eqp-2", "kind": "pump", "pos_mm": [5000, 0, 900],
                 "ports": {"hot": [5000, 0, 900], "hot:2": [5000, 0, 1100]}},
                {"id": "eqp-3", "kind": "odu", "pos_mm": [0, 0, 0],
                 "ports": {"liquid": [0, 0, 0], "gas_low": [0, 9, 0]}},
            ],
        }))
        .unwrap();
        p
    }

    fn words(p: &Project) -> Vec<String> {
        let end = |e: &End| match e.port() {
            Some(port) => format!("{} {port}", e.id()),
            None => e.id().to_string(),
        };
        let mut out: Vec<String> = meetings(p)
            .iter()
            .flat_map(|m| m.joints())
            .map(|(a, b)| format!("{} - {}", end(&a), end(&b)))
            .collect();
        out.sort();
        out
    }

    #[test]
    fn what_is_at_one_point_of_one_net_is_joined() {
        assert_eq!(
            words(&nets()),
            [
                "eqp-1 hot - eqp-2 hot",
                "eqp-3 liquid - seg-5",
                "fit-1 - seg-1",
                "fit-1 - seg-2",
                "fit-1 - seg-3",
                "fxt-1 cold - seg-2",
            ]
        );
    }

    #[test]
    fn a_return_begins_on_the_hot_line() {
        let mut p = nets();
        let more: crate::mep::Mep = serde_json::from_value(serde_json::json!({
            "inputs": {}, "equipment": [], "fixtures": [], "openings": [],
            "nets": [{"id": "net-4", "kind": "hot_recirc"}],
            "segments": [
                {"id": "seg-6", "net": "net-2", "path": [[2000, 0, 0], [1000, 0, 0]]},
                {"id": "seg-7", "net": "net-4", "path": [[1000, 0, 0], [1000, 500, 0]]},
                {"id": "seg-8", "net": "net-4", "path": [[1000, 500, 0], [2000, 0, 0]]},
            ],
            "fittings": [{"id": "fit-2", "net": "net-2", "kind": "tee", "pos_mm": [1000, 0, 0]}],
        }))
        .unwrap();
        p.mep.nets.extend(more.nets);
        p.mep.segments.extend(more.segments);
        let of_the_return = |p: &Project| -> Vec<String> {
            let all = words(p).into_iter();
            all.filter(|x| x.contains("seg-7") || x.contains("seg-8"))
                .collect()
        };
        assert_eq!(
            of_the_return(&p),
            ["seg-8 - seg-7"],
            "the hot line has no fitting there"
        );
        p.mep.fittings.extend(more.fittings);
        assert_eq!(of_the_return(&p), ["fit-2 - seg-7", "seg-8 - seg-7"]);
    }

    #[test]
    fn three_ends_need_a_fitting() {
        let mut p = nets();
        p.mep.fittings.clear();
        let joined = words(&p);
        assert!(!joined.iter().any(|x| x.contains("seg-1")), "{joined:?}");
        let all = meetings(&p);
        let at = Xyz::new(1000, 0, 0);
        let m = all
            .iter()
            .find(|m| m.at == at && m.ends.len() == 3)
            .unwrap();
        assert!(m.fitting().is_none() && m.joints().is_empty());
        // Two fittings at one point are a mistake that joins nothing.
        let mut p = nets();
        let mut second = p.mep.fittings[0].clone();
        second.id = FitId::new(2);
        p.mep.fittings.push(second);
        assert!(!words(&p).iter().any(|x| x.contains("seg-1")));
    }
}
