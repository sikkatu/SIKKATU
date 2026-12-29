// SPDX-License-Identifier: AGPL-3.0-or-later
//! What one element of the building services is (`mep.explain`): what it is called, where it
//! is, how large, what it is joined to and what has made it. Nothing is reckoned anew: it is
//! the model in words, a line for each thing there is to say, in the language of the call.

use std::collections::BTreeMap;

use serde::Deserialize;
use sikkatu_model::joints::{meetings, End};
use sikkatu_model::lang::{list_sep, num, object, unit, ByLang, TextFile};
use sikkatu_model::mep::{
    Equipment, EquipmentKind, FittingKind, FixtureKind, Hole, HostId, Line, MepOpening, NetKind,
    OpeningFor, PipeMaterial, PortKind, Ports, RunLevel, Segment, Size, ValveKind,
};
use sikkatu_model::{Mm, NetId, Origin, Project, SpcId, Xyz};

use crate::{decimals, plain};

/// The words of the services (`data/texts_<lang>.json`, object `mep`).
#[derive(Deserialize)]
struct Words {
    /// How a line is made of its `{label}` and its `{text}`.
    line: String,
    labels: BTreeMap<Label, String>,
    equipment: BTreeMap<EquipmentKind, String>,
    valve: BTreeMap<ValveKind, String>,
    net: BTreeMap<NetKind, String>,
    run: BTreeMap<Line, String>,
    fitting: BTreeMap<FittingKind, String>,
    fixture: BTreeMap<FixtureKind, String>,
    opening: BTreeMap<OpeningFor, String>,
    port: BTreeMap<PortKind, String>,
    material: BTreeMap<PipeMaterial, String>,
    level: BTreeMap<RunLevel, String>,
    phrases: Phrases,
}

/// What a line tells.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Label {
    What,
    Net,
    Room,
    /// The height of its underside.
    Under,
    /// The height of its middle.
    Axis,
    Size,
    Length,
    Fall,
    Joined,
    Open,
    From,
    To,
    Consists,
    Charge,
    Host,
    Middle,
    Serves,
    Sleeve,
    Pack,
    Locked,
    Made,
    /// Of an indoor unit: what it looks like.
    Form,
    /// By what numbers it was chosen.
    Needed,
    Index,
    Loads,
}

#[derive(Deserialize)]
struct Phrases {
    /// A `{name}` with the `{id}` it has.
    of_id: String,
    round: String,
    wall: String,
    insulation: String,
    /// So many millimetres by the metre.
    fall: String,
    /// Of an end: it meets nothing.
    nothing: String,
    consists: String,
    charge: String,
    in_wall: String,
    in_slab: String,
    in_footing: String,
    /// So far along a wall and so high over the floor of its storey.
    along_wall: String,
    /// So far along a grade beam and so high over 0.000.
    along_beam: String,
    in_plan: String,
    sleeve: String,
    locked: String,
    /// The rule that made it and the line of the journal.
    made: String,
    made_user: String,
    made_external: String,
}

fn words() -> &'static Words {
    static W: ByLang<Words> = ByLang::new();
    object(TextFile::Texts, "mep", &W)
}

/// `text` with each `{name}` of `values` in its place.
fn fill(text: &str, values: &[(&str, &str)]) -> String {
    let put = |t: String, (name, v): &(&str, &str)| t.replace(&format!("{{{name}}}"), v);
    values.iter().fold(text.to_string(), put)
}

fn word<K: Ord>(of: &BTreeMap<K, String>, k: K) -> String {
    of.get(&k).cloned().unwrap_or_default()
}

fn metres(mm: f64) -> String {
    format!("{} {}", plain(mm / 1000.0), unit("m"))
}

fn mm(v: f64) -> String {
    format!("{} {}", plain(v), unit("mm"))
}

/// A height over 0.000, m, with all its millimetres.
fn height(z: Mm) -> String {
    let sign = if z.0 > 0 { "+" } else { "" };
    format!("{sign}{} {}", decimals(z.0 as f64 / 1000.0), unit("m"))
}

/// The lines that are said of one element.
struct Told<'a> {
    p: &'a Project,
    lines: Vec<String>,
}

