// SPDX-License-Identifier: AGPL-3.0-or-later
//! The words of the frame of a roof in the current language: `data/texts_*.json`, object
//! `rafters`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use sikkatu_model::lang::{list_sep, num, num2, object, ByLang, TextFile};
use sikkatu_model::rafters::{
    Bolted, Detail, Fix, Joint, JointKind, Made, PartKind, RafterKind, RoofFrame, What, Why,
};

use crate::sheet::fill;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Words {
    parts: BTreeMap<String, String>,
    /// Those of them that are called otherwise of steel.
    steel_parts: BTreeMap<String, String>,
    joints: BTreeMap<String, String>,
    /// What a thing on a drawing is: over the line of its note, and under it.
    told: BTreeMap<String, [String; 2]>,
    fixes: BTreeMap<String, String>,
    buys: BTreeMap<String, String>,
    /// The steel that is cut for the joints.
    pieces: BTreeMap<String, String>,
    made: BTreeMap<String, String>,
    why: BTreeMap<String, String>,
    material: BTreeMap<String, String>,
    heads: BTreeMap<String, String>,
    columns: BTreeMap<String, String>,
    forces: BTreeMap<String, String>,
    notes: BTreeMap<String, String>,
}

pub fn words() -> &'static Words {
    static W: ByLang<Words> = ByLang::new();
    object(TextFile::Texts, "rafters", &W)
}

/// The name of a value in a file: `hip_foot`.
fn key<T: Serialize>(v: T) -> String {
    let v = serde_json::to_value(v).unwrap_or_default();
    v.as_str().unwrap_or_default().to_string()
}

pub fn mm(v: f64) -> String {
    format!("{}", v.round() as i64)
}

fn of(map: &BTreeMap<String, String>, k: &str) -> String {
    map.get(k).cloned().unwrap_or_else(|| k.to_string())
}

impl Words {
    pub fn part(&self, k: PartKind, m: RafterKind) -> String {
        let steel = self
            .steel_parts
            .get(&key(k))
            .filter(|_| m == RafterKind::Steel);
        steel.cloned().unwrap_or_else(|| of(&self.parts, &key(k)))
    }

    pub fn joint(&self, k: JointKind) -> String {
        of(&self.joints, &key(k))
    }

    /// The place where a valley ends at the ridges of two wings.
    pub fn top_of_valley(&self) -> String {
        let k = JointKind::HipTop.named(Some(PartKind::Valley));
        k.map_or(String::new(), |k| of(&self.joints, k))
    }

    pub fn why(&self, w: Why) -> String {
        of(&self.why, &key(w))
    }

    pub fn told(&self, k: &str, vars: &[(&str, String)]) -> [String; 2] {
        let two = self.told.get(k).cloned().unwrap_or_default();
        two.map(|t| fill(&t, vars))
    }

    pub fn head(&self, k: &str) -> String {
        of(&self.heads, k)
    }

    pub fn column(&self, k: &str) -> String {
        of(&self.columns, k)
    }

    pub fn note(&self, k: &str) -> String {
        of(&self.notes, k)
    }

    pub fn buy(&self, k: &str) -> String {
        of(&self.buys, k)
    }

    pub fn piece(&self, k: What) -> String {
        of(&self.pieces, &key(k))
    }

    /// The beginning of the name of a thing to buy, before its sizes.
    pub fn buy_head(&self, k: &str) -> String {
        let all = self.buy(k);
        all.split('{').next().unwrap_or_default().to_string()
    }

    pub fn title(&self, f: &RoofFrame) -> String {
        let vars = [
            ("material", of(&self.material, &key(f.material))),
            ("step", f.spacing_mm.to_string()),
        ];
        fill(&self.head("title"), &vars)
    }

    /// The forces of a joint that are worth a word.
    pub fn forces(&self, j: &Joint) -> String {
        let all = [
            ("press", Some(j.press_kn)),
            ("pull", Some(j.pull_kn)),
            ("shear", Some(j.shear_kn)),
            ("moment", j.m_knm),
        ];
        let told: Vec<String> = all
            .into_iter()
            .filter_map(|(k, v)| Some((k, v.filter(|v| *v >= 0.05)?)))
            .map(|(k, v)| fill(&of(&self.forces, k), &[("v", num2(v))]))
            .collect();
        told.join(list_sep())
    }

