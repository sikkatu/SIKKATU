// SPDX-License-Identifier: AGPL-3.0-or-later
//! The steel some members need, against another program (PR 5.2): `tests/member/dcNN.json`.

use std::path::PathBuf;

use serde::Deserialize;
use sikkatu_design::column::Way;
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
    forces: Acting,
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