impl Told<'_> {
    fn say(&mut self, label: Label, text: impl AsRef<str>) {
        let w = words();
        let label = word(&w.labels, label);
        let line = fill(&w.line, &[("label", &label), ("text", text.as_ref())]);
        self.lines.push(line);
    }

    fn what(&mut self, name: &str, model: Option<&String>, id: &str) {
        let name = [Some(name), model.map(String::as_str)];
        let name: Vec<&str> = name.into_iter().flatten().collect();
        self.say(Label::What, of_id(&name.join(" "), id));
    }

    fn net(&mut self, id: &NetId) {
        self.say(Label::Net, net_name(self.p, id));
    }

    fn room(&mut self, id: Option<&SpcId>) {
        let Some(id) = id else { return };
        let room = self.p.arch.spaces.iter().find(|s| &s.id == id);
        let name = room.map_or("", |s| s.name.as_str());
        self.say(Label::Room, of_id(name, id.as_str()));
    }

    /// The underside of a device, and its three sides.
    fn stands(&mut self, at: Xyz, size: Option<[Mm; 3]>) {
        self.say(Label::Under, height(at.2));
        if let Some(s) = size {
            let sides = s.map(|v| v.0.to_string()).join(" \u{d7} ");
            self.say(Label::Size, format!("{sides} {}", unit("mm")));
        }
    }

    /// What the ports of a device or an appliance are joined to.
    fn ports(&mut self, id: &str, ports: &Ports) {
        let met = meets(self.p, id);
        let mut open = Vec::new();
        for name in ports.keys() {
            let mut port = word(&words().port, name.kind);
            if name.n > 0 {
                port = format!("{port} {}", name.n);
            }
            let here = met.iter().find(|(e, _)| e.port() == Some(*name));
            match here.filter(|(_, others)| !others.is_empty()) {
                Some((_, others)) => {
                    self.say(Label::Joined, format!("{port} \u{2014} {}", list(others)))
                }
                None => open.push(port),
            }
        }
        if !open.is_empty() {
            self.say(Label::Open, list(&open));
        }
    }

    /// What an indoor unit looks like, and the outlet of the box it hangs on.
    fn form(&mut self, e: &Equipment) {
        if let Some(form) = e.form {
            self.say(Label::Form, crate::vrf::told::form(form));
        }
        if let Some(port) = &e.port {
            let name = element_name(self.p, port.of.as_str());
            self.say(Label::Joined, format!("{name}, {}", port.n));
        }
    }

    /// By what numbers an air conditioner was chosen, and by what loads.
    fn chosen(&mut self, e: &Equipment) {
        let Some(c) = &e.chosen else { return };
        self.say(Label::Needed, crate::vrf::told::chosen(c));
        self.say(Label::Index, crate::vrf::told::index(c));
        let loads = self.p.mep.by_loads.as_ref();
        if let Some(text) = loads.and_then(crate::vrf::told::by_loads) {
            self.say(Label::Loads, text);
        }
    }

    fn pack(&mut self, pack: Option<&String>) {
        if let Some(pack) = pack {
            self.say(Label::Pack, pack);
        }
    }

    fn ends(&mut self, locked: bool, origin: Option<&Origin>) {
        let w = words();
        if locked {
            self.say(Label::Locked, &w.phrases.locked);
        }
        if let Some(o) = origin {
            let how = match o.rule.as_str() {
                "user" => &w.phrases.made_user,
                "external" => &w.phrases.made_external,
                _ => &w.phrases.made,
            };
            let line = o.op.to_string();
            self.say(
                Label::Made,
                fill(how, &[("rule", &o.rule), ("line", &line)]),
            );
        }
    }
}

fn list(items: &[String]) -> String {
    items.join(list_sep())
}

/// A name with the id it has: the id alone when there is no name.
fn of_id(name: &str, id: &str) -> String {
    if name.is_empty() {
        return id.to_string();
    }
    fill(&words().phrases.of_id, &[("name", name), ("id", id)])
}

fn net_name(p: &Project, id: &NetId) -> String {
    let Some(net) = p.mep.net(id) else {
        return id.to_string();
    };
    let kind = word(&words().net, net.kind);
    let name = match &net.system {
        Some(system) => list(&[system.clone(), kind]),
        None => kind,
    };
    of_id(&name, id.as_str())
}

/// What a device is: of a valve what it does.
pub(crate) fn device_word(e: &Equipment) -> String {
    match e.valve {
        Some(v) => word(&words().valve, v),
        None => word(&words().equipment, e.kind),
    }
}

/// What a run is: the line of refrigerant, else what its net carries.
fn run_word(p: &Project, s: &Segment) -> String {
    let net = || p.mep.net(&s.net).map(|n| word(&words().net, n.kind));
    let line = s.pipe.map(|l| word(&words().run, l));
    line.or_else(net).unwrap_or_default()
}

