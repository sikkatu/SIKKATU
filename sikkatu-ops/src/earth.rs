// SPDX-License-Identifier: AGPL-3.0-or-later
//! `out/model.kml` (PR 4.8): the house where it will stand, for Google Earth and other
//! programs that show the Earth. The plot lies on the ground as a line; over it stand the
//! outside walls with their doors and windows and the roof, every corner by its longitude,
//! its latitude and its height over the ground at that place.
//!
//! Only a house whose plot has a place on the map gets one, and it is a picture: it follows the
//! ground of the program that shows it, so on a slope the walls follow the slope.

use serde::Deserialize;
use sikkatu_geom::utm::inverse;
use sikkatu_model::lang::{object, ByLang, TextFile};
use sikkatu_model::roof::{edges, slopes_of, upright_mm, Slope};
use sikkatu_model::{Hemisphere, OpeningKind, Project, UtmOrigin, Wall, Xy};
use sikkatu_struct::struct_rules;

/// The file beside `model.ifc`.
pub const MODEL_KML: &str = "model.kml";

/// How far a door or a window is drawn in front of its wall, mm.
const PROUD_MM: f64 = 30.0;

/// The names of the parts (`data/texts_<lang>.json`, object `earth`).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Texts {
    plot: String,
    walls: String,
    openings: String,
    roof: String,
}

fn texts() -> &'static Texts {
    static T: ByLang<Texts> = ByLang::new();
    object(TextFile::Texts, "earth", &T)
}

/// The name of a style, the colour of its lines and of its faces (KML: opacity, blue, green,
/// red). A wall is many pieces side by side, and its lines have the colour of its faces and
/// are not drawn: a facade is one face, not a pattern of joints (PR 3.19).
const STYLES: [(&str, &str, &str); 5] = [
    ("plot", "ff00d7ff", "2600d7ff"),
    ("wall", "ffe6eef2", "ffe6eef2"),
    ("window", "ff6e5a46", "ffd7af82"),
    ("door", "ff23374b", "ff32506e"),
    ("roof", "ff323c78", "ff4150a0"),
];

struct Earth<'a> {
    o: &'a UtmOrigin,
    /// The ground under the house against 0.000, mm.
    ground: f64,
    out: String,
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

impl Earth<'_> {
    /// Longitude and latitude of a point of the project, mm.
    fn degrees(&self, x: f64, y: f64) -> (f64, f64) {
        // A millimetre of the plan is a hundred-millionth of a degree.
        let whole = Xy::new(x.round() as i64, y.round() as i64);
        let (e, n) = self.o.on_grid(whole);
        let (lat, lon) = inverse(self.o.zone, self.o.hemisphere == Hemisphere::S, e, n);
        (lon, lat)
    }

    /// One face; `ring` is not closed, heights are of the project.
    fn face(&mut self, name: &str, style: &str, on_ground: bool, ring: &[[f64; 3]]) {
        let mode = if on_ground {
            "clampToGround"
        } else {
            "relativeToGround"
        };
        let mut all: Vec<String> = Vec::with_capacity(ring.len() + 1);
        for [x, y, z] in ring.iter().chain(ring.first()) {
            let (lon, lat) = self.degrees(*x, *y);
            let up = if on_ground {
                0.0
            } else {
                ((z - self.ground) / 1000.0).max(0.0)
            };
            all.push(format!("{lon:.9},{lat:.9},{up:.3}"));
        }
        let tessellate = if on_ground {
            "<tessellate>1</tessellate>"
        } else {
            ""
        };
        self.out.push_str(&format!(
            "<Placemark><name>{}</name><styleUrl>#{style}</styleUrl><Polygon>{tessellate}\
             <altitudeMode>{mode}</altitudeMode><outerBoundaryIs><LinearRing><coordinates>{}\
             </coordinates></LinearRing></outerBoundaryIs></Polygon></Placemark>\n",
            escape(name),
            all.join(" ")
        ));
    }

    fn folder(&mut self, name: &str, faces: impl FnOnce(&mut Self)) {
        self.out
            .push_str(&format!("<Folder><name>{}</name>\n", escape(name)));
        faces(self);
        self.out.push_str("</Folder>\n");
    }
}