    /// A section, and of what the yard sells it is cut where it is a level plate of another
    /// height.
    pub fn of_stock(&self, k: PartKind, m: &Made) -> String {
        let from = self.stock(k, m);
        if let [one] = &from[..] {
            if one.h_mm - m.h_mm < 0.5 {
                return self.made(m);
            }
        }
        let from: Vec<String> = from.iter().map(|p| self.made(p)).collect();
        let sizes = [
            ("b", mm(m.b_mm)),
            ("h", mm(m.h_mm)),
            ("from", from.join(" + ")),
        ];
        self.cut("cut", &sizes)
    }

    /// What the yard sells a member is made of: a level plate of any height of timbers one on
    /// another, the top one planed.
    pub fn stock(&self, k: PartKind, m: &Made) -> Vec<Made> {
        const STEP_MM: f64 = 50.0;
        const HIGHEST_MM: f64 = 200.0;
        /// What is left of the top one is no thin strip.
        const LEAST_MM: f64 = 40.0;
        if k != PartKind::Plate || m.t_mm.is_some() {
            return vec![m.clone()];
        }
        let mut left = m.h_mm;
        let mut out = Vec::new();
        while left > 0.5 {
            let over = left - HIGHEST_MM;
            let h_mm = if over > 0.5 && over < LEAST_MM {
                HIGHEST_MM - STEP_MM
            } else {
                ((left / STEP_MM - 0.01).ceil() * STEP_MM).min(HIGHEST_MM)
            };
            left -= h_mm;
            out.push(Made { h_mm, ..m.clone() });
        }
        out
    }

    /// How a member is cut.
    pub fn cut(&self, k: &str, sizes: &[(&str, String)]) -> String {
        fill(&of(&self.made, k), sizes)
    }

    /// The name of a joint with the member it is of.
    pub fn joint_of(&self, j: &Joint, m: RafterKind) -> String {
        if j.of == Some(PartKind::Lookout) {
            return of(&self.joints, "gable");
        }
        self.of_member(
            self.joint(j.kind),
            (j.kind, j.of, m),
            j.made.as_ref(),
            &j.marks,
        )
    }

    /// The name of a joint with the member it is of, its section, and the marks of those it is
    /// of where it is not of all of them.
    fn of_member(
        &self,
        name: String,
        (kind, of, material): (JointKind, Option<PartKind>, RafterKind),
        made: Option<&Made>,
        marks: &[String],
    ) -> String {
        // Two pieces of a timber beam meet on the head of a post.
        let on_post = kind == JointKind::Splice && made.is_none();
        // Those of a valley and of a beam under a post have names of their own.
        let own = kind.named(of);
        let mut s = match own {
            Some(k) => self::of(&self.joints, k),
            None if on_post => self::of(&self.joints, "splice_post"),
            None => name,
        };
        let of = of.filter(|_| own.is_none());
        if let Some(k) = of {
            s = format!("{s}: {}", self.part(k, material).to_lowercase());
        }
        if let Some(m) = made {
            s = format!("{s}, {}", self.made(m));
        }
        if !marks.is_empty() {
            s = format!("{s} ({})", marks.join(", "));
        }
        s
    }

    /// What holds a joint, in words, and where a valley ends at its top.
    pub fn fix(&self, f: &Fix) -> String {
        self.fix_of(f, None)
    }

