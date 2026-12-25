// SPDX-License-Identifier: AGPL-3.0-or-later
//! The steel some members need, against another program (PR 5.2): `tests/member/dcNN.json`.

use std::path::PathBuf;

use serde::Deserialize;
use sikkatu_design::column::Way;
use sikkatu_design::plate::{asked, BOTTOM, TOP};
use sikkatu_design::punch::Press;
use sikkatu_design::section::{Concrete, Forces, Section, Steel};
use sikkatu_design::shape::{Bar, Shape};
use sikkatu_design::shear::Web;
use sikkatu_norms::package;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rect {
    b_mm: f64,
    h_mm: f64,
    a_mm: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Cube {
    rb_mpa: f64,
    rbt_mpa: f64,
    eb_mpa: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Bars {
    rs_mpa: f64,
    rsc_mpa: f64,
    es_mpa: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Ties {
    rsw_mpa: f64,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
struct Acting {
    bottom_knm: f64,
    top_knm: f64,
    q_kn: f64,
    n_kn: f64,
    mx_knm: f64,
    my_knm: f64,
    n_long_kn: f64,
    mx_long_knm: f64,
    my_long_knm: f64,
    /// Of a slab: along X, along Y and the twisting one, by the metre.
    x_knm: f64,
    y_knm: f64,
    xy_knm: f64,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
struct Expected {
    as_bottom_mm2: Option<f64>,
    as_top_mm2: Option<f64>,
    asw_per_m_mm2: Option<f64>,
    as_total_mm2: Option<f64>,
    eta_x: Option<f64>,
    eta_y: Option<f64>,
    x_bottom_knm: Option<f64>,
    y_bottom_knm: Option<f64>,
    as_x_bottom_mm2: Option<f64>,
    as_y_bottom_mm2: Option<f64>,
    as_x_top_mm2: Option<f64>,
    as_y_top_mm2: Option<f64>,
    shear_used: Option<f64>,
}

/// What presses on a raft.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Presses {
    what: String,
    side_mm: f64,
    /// From its face to two edges of the raft; far from them when there is none.
    #[serde(default)]
    to_edges_mm: Option<f64>,
    kn: f64,
    used: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Member {
    element: String,
    section: Rect,
    concrete: Cube,
    steel: Bars,
    #[serde(default)]
    ties: Option<Ties>,
    #[serde(default)]
    l0_mm: Option<f64>,
    #[serde(default)]
    forces: Acting,
    #[serde(default)]
    presses: Vec<Presses>,
    #[serde(default)]
    expected: Expected,
}

impl Member {
    fn read(name: &str) -> Member {
        let dir = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../tests/member"));
        let text = std::fs::read_to_string(dir.join(format!("{name}.json"))).unwrap();
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("{name}: {e}"))
    }

    fn section(&self, bars: Vec<Bar>) -> Section {
        let concrete = Concrete {
            rb: self.concrete.rb_mpa,
            eps_red: 0.0015,
            eps_even: 0.002,
            eps_edge: 0.0035,
        };
        let steel = Steel {
            rs: self.steel.rs_mpa,
            rsc: self.steel.rsc_mpa,
            es: self.steel.es_mpa,
            eps_ult: 0.025,
        };
        let shape = Shape::rect(self.section.b_mm, self.section.h_mm, bars).unwrap();
        Section::new(shape, concrete, steel)
    }

    /// The steel at the bottom that carries `m`, kN·m.
    fn needs(&self, m: f64) -> f64 {
        let y = -self.section.h_mm / 2.0 + self.section.a_mm;
        least(|area| {
            let bar = Bar { x: 0.0, y, area };
            self.section(vec![bar]).holds(&Forces::kn(0.0, m, 0.0))
        })
    }

    /// Of a column with `steel` in its four corners: whether it holds, and by how much its two
    /// moments grow.
    fn stands(&self, steel: f64) -> (bool, [f64; 2]) {
        let (s, f) = (&self.section, &self.forces);
        let d = package("sp-ru").unwrap().details();
        let e = [self.concrete.eb_mpa, self.steel.es_mpa];
        let height = self.l0_mm.unwrap() / d.height.share;
        let grown = |b: f64, h: f64, m: f64, long: f64| {
            let arm = h - 2.0 * s.a_mm;
            let way = Way {
                b,
                h,
                steel_i: steel * arm * arm / 4.0,
                arm,
            };
            let long = [f.n_long_kn * 1e3, long * 1e6];
            way.grown(d, e, height, f.n_kn * 1e3, m * 1e6, long)
                .unwrap()
        };
        let (mx, eta_x) = grown(s.b_mm, s.h_mm, f.mx_knm, f.mx_long_knm);
        let (my, eta_y) = grown(s.h_mm, s.b_mm, f.my_knm, f.my_long_knm);
        let (x, y) = (s.b_mm / 2.0 - s.a_mm, s.h_mm / 2.0 - s.a_mm);
        let corners = [(-x, -y), (x, -y), (x, y), (-x, y)];
        let area = steel / 4.0;
        let bars = corners.map(|(x, y)| Bar { x, y, area }).to_vec();
        let n = f.n_kn * 1e3;
        let holds = self.section(bars).holds(&Forces { n, mx, my });
        (holds, [eta_x, eta_y])
    }
}

/// The least steel with which `holds` is so.
fn least(holds: impl Fn(f64) -> bool) -> f64 {
    let (mut lo, mut hi) = (1.0, 20e3);
    assert!(holds(hi) && !holds(lo));
    for _ in 0..60 {
        let mid = (lo + hi) / 2.0;
        (lo, hi) = if holds(mid) { (lo, mid) } else { (mid, hi) };
    }
    hi
}

/// Within half a percent; the row of the table of references allows three.
fn near(got: f64, want: f64, what: &str) {
    assert!(
        (got - want).abs() <= 0.005 * want + 0.1,
        "{what}: {got}, not {want}"
    );
}

#[test]
fn member_hand_cases() {
    let by = &package("sp-ru").unwrap().sections().shear;
    for name in ["dc01", "dc02", "dc03", "dc04", "dc08"] {
        let m = Member::read(name);
        let (s, f, x) = (&m.section, &m.forces, &m.expected);
        if m.element == "column" {
            let steel = least(|steel| m.stands(steel).0);
            near(steel, x.as_total_mm2.unwrap(), name);
            let eta = m.stands(steel).1;
            near(eta[0], x.eta_x.unwrap(), name);
            near(eta[1], x.eta_y.unwrap(), name);
            continue;
        }
        near(m.needs(f.bottom_knm), x.as_bottom_mm2.unwrap(), name);
        if let Some(want) = x.as_top_mm2 {
            near(m.needs(f.top_knm), want, name);
        }
        let web = Web {
            b: s.b_mm,
            h0: s.h_mm - s.a_mm,
            rb: m.concrete.rb_mpa,
            rbt: m.concrete.rbt_mpa,
            along: 0.0,
        };
        let needs = web.needs(by, f.q_kn * 1e3).unwrap();
        let by_metre = needs / m.ties.as_ref().unwrap().rsw_mpa * 1000.0;
        near(by_metre, x.asw_per_m_mm2.unwrap(), name);
    }
}

/// What the bars of a slab along X and along Y take at its bottom and at its top, with the
/// twisting moment in it, and the steel for that.
#[test]
fn slab_hand_case() {
    let m = Member::read("dc05");
    let (f, x) = (&m.forces, &m.expected);
    let takes = |of: f64, face: usize| asked([of, of], f.xy_knm, face);
    let steel = |of: f64| if of > 0.0 { m.needs(of) } else { 0.0 };
    for (of, knm, bottom, top) in [
        (f.x_knm, x.x_bottom_knm, x.as_x_bottom_mm2, x.as_x_top_mm2),
        (f.y_knm, x.y_bottom_knm, x.as_y_bottom_mm2, x.as_y_top_mm2),
    ] {
        assert_eq!(Some(takes(of, BOTTOM)), knm);
        near(steel(takes(of, BOTTOM)), bottom.unwrap(), "dc05, bottom");
        near(steel(takes(of, TOP)), top.unwrap(), "dc05, top");
    }
}

/// A strip of a raft between piles: its steel, and the shear its concrete carries alone.
#[test]
fn raft_strip_hand_case() {
    let m = Member::read("dc10");
    let (s, f, x) = (&m.section, &m.forces, &m.expected);
    near(
        m.needs(f.bottom_knm),
        x.as_bottom_mm2.unwrap(),
        "dc10, bottom",
    );
    near(m.needs(f.top_knm), x.as_top_mm2.unwrap(), "dc10, top");
    let least = package("sp-ru").unwrap().sections().shear.least;
    let able = least * m.concrete.rbt_mpa * s.b_mm * (s.h_mm - s.a_mm);
    let used = f.q_kn * 1e3 / able;
    assert!((used - x.shear_used.unwrap()).abs() < 1e-3, "{used}");
}

/// What presses on a raft: a column and a pile far from its edges, and a pile in its corner.
#[test]
fn punching_hand_cases() {
    let m = Member::read("dc09");
    assert_eq!(m.presses.len(), 3);
    let off = package("sp-ru").unwrap().sections().punch;
    for p in &m.presses {
        let near_edge = p.to_edges_mm.map_or(f64::INFINITY, |v| v + p.side_mm / 2.0);
        let press = Press {
            id: p.what.clone(),
            at: [0.0; 2],
            size: [p.side_mm; 2],
            from_below: p.what != "column",
            inside: 0.0,
            force: p.kn * 1e3,
            turns: [0.0; 2],
            edges: [[near_edge, f64::INFINITY]; 2],
        };
        let used = press.used(m.section.h_mm - m.section.a_mm, m.concrete.rbt_mpa, off);
        assert!((used / p.used - 1.0).abs() < 1e-3, "{}: {used}", p.what);
    }
}