/// A device, an appliance, a fitting or a run by what it is and its id.
fn element_name(p: &Project, id: &str) -> String {
    let (w, m) = (words(), &p.mep);
    let device = m.equipment.iter().find(|e| e.id.as_str() == id);
    let appliance = m.fixtures.iter().find(|f| f.id.as_str() == id);
    let fitting = m.fittings.iter().find(|f| f.id.as_str() == id);
    let run = m.segments.iter().find(|s| s.id.as_str() == id);
    let name = device
        .map(device_word)
        .or_else(|| appliance.map(|f| word(&w.fixture, f.kind)))
        .or_else(|| fitting.map(|f| word(&w.fitting, f.kind)))
        .or_else(|| run.map(|s| run_word(p, s)));
    of_id(&name.unwrap_or_default(), id)
}

/// The ends of the element `id`, each with the names of what it is joined to.
fn meets<'a>(p: &'a Project, id: &str) -> Vec<(End<'a>, Vec<String>)> {
    let mut out: Vec<(End, Vec<String>)> = Vec::new();
    for m in meetings(p) {
        for (a, b) in m.joints() {
            for (own, other) in [(a, b), (b, a)] {
                if own.id() != id {
                    continue;
                }
                let name = element_name(p, other.id());
                match out.iter_mut().find(|(e, _)| *e == own) {
                    Some((_, others)) => others.push(name),
                    None => out.push((own, vec![name])),
                }
            }
        }
    }
    out
}

/// The outside of a pipe or a duct with its walls, what it is made of and what is round it.
fn pipe(s: &Segment) -> Option<String> {
    let w = words();
    let mut parts = vec![match s.size()? {
        Size::Round(d) => fill(&w.phrases.round, &[("d", &mm(d))]),
        Size::Rect(a, b) => format!("{} \u{d7} {}", plain(a), mm(b)),
    }];
    let part = |form: &str, v: f64| fill(form, &[("v", &mm(v))]);
    parts.extend(s.wall_mm.map(|v| part(&w.phrases.wall, v.0)));
    parts.extend(s.material.map(|m| word(&w.material, m)));
    parts.extend(s.insulation_mm.map(|v| part(&w.phrases.insulation, v.0)));
    Some(list(&parts))
}

fn hole(h: Hole) -> String {
    match h {
        Hole::Round(r) => fill(&words().phrases.round, &[("d", &mm(r.d_mm.0 as f64))]),
        Hole::Rect(r) => format!("{} \u{d7} {}", r.w_mm.0, mm(r.h_mm.0 as f64)),
    }
}

/// Where the middle of an opening is in its host.
fn middle(o: &MepOpening) -> Option<String> {
    let phrases = &words().phrases;
    match (o.offset_mm, o.axis_z_mm, o.x_mm, o.y_mm) {
        (Some(along), Some(z), ..) => {
            let along = metres(along.0 as f64);
            let (how, z) = match o.host {
                HostId::Wall(_) => (&phrases.along_wall, metres(z.0 as f64)),
                _ => (&phrases.along_beam, height(z)),
            };
            Some(fill(how, &[("along", &along), ("z", &z)]))
        }
        (_, _, Some(x), Some(y)) => {
            let (x, y) = (metres(x.0 as f64), metres(y.0 as f64));
            Some(fill(&phrases.in_plan, &[("x", &x), ("y", &y)]))
        }
        _ => None,
    }
}