/// The line of a wall on the plan: its beginning, the direction along it and the one to its
/// left, its length and how far its two faces are from it: the one in the rooms, on its left,
/// and the one outside with all that covers the wall.
struct Line {
    a: (f64, f64),
    long: f64,
    along: (f64, f64),
    left: (f64, f64),
    inside: f64,
    outside: f64,
}

impl Line {
    fn of(p: &Project, w: &Wall) -> Option<Line> {
        let (ax, ay) = (w.a.0 .0 as f64, w.a.1 .0 as f64);
        let (dx, dy) = (w.b.0 .0 as f64 - ax, w.b.1 .0 as f64 - ay);
        let long = (dx * dx + dy * dy).sqrt();
        let ty = p.lib.wall_types.iter().find(|t| t.id == w.wall_type)?;
        (long > 0.0).then(|| Line {
            a: (ax, ay),
            long,
            along: (dx / long, dy / long),
            left: (-dy / long, dx / long),
            inside: ty.faces()[0],
            outside: ty.faces()[1] + ty.outside_mm() as f64,
        })
    }

    /// `s` along the wall and `off` to its left.
    fn at(&self, s: f64, off: f64, z: f64) -> [f64; 3] {
        [
            self.a.0 + self.along.0 * s + self.left.0 * off,
            self.a.1 + self.along.1 * s + self.left.1 * off,
            z,
        ]
    }
}

/// The house as KML; none without a plan or a place on the map.
pub fn kml(p: &Project) -> Option<Vec<u8>> {
    let o = &p.site.utm_origin.as_ref()?.value;
    if p.arch.walls.is_empty() {
        return None;
    }
    let floor = p.levels.iter().map(|l| l.elevation_mm.0).min().unwrap_or(0);
    let site = p.site.ground_z_mm.as_ref();
    let usual = || floor + struct_rules().ground_floor.ground_z_mm;
    let mut k = Earth {
        o,
        ground: site.map_or_else(usual, |z| z.value.0) as f64,
        out: String::new(),
    };
    let t = texts();
    k.out.push_str(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <kml xmlns=\"http://www.opengis.net/kml/2.2\">\n<Document>\n",
    );
    let title = escape(p.meta.title.as_str());
    k.out
        .push_str(&format!("<name>{title}</name>\n<open>1</open>\n"));
    k.look(p);
    for (name, line, fill) in STYLES {
        let wide = if name == "plot" { 3 } else { 1 };
        let outline = if line == fill {
            "<outline>0</outline>"
        } else {
            ""
        };
        k.out.push_str(&format!(
            "<Style id=\"{name}\"><LineStyle><color>{line}</color><width>{wide}</width>\
             </LineStyle><PolyStyle><color>{fill}</color>{outline}</PolyStyle></Style>\n"
        ));
    }
    if let Some(b) = &p.site.boundary {
        let ring = b.value.iter().map(|q| [q.0 .0 as f64, q.1 .0 as f64, 0.0]);
        k.face(&t.plot, "plot", true, &ring.collect::<Vec<_>>());
    }
    let outside: Vec<(&Wall, Line, f64)> = p
        .arch
        .walls
        .iter()
        .filter(|w| w.external)
        .filter_map(|w| {
            let l = p.levels.iter().find(|l| l.id == w.level)?;
            Some((w, Line::of(p, w)?, l.elevation_mm.0 as f64))
        })
        .collect();
    k.folder(&t.walls, |k| {
        for (w, line, z) in &outside {
            // Whole, over the slabs and the columns in it, and as far as the outside of the
            // walls it meets.
            let (s0, s1) = (-line.outside, line.long + line.outside);
            // The lowest storey stands on the ground, whatever its floor lies on.
            let low = if *z <= floor as f64 { k.ground } else { *z };
            // Its top from the end `b` back, with the bend of a gable under the ridge.
            let (mut top, last) = (w.top(), w.bends.len() + 1);
            (top[0].0, top[last].0) = (s0, s1);
            for off in [line.inside, -line.outside] {
                let mut ring = vec![line.at(s0, off, low), line.at(s1, off, low)];
                ring.extend(top.iter().rev().map(|q| line.at(q.0, off, z + q.1)));
                k.face(w.id.as_str(), "wall", false, &ring);
            }
        }
    });
    k.folder(&t.openings, |k| {
        for x in &p.arch.openings {
            let Some((_, line, z)) = outside.iter().find(|q| q.0.id == x.host) else {
                continue;
            };
            let (s0, wide) = (x.offset_mm.0 as f64, x.width_mm.0 as f64);
            let (low, up) = (z + x.sill_mm.0 as f64, z + x.head_mm.0 as f64);
            let style = match x.kind {
                OpeningKind::Door => "door",
                OpeningKind::Window => "window",
            };
            for off in [line.inside + PROUD_MM, -line.outside - PROUD_MM] {
                let ring = [
                    line.at(s0, off, low),
                    line.at(s0 + wide, off, low),
                    line.at(s0 + wide, off, up),
                    line.at(s0, off, up),
                ];
                k.face(x.id.as_str(), style, false, &ring);
            }
        }
    });
    k.folder(&t.roof, |k| {
        for r in &p.arch.roofs {
            // As it is built: its underside, its upper side and the edge between them, or one
            // would see the sky over the walls. Slopes that meet stand straight up.
            let slopes = slopes_of(r);
            let thick = r.thickness_or_default().0 as f64;
            let one = |s: &Slope| thick * if slopes.len() > 1 { s.long() } else { 1.0 };
            let both = upright_mm(r);
            let up = |s: &Slope| both.unwrap_or_else(|| one(s));
            let over = |q: &[f64; 3], by: f64| [q[0], q[1], q[2] + by];
            for s in &slopes {
                for by in [0.0, up(s)] {
                    let ring: Vec<[f64; 3]> = s.ring().iter().map(|q| over(q, by)).collect();
                    k.face(r.id.as_str(), "roof", false, &ring);
                }
            }
            for e in edges(&slopes).iter().filter(|e| e.with.is_none()) {
                let by = up(&slopes[e.plane]);
                let ring = [e.a, e.b, over(&e.b, by), over(&e.a, by)];
                k.face(r.id.as_str(), "roof", false, &ring);
            }
        }
    });
    k.out.push_str("</Document>\n</kml>\n");
    Some(k.out.into_bytes())
}