    pub fn fix_of(&self, f: &Fix, member: Option<PartKind>) -> String {
        let bolts = |b: &Bolted| -> Vec<(&'static str, String)> {
            vec![
                ("n", b.n.to_string()),
                ("rows", b.rows.to_string()),
                ("d", mm(b.d_mm)),
            ]
        };
        let mut more: Vec<String> = Vec::new();
        let (k, vars): (&str, Vec<(&str, String)>) = match *f {
            Fix::Angles {
                n,
                leg_mm,
                wide_mm,
                t_mm,
                nails,
                d_mm,
                l_mm,
                deg,
            } => (
                if deg == 90 { "angles" } else { "angles_wide" },
                vec![
                    ("n", n.to_string()),
                    ("leg", mm(leg_mm)),
                    ("wide", mm(wide_mm)),
                    ("t", num(t_mm)),
                    ("a", nails[0].to_string()),
                    ("b", nails[1].to_string()),
                    ("d", mm(d_mm)),
                    ("l", mm(l_mm)),
                ],
            ),
            Fix::Covers {
                steel,
                bolts: b,
                t_mm,
                high_mm,
                long_mm,
                fitted,
            } => {
                let mut v = bolts(&b);
                v.extend([
                    ("t", mm(t_mm)),
                    ("high", mm(high_mm)),
                    ("long", mm(long_mm)),
                ]);
                let k = match (steel, fitted) {
                    (true, true) => "covers_fitted",
                    (true, false) => "covers_steel",
                    _ => "covers",
                };
                (k, v)
            }
            Fix::Bent {
                hip,
                t_mm,
                high_mm,
                shelf,
                ridge,
                short,
                ..
            } => {
                let mut v = bolts(&hip);
                let star = member == Some(PartKind::Valley);
                let legs = if star {
                    ["shelf_legs", "shelf_legs_over"]
                } else {
                    ["shelf", "shelf_over"]
                };
                // Under the hip and over the ridge, or the other way round.
                let shelves = [
                    (legs, shelf),
                    (["shelf_ridge", "shelf_under"], ridge.and_then(|r| r.shelf)),
                ];
                for (keys, s) in shelves {
                    let Some(s) = s else { continue };
                    let k = keys[usize::from(s.on_hips)];
                    let vars = [("t", mm(s.t_mm)), ("long", mm(s.long_mm))];
                    more.push(fill(&of(&self.fixes, k), &vars));
                }
                if let Some(h) = short.filter(|_| star) {
                    let vars = [
                        ("t", mm(h.t_mm)),
                        ("high", mm(h.high_mm)),
                        ("long", mm(h.long_mm)),
                        ("s", mm(h.shelf.t_mm)),
                        ("shelf", mm(h.shelf.long_mm)),
                    ];
                    let k = if h.shelf.long_mm > 0.0 {
                        "bent_short"
                    } else {
                        "bent_alone"
                    };
                    more.push(fill(&of(&self.fixes, k), &vars));
                    if h.n > 0 {
                        let vars = [("n", h.n.to_string()), ("d", mm(h.d_mm))];
                        more.push(fill(&of(&self.fixes, "bent_short_bolts"), &vars));
                    }
                }
                v.extend([("t", mm(t_mm)), ("high", mm(high_mm))]);
                // Of a ridge that is hardly there: none.
                let ridge = ridge.filter(|r| r.bolts.n > 0);
                if let Some(r) = ridge {
                    v.extend([("m", r.bolts.n.to_string()), ("e", mm(r.bolts.d_mm))]);
                }
                let k = match (star, ridge) {
                    (true, _) => "bent_star",
                    (_, Some(_)) => "bent",
                    _ => "bent_point",
                };
                (k, v)
            }
            Fix::Nails { n, d_mm, l_mm } => (
                "nails",
                vec![("n", n.to_string()), ("d", mm(d_mm)), ("l", mm(l_mm))],
            ),
            Fix::Screws { n, d_mm, l_mm } => (
                "screws",
                vec![("n", n.to_string()), ("d", mm(d_mm)), ("l", mm(l_mm))],
            ),
            Fix::Cap {
                n,
                d_mm,
                long_mm,
                wide_mm,
                t_mm,
                side_mm,
            } => (
                "cap",
                vec![
                    ("n", n.to_string()),
                    ("d", mm(d_mm)),
                    ("long", mm(long_mm.max(wide_mm))),
                    ("wide", mm(wide_mm.min(long_mm))),
                    ("t", mm(t_mm)),
                    ("side", mm(side_mm)),
                ],
            ),
            Fix::Hanger {
                t_mm,
                wide_mm,
                high_mm,
                n,
                d_mm,
                l_mm,
                shelf_mm,
                cheek_mm,
                bolt_mm,
                ..
            } => (
                "hanger",
                vec![
                    ("t", mm(t_mm)),
                    ("wide", mm(wide_mm)),
                    ("high", mm(high_mm)),
                    ("n", n.to_string()),
                    ("d", mm(d_mm)),
                    ("l", mm(l_mm)),
                    ("shelf", mm(shelf_mm)),
                    ("cheek", mm(cheek_mm[0])),
                    ("up", mm(cheek_mm[1])),
                    ("e", mm(bolt_mm)),
                ],
            ),
            Fix::Studs {
                d_mm,
                step_mm,
                deep_mm,
                washer_mm,
            } => (
                "studs",
                vec![
                    ("d", mm(d_mm)),
                    ("step", step_mm.to_string()),
                    ("deep", mm(deep_mm)),
                    ("washer", mm(washer_mm)),
                ],
            ),
            Fix::Shoe {
                n,
                d_mm,
                long_mm,
                wide_mm,
                t_mm,
                bolts,
                bolt_mm,
                ..
            } => (if bolts > 0 { "shoe" } else { "shoe_welded" }, {
                let mut v = vec![
                    ("n", n.to_string()),
                    ("d", mm(d_mm)),
                    ("long", mm(long_mm.max(wide_mm))),
                    ("wide", mm(wide_mm.min(long_mm))),
                    ("t", mm(t_mm)),
                ];
                if bolts > 0 {
                    v.extend([("m", bolts.to_string()), ("e", mm(bolt_mm))]);
                }
                v
            }),
            Fix::Embedded {
                n,
                d_mm,
                bar_mm,
                long_mm,
                wide_mm,
                t_mm,
                ..
            } => (
                "embedded",
                vec![
                    ("n", n.to_string()),
                    ("d", mm(d_mm)),
                    ("bar", mm(bar_mm)),
                    ("long", mm(long_mm.max(wide_mm))),
                    ("wide", mm(wide_mm.min(long_mm))),
                    ("t", mm(t_mm)),
                ],
            ),
            Fix::Weld { leg_mm, long_mm } => {
                ("weld", vec![("leg", mm(leg_mm)), ("long", mm(long_mm))])
            }
            Fix::WeldPlates {
                leg_mm,
                t_mm,
                high_mm,
                long_mm,
                butt,
            } => (
                if butt { "weld_butt" } else { "weld_plates" },
                vec![
                    ("leg", mm(leg_mm)),
                    ("t", mm(t_mm)),
                    ("high", mm(high_mm)),
                    ("long", mm(long_mm)),
                ],
            ),
        };
        let mut told = vec![fill(&of(&self.fixes, k), &vars)];
        told.append(&mut more);
        told.join(list_sep())
    }

