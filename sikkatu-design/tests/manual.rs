// SPDX-License-Identifier: AGPL-3.0-or-later
//! The worked examples of the manual to the code (PR 5.1, PR 5.2): `tests/section/manual.json`.
//!
//! The manual reckons by limit forces, a rectangle of stresses in the compressed zone, and we
//! by the deformation model, which the code puts first: the two are to meet within 3 % where an
//! example gives the strength of a section, and bars an example chose for a moment are to hold
//! it. What follows a formula of the code (how much a moment grows as a column bends, a crack
//! that leans, the length of an anchorage) is to be the number of the example.

use serde::Deserialize;
use sikkatu_design::beam::shifted;
use sikkatu_design::column::Way;
use sikkatu_design::section::{Concrete, Section, Steel};
use sikkatu_design::shape::{Bar, Shape};
use sikkatu_design::shear::{Stirrups, Web};
use sikkatu_norms::package;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Strength {
    example: u32,
    #[serde(default)]
    rect: Option<[f64; 2]>,
    /// The web, the height, the flange on top.
    #[serde(default)]
    tee: Option<[f64; 4]>,
    /// The same with a flange below as well.
    #[serde(default)]
    ibeam: Option<[f64; 4]>,
    a_mm: f64,
    a1_mm: f64,
    as_mm2: f64,
    as1_mm2: f64,
    rb: f64,
    rs: f64,
    rsc: f64,
    n_kn: f64,
    m_knm: f64,
    by: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Grown {
    example: u32,
    b: f64,
    h: f64,
    a_mm: f64,
    as_mm2: f64,
    eb: f64,
    l0_mm: f64,
    n_kn: f64,
    m_knm: f64,
    nl_kn: f64,
    ml_knm: f64,
    eta: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Sheared {
    example: u32,
    b: f64,
    h0: f64,
    rbt: f64,
    rsw: f64,
    asw_mm2: f64,
    step_mm: f64,
    c_mm: f64,
    /// What the concrete over a crack takes times its length.
    mb_knm: f64,
    stirrups_kn: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Anchor {
    example: u32,
    d: f64,
    rs: f64,
    rbt: f64,
    anchor_mm: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Shift {
    example: u32,
    q_kn: f64,
    rsw: f64,
    asw_mm2: f64,
    step_mm: f64,
    d: f64,
    w_mm: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manual {
    strength: Vec<Strength>,
    grown: Vec<Grown>,
    shear: Vec<Sheared>,
    anchor: Vec<Anchor>,
    shift: Vec<Shift>,
}

fn manual() -> Manual {
    let file = concat!(env!("CARGO_MANIFEST_DIR"), "/../tests/section/manual.json");
    serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap()
}

fn near(got: f64, want: f64, by: f64, what: &str) {
    assert!((got / want - 1.0).abs() <= by, "{what}: {got}, not {want}");
}

impl Strength {
    fn shape(&self) -> Shape {
        let h = [
            self.rect.map(|r| r[1]),
            self.tee.map(|t| t[1]),
            self.ibeam.map(|t| t[1]),
        ];
        let h = h.into_iter().flatten().next().unwrap();
        let mut bars = vec![Bar {
            x: 0.0,
            y: -h / 2.0 + self.a_mm,
            area: self.as_mm2,
        }];
        if self.as1_mm2 > 0.0 {
            bars.push(Bar {
                x: 0.0,
                y: h / 2.0 - self.a1_mm,
                area: self.as1_mm2,
            });
        }
        if let Some([b, h]) = self.rect {
            return Shape::rect(b, h, bars).unwrap();
        }
        if let Some([b, h, bf, hf]) = self.tee {
            return Shape::tee(b, h, bf, hf, bars).unwrap();
        }
        let [b, h, bf, hf] = self.ibeam.unwrap();
        let (x, y, f, w) = (b / 2.0, h / 2.0, bf / 2.0, h / 2.0 - hf);
        let right = [[f, -y], [f, -w], [x, -w], [x, w], [f, w], [f, y]];
        let left = right.iter().rev().map(|p| [-p[0], p[1]]);
        Shape::new(right.into_iter().chain(left).collect(), bars).unwrap()
    }
}

#[test]
fn the_strength_of_sections() {
    let all = manual().strength;
    assert_eq!(all.len(), 12);
    for c in all {
        let concrete = Concrete {
            rb: c.rb,
            eps_red: 0.0015,
            eps_even: 0.002,
            eps_edge: 0.0035,
        };
        let steel = Steel {
            rs: c.rs,
            rsc: c.rsc,
            es: 2e5,
            eps_ult: 0.025,
        };
        let most = Section::new(c.shape(), concrete, steel).most(c.n_kn * 1e3, [0.0, 1.0]);
        let m = most.unwrap().m / 1e6;
        let what = format!("example {}", c.example);
        match c.by.as_str() {
            "strength" => near(m, c.m_knm, 0.03, &what),
            "holds" => assert!((1.0..1.15).contains(&(m / c.m_knm)), "{what}: {m}"),
            by => panic!("{by}"),
        }
    }
}

#[test]
fn a_moment_grows_as_the_column_bends() {
    let d = package("sp-ru").unwrap().details();
    for c in manual().grown {
        let arm = c.h - 2.0 * c.a_mm;
        let way = Way {
            b: c.b,
            h: c.h,
            steel_i: 2.0 * c.as_mm2 * (arm / 2.0) * (arm / 2.0),
            arm,
        };
        let height = c.l0_mm / d.height.share;
        let long = [c.nl_kn * 1e3, c.ml_knm * 1e6];
        let grown = way.grown(d, [c.eb, 2e5], height, c.n_kn * 1e3, c.m_knm * 1e6, long);
        let (m, eta) = grown.unwrap();
        let what = format!("example {}", c.example);
        assert!((eta - c.eta).abs() < 6e-4, "{what}: {eta}, not {}", c.eta);
        near(m, c.m_knm * 1e6 * eta, 1e-12, &what);
    }
}

#[test]
fn a_crack_that_leans() {
    let by = &package("sp-ru").unwrap().sections().shear;
    for c in manual().shear {
        let web = Web {
            b: c.b,
            h0: c.h0,
            rb: 14.5,
            rbt: c.rbt,
            along: 0.0,
        };
        let ties = Stirrups {
            area: c.asw_mm2,
            step: c.step_mm,
            rsw: c.rsw,
        };
        let crack = web.crack(by, Some(&ties), c.c_mm);
        let what = format!("example {}", c.example);
        near(crack.concrete * c.c_mm / 1e6, c.mb_knm, 1e-3, &what);
        near(crack.stirrups / 1e3, c.stirrups_kn, 2e-3, &what);
    }
}

/// The manual takes whole diameters: 47 of them, 34.
#[test]
fn how_far_a_bar_goes_on() {
    let d = package("sp-ru").unwrap().details();
    for c in manual().anchor {
        let whole = d.whole_length(c.d, true, c.rs, c.rbt);
        let what = format!("example {}", c.example);
        assert!((whole - c.anchor_mm).abs() <= c.d / 2.0, "{what}: {whole}");
        assert_eq!(d.anchored(c.d, whole, 1.0), whole, "{what}");
    }
    for c in manual().shift {
        let w = shifted(c.q_kn * 1e3, c.rsw * c.asw_mm2 / c.step_mm, c.d);
        near(w, c.w_mm, 2e-3, &format!("example {}", c.example));
    }
}