impl Earth<'_> {
    /// Where the eye begins: over the front of the house, far enough to see the plot.
    fn look(&mut self, p: &Project) {
        let all = p.arch.walls.iter().flat_map(|w| [w.a, w.b]);
        let ends = |of: fn(&Xy) -> i64| {
            let v = all.clone().map(|q| of(&q));
            let (lo, hi) = (v.clone().min(), v.max());
            (lo.unwrap_or(0) as f64, hi.unwrap_or(0) as f64)
        };
        let ((x0, x1), (y0, y1)) = (ends(|q| q.0 .0), ends(|q| q.1 .0));
        let (lon, lat) = self.degrees((x0 + x1) / 2.0, (y0 + y1) / 2.0);
        // From the side of the entrance.
        use sikkatu_model::Side;
        let from: f64 = match p.brief.entry_side.as_ref().map(|s| s.value) {
            Some(Side::N) => 180.0,
            Some(Side::E) => 270.0,
            Some(Side::W) => 90.0,
            _ => 0.0,
        };
        let north = p.site.north_angle_deg.as_ref().map_or(0.0, |n| n.value.0);
        let heading = (from + north + 25.0).rem_euclid(360.0);
        let (w, d) = (x1 - x0, y1 - y0);
        let range = (w * w + d * d).sqrt() / 1000.0 * 3.5;
        self.out.push_str(&format!(
            "<LookAt><longitude>{lon:.9}</longitude><latitude>{lat:.9}</latitude>\
             <altitude>0</altitude><heading>{heading:.1}</heading><tilt>62</tilt>\
             <range>{range:.0}</range><altitudeMode>relativeToGround</altitudeMode></LookAt>\n"
        ));
    }
}