    /// A joint by its name: what it is of where that is not told by its kind.
    /// The name of the drawing of a joint; `post`: one is drawn there.
    pub fn joint_name(&self, d: &Detail, m: RafterKind, post: bool) -> String {
        if d.of == Some(PartKind::Lookout) {
            return of(&self.joints, "gable");
        }
        let has = |w: What| d.things.iter().any(|t| t.what == w);
        let k = match d.kind {
            JointKind::Ridge if has(What::Concrete) => "ridge_concrete",
            JointKind::Ridge if has(What::Board) && has(What::Angle) => "ridge_beam",
            JointKind::HipTop if d.members.len() > 5 => "hip_top_point",
            JointKind::Middle if post => "middle_post",
            _ => "",
        };
        let name = if k.is_empty() {
            self.joint(d.kind)
        } else {
            of(&self.joints, k)
        };
        self.of_member(name, (d.kind, d.of, m), d.made.as_ref(), &d.marks)
    }

    /// A section: `2 boards 50×200`.
    pub fn made(&self, m: &Made) -> String {
        let k = match (&m.name, m.t_mm, m.n) {
            (Some(k), ..) if k == "strap" || k == "flat" => k.as_str(),
            (Some(_), Some(_), 1) => "steel",
            (Some(_), Some(_), _) if m.tube => "steel_pair",
            (Some(_), Some(_), _) => "steel_two",
            (Some(_), None, _) => "glued",
            (None, _, 1) => "one",
            _ => "many",
        };
        let vars = [
            ("n", m.n.to_string()),
            ("b", mm(m.b_mm)),
            ("h", mm(m.h_mm)),
            ("name", m.name.clone().unwrap_or_default()),
        ];
        fill(&of(&self.made, k), &vars)
    }
}