/// What the element `id` of the services is, a line for each thing there is to say of it; none
/// when they have no such element.
pub fn explain(p: &Project, id: &str) -> Option<Vec<String>> {
    let (w, m) = (words(), &p.mep);
    let mut t = Told {
        p,
        lines: Vec::new(),
    };
    if let Some(e) = m.equipment.iter().find(|e| e.id.as_str() == id) {
        t.what(&device_word(e), e.model.as_ref(), id);
        t.form(e);
        t.room(e.room.as_ref());
        t.stands(e.pos_mm, e.size_mm);
        t.ports(id, &e.ports);
        t.chosen(e);
        t.pack(e.pack.as_ref());
        t.ends(e.locked, e.origin.as_ref());
    } else if let Some(x) = m.fixtures.iter().find(|x| x.id.as_str() == id) {
        t.what(&word(&w.fixture, x.kind), x.model.as_ref(), id);
        t.room(x.room.as_ref());
        t.stands(x.pos_mm, x.size_mm);
        t.ports(id, &x.ports);
        t.ends(x.locked, x.origin.as_ref());
    } else if let Some(s) = m.segments.iter().find(|s| s.id.as_str() == id) {
        let kind = m.net(&s.net).map(|n| n.kind);
        t.what(&run_word(p, s), None, id);
        t.net(&s.net);
        if let Some(pipe) = pipe(s) {
            t.say(Label::Size, pipe);
        }
        let level = s.level.map(|l| word(&w.level, l));
        let length = [Some(metres(s.length())), level];
        t.say(
            Label::Length,
            list(&length.into_iter().flatten().collect::<Vec<_>>()),
        );
        if let Some(fall) = s
            .least_fall()
            .filter(|_| kind.is_some_and(NetKind::by_gravity))
        {
            t.say(Label::Fall, fill(&w.phrases.fall, &[("v", &mm(fall))]));
        }
        let met = meets(p, id);
        for (label, end) in [
            (Label::From, End::Start(&s.id)),
            (Label::To, End::Finish(&s.id)),
        ] {
            let others = met.iter().find(|(e, _)| *e == end);
            let others = others.map_or(w.phrases.nothing.clone(), |(_, others)| list(others));
            t.say(label, others);
        }
        t.ends(false, s.origin.as_ref());
    } else if let Some(f) = m.fittings.iter().find(|f| f.id.as_str() == id) {
        t.what(&word(&w.fitting, f.kind), f.model.as_ref(), id);
        t.net(&f.net);
        t.say(Label::Axis, height(f.pos_mm.2));
        let others: Vec<String> = meets(p, id).into_iter().flat_map(|(_, o)| o).collect();
        match others.is_empty() {
            true => t.say(Label::Open, &w.phrases.nothing),
            false => t.say(Label::Joined, list(&others)),
        }
        t.ends(false, f.origin.as_ref());
    } else if let Some(o) = m.openings.iter().find(|o| o.id.as_str() == id) {
        t.what(&word(&w.opening, o.kind), None, id);
        let host = match &o.host {
            HostId::Wall(_) => &w.phrases.in_wall,
            HostId::Slab(_) => &w.phrases.in_slab,
            HostId::Footing(_) => &w.phrases.in_footing,
        };
        t.say(Label::Host, fill(host, &[("id", o.host.as_str())]));
        t.say(Label::Size, hole(o.shape));
        if let Some(at) = middle(o) {
            t.say(Label::Middle, at);
        }
        if !o.serves.is_empty() {
            let of: Vec<String> = o
                .serves
                .iter()
                .map(|s| element_name(p, s.as_str()))
                .collect();
            t.say(Label::Serves, list(&of));
        }
        if let Some(s) = &o.sleeve {
            let v = [
                ("d", mm(s.od_mm.0)),
                ("wall", mm(s.wall_mm.0)),
                ("length", mm(s.length_mm.0 as f64)),
                ("material", word(&w.material, s.material)),
            ];
            let v: Vec<(&str, &str)> = v.iter().map(|(name, v)| (*name, v.as_str())).collect();
            t.say(Label::Sleeve, fill(&w.phrases.sleeve, &v));
        }
        t.ends(o.locked, o.origin.as_ref());
    } else {
        let n = m.nets.iter().find(|n| n.id.as_str() == id)?;
        t.what(&word(&w.net, n.kind), n.system.as_ref(), id);
        let runs = m.segments.iter().filter(|s| s.net == n.id);
        let length: f64 = runs.clone().map(Segment::length).sum();
        let fittings = m.fittings.iter().filter(|f| f.net == n.id).count();
        let v = [
            ("runs", runs.count().to_string()),
            ("fittings", fittings.to_string()),
            ("length", format!("{} {}", num(length / 1000.0), unit("m"))),
        ];
        let v: Vec<(&str, &str)> = v.iter().map(|(name, v)| (*name, v.as_str())).collect();
        t.say(Label::Consists, fill(&w.phrases.consists, &v));
        if let Some(c) = n.charge_kg {
            let kg = plain(c.r1.0 + c.r2.0 + c.r3.0);
            t.say(Label::Charge, fill(&w.phrases.charge, &[("kg", &kg)]));
        }
        t.pack(n.pack.as_ref());
        t.ends(false, n.origin.as_ref());
    }
    Some(t.lines)
}
