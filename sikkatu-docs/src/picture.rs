// SPDX-License-Identifier: AGPL-3.0-or-later
//! A house as a picture for a screen (PR 6.9): a storey of a variant or of the project itself
//! ([`storey`]), what the house stands on ([`foundation`]) or the plot it stands in ([`plot`]),
//! as SVG. Its units are the millimetres of the plan, `y` downwards as on every screen.
//!
//! What a storey looks like is what the sheet of variants shows ([`crate::sheet`]): the same
//! lines, put down by another pen. Under them each room is filled, so that a finger finds it.
//! An element says who it is: `data-id`, and a room also its name, kind and size
//! (`data-name`, `data-kind`, `data-area` in m², `data-w` and `data-d` between its walls in
//! mm). So whoever looks at the house touches a room and says what is to change there.
//!
//! The groups have the names of the layers in lower case (`wall`, `door`...). The colours are
//! attributes, so a file opened by itself looks right, and the style of a page goes over them.
//! The same house gives the same bytes.

use std::fmt::Write as _;

use serde_json::{json, Value};
use sikkatu_model::frame::{frame_rules, light_frame};
use sikkatu_model::input::num;
use sikkatu_model::lang::TextFile;
use sikkatu_model::mep::{Equipment, EquipmentKind};
use sikkatu_model::things::places;
use sikkatu_model::units::poly;
use sikkatu_model::{FootingKind, GridAxis, Project, Space, Xy};

use crate::sheet::{axes, storey as draw_storey, words, Pen, Variant};

/// The letters of the names of rooms, mm: more than on paper, less in a small room.
const LETTERS: [f64; 2] = [330.0, 150.0];
/// The air around everything drawn, mm.
const AIR: f64 = 150.0;

/// The groups from the lowest up, each with its colour of lines, of what is filled, and the
/// width of a line in mm. The letters go last, over everything.
const GROUPS: [(&str, &str, &str, u32); 13] = [
    ("AXIS", "#9aa4b2", "none", 14),
    ("MARK", "#9aa4b2", "#ffffff", 14),
    ("ROOF", "#b0b8c4", "none", 16),
    ("CAP", "#8d99a8", "#d9dee5", 20),
    ("STAIR", "#6b7684", "none", 16),
    ("THING", "#7d6a94", "#e6dff0", 16),
    ("WALL", "#333b45", "#333b45", 12),
    ("COL", "#1d2329", "#1d2329", 12),
    ("DOOR", "#8a6d3b", "none", 20),
    ("WINDOW", "#2f7fb8", "none", 20),
    ("DRAIN", "#d9730d", "#d9730d", 12),
    ("PILE", "#1d2329", "#ffffff", 24),
    ("MACHINE", "#0f766e", "#ccebe6", 16),
];

/// One figure: of which group and element it is, whether it is filled, and its path.
struct Figure {
    group: String,
    id: Option<String>,
    filled: bool,
    path: String,
}

/// The pen of a picture.
#[derive(Default)]
struct Svg {
    figures: Vec<Figure>,
    letters: String,
    id: Option<String>,
    /// The box around everything drawn so far: `[x0, y0, x1, y1]` of the plan.
    around: Option<[f64; 4]>,
    /// The boxes of the rooms, and of the machines over them that their names keep clear of.
    rooms: Vec<[f64; 4]>,
    machines: Vec<[f64; 4]>,
}

/// The box around `points`: `[x0, y0, x1, y1]`.
fn box_of(points: impl IntoIterator<Item = [f64; 2]>) -> [f64; 4] {
    let far = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    points.into_iter().fold(far, |[x0, y0, x1, y1], [x, y]| {
        [x0.min(x), y0.min(y), x1.max(x), y1.max(y)]
    })
}

/// A point of the plan on the screen, whole millimetres.
fn pt([x, y]: [f64; 2]) -> String {
    format!("{} {}", x.round() as i64, -(y.round() as i64))
}

/// `text` where it cannot be taken for markup.
pub(crate) fn escaped(text: &str) -> String {
    text.chars().fold(String::new(), |mut out, c| {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            // A picture is XML, where a control character may not be at all.
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
        out
    })
}

/// The path along `pts`.
fn path(pts: impl IntoIterator<Item = [f64; 2]>, closed: bool) -> String {
    let mut out = String::new();
    for (i, p) in pts.into_iter().enumerate() {
        let _ = write!(out, "{}{}", if i == 0 { "M" } else { "L" }, pt(p));
    }
    if closed {
        out.push('Z');
    }
    out
}

impl Svg {
    /// How high the name of a room stands when it is meant for `at`: the nearest height where no
    /// machine is under it, if the room has one.
    fn clear(&self, lines: &[String], [x, y]: [f64; 2], height: f64) -> f64 {
        let most = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0);
        let wide = 0.3 * height * most as f64;
        let high = 0.625 * height * lines.len() as f64;
        let room = |b: &&[f64; 4]| b[0] < x && x < b[2] && b[1] < y && y < b[3];
        let Some(room) = self.rooms.iter().find(room) else {
            return y;
        };
        let free = |y: &f64| {
            let over = |b: &[f64; 4]| {
                x - wide < b[2] && x + wide > b[0] && y - high < b[3] && y + high > b[1]
            };
            !self.machines.iter().any(over)
        };
        let inside = |y: &f64| y - high > room[1] + AIR && y + high < room[3] - AIR;
        if free(&y) {
            return y;
        }
        let steps = (1..=24).map(|i| i as f64 * AIR);
        let near = steps.flat_map(|d| [y - d, y + d]);
        near.filter(inside).find(free).unwrap_or(y)
    }

    /// Makes room for `points`.
    fn reach(&mut self, points: &[[f64; 2]]) {
        for &[x, y] in points {
            let [x0, y0, x1, y1] = self.around.unwrap_or([x, y, x, y]);
            self.around = Some([x0.min(x), y0.min(y), x1.max(x), y1.max(y)]);
        }
    }

    /// Puts `path` down; next to the last one of the same element it is one figure with it.
    fn put(&mut self, group: &str, filled: bool, path: &str) {
        match self.figures.last_mut() {
            Some(f) if f.group == group && f.id == self.id && f.filled == filled => {
                f.path.push_str(path);
            }
            _ => self.figures.push(Figure {
                group: group.to_string(),
                id: self.id.clone(),
                filled,
                path: path.to_string(),
            }),
        }
    }

    /// The picture of what was drawn, with `under` beneath it.
    fn page(&self, under: &str) -> String {
        let [x0, y0, x1, y1] = self.around.unwrap_or_default();
        let (left, top) = ((x0 - AIR).round() as i64, -((y1 + AIR).round() as i64));
        let width = (x1 + AIR).round() as i64 - left;
        let height = -((y0 - AIR).round() as i64) - top;
        let mut svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{left} {top} {width} {height}\" \
             font-family=\"sans-serif\">{under}"
        );
        for (group, stroke, fill, line) in GROUPS {
            let mut inside = String::new();
            for f in self.figures.iter().filter(|f| f.group == group) {
                let id = f.id.as_ref().map(|id| format!(" data-id=\"{id}\""));
                let hollow = if f.filled || fill == "none" {
                    ""
                } else {
                    " class=\"hollow\" fill=\"none\""
                };
                let id = id.unwrap_or_default();
                let _ = write!(inside, "<path{id}{hollow} d=\"{}\"/>", f.path);
            }
            if !inside.is_empty() {
                let name = group.to_lowercase();
                let dashes = match group {
                    "AXIS" => " stroke-dasharray=\"400 120 40 120\"",
                    "ROOF" => " stroke-dasharray=\"200 120\"",
                    _ => "",
                };
                let _ = write!(
                    svg,
                    "<g class=\"{name}\" stroke=\"{stroke}\" fill=\"{fill}\" \
                     stroke-width=\"{line}\"{dashes}>{inside}</g>"
                );
            }
        }
        let _ = write!(
            svg,
            "<g class=\"letters\" fill=\"#1d2329\" text-anchor=\"middle\" stroke=\"#f3f5f8\" \
             stroke-width=\"70\" stroke-linejoin=\"round\" paint-order=\"stroke\">{}</g></svg>",
            self.letters
        );
        svg
    }
}

impl Pen for Svg {
    fn line(&mut self, a: [f64; 2], b: [f64; 2], layer: &str) {
        self.reach(&[a, b]);
        self.put(layer, false, &path([a, b], false));
    }

    fn polyline(&mut self, pts: &[[f64; 2]], closed: bool, layer: &str) {
        self.reach(pts);
        self.put(layer, false, &path(pts.iter().copied(), closed));
    }

    fn solid(&mut self, pts: &[[f64; 2]], layer: &str) {
        self.reach(pts);
        self.put(layer, true, &path(pts.iter().copied(), true));
    }

    /// Only the marks of the axes are round.
    fn circle(&mut self, [x, y]: [f64; 2], r: f64, _: &str) {
        self.reach(&[[x - r, y - r], [x + r, y + r]]);
        let r = r.round() as i64;
        let from = pt([x - r as f64, y]);
        let round = format!(
            "M{from}a{r} {r} 0 1 0 {d} 0a{r} {r} 0 1 0 -{d} 0Z",
            d = 2 * r
        );
        self.put("MARK", true, &round);
    }

    fn arc(&mut self, c: [f64; 2], r: f64, from: [f64; 2], to: [f64; 2], layer: &str) {
        let end = |d: [f64; 2]| [c[0] + r * d[0], c[1] + r * d[1]];
        let (from, to) = (end(from), end(to));
        self.reach(&[from, to]);
        let r = r.round() as i64;
        // Counterclockwise as one looks at it, on the screen too.
        let quarter = format!("M{}A{r} {r} 0 0 0 {}", pt(from), pt(to));
        self.put(layer, false, &quarter);
    }

    fn label(&mut self, lines: &[String], [x, y]: [f64; 2], height: f64, layer: &str) {
        let y = self.clear(lines, [x, y], height);
        let step = 1.25 * height;
        let up = (lines.len() as f64 - 1.0) / 2.0 * step - 0.35 * height;
        let x = x.round() as i64;
        let id = self.id.as_ref().map(|id| format!(" data-id=\"{id}\""));
        let _ = write!(
            self.letters,
            "<text class=\"{}\"{} font-size=\"{}\">",
            layer.to_lowercase(),
            id.unwrap_or_default(),
            height.round() as i64,
        );
        for (i, line) in lines.iter().enumerate() {
            let y = (-y - up + i as f64 * step).round() as i64;
            // Under the name of a room is its area.
            let area = self.id.is_some() && i > 0 && i + 1 == lines.len();
            let class = if area { " class=\"area\"" } else { "" };
            let _ = write!(
                self.letters,
                "<tspan{class} x=\"{x}\" y=\"{y}\">{}</tspan>",
                escaped(line)
            );
        }
        self.letters.push_str("</text>");
    }

    fn letters(&self) -> [f64; 2] {
        LETTERS
    }

    fn element(&mut self, id: Option<&str>) {
        self.id = id.map(escaped);
    }
}

/// The air conditioners of a house (PR 8.5): what of the plan each of them takes, corner by
/// corner, and the lines that tell them apart: which way the air of an indoor unit goes, the cross
/// of a box over the ceiling. An outdoor unit is on the plan of the lowest storey.
fn machines(p: &Project) -> Vec<Value> {
    let one = |e: &Equipment| {
        let [w, d, high] = e.size_mm?.map(|v| v.0 as f64);
        let at = [e.pos_mm.0 .0 as f64, e.pos_mm.1 .0 as f64];
        let turn = e.rot_deg.0.to_radians();
        let (sin, cos) = (libm::sin(turn), libm::cos(turn));
        let of = |x: f64, y: f64| {
            let q = [at[0] + x * cos - y * sin, at[1] + x * sin + y * cos];
            q.map(|v| (v * 10.0).round() / 10.0)
        };
        let (w, d) = (w / 2.0, d / 2.0);
        let corners = [of(-w, -d), of(w, -d), of(w, d), of(-w, d)];
        let lines = match e.kind {
            // The front looks along −y before it is turned: the air goes there.
            EquipmentKind::Idu => {
                let far = -d - 450.0;
                let head = far + 160.0;
                vec![
                    [of(0.0, -d), of(0.0, far)],
                    [of(-130.0, head), of(0.0, far)],
                    [of(130.0, head), of(0.0, far)],
                ]
            }
            EquipmentKind::Ms => vec![[of(-w, -d), of(w, d)], [of(-w, d), of(w, -d)]],
            EquipmentKind::Odu => vec![[of(-w, -d + 120.0), of(w, -d + 120.0)]],
            _ => return None,
        };
        // The storey its middle is in; what stands on the ground is by the lowest one.
        let middle = e.pos_mm.2 .0 + (high / 2.0) as i64;
        let inside = p.levels.iter().rfind(|l| l.elevation_mm.0 <= middle);
        let level = match e.kind {
            EquipmentKind::Odu => p.levels.first(),
            _ => inside.or(p.levels.first()),
        };
        Some(json!({"id": e.id, "level": level?.id, "corners": corners, "lines": lines}))
    };
    p.mep.equipment.iter().filter_map(one).collect()
}

/// The house of `p` as a variant of a plan has it, for [`storey`], the heavy things of the user
/// where they stand, and its air conditioners.
pub fn house(p: &Project) -> Value {
    let around = around(&p.arch.spaces, &p.grid);
    let things: Vec<Value> = places(p)
        .into_iter()
        .filter_map(|(t, place)| {
            let place = place.ok().filter(|_| !t.on_roof)?;
            let (a, b) = (place.rect.min, place.rect.max);
            Some(json!({"id": t.id, "level": place.level, "rect": [a.0, a.1, b.0, b.1]}))
        })
        .collect();
    json!({
        "levels": p.levels,
        "grid": p.grid,
        "lib": {"wall_types": p.lib.wall_types, "opening_types": p.lib.opening_types},
        "arch": p.arch,
        "footprint": around.map(|v| v.round() as i64),
        "things": things,
        "machines": machines(p),
    })
}

/// The box around the rooms, else around the axes: `[x0, y0, x1, y1]`.
fn around(rooms: &[Space], grid: &[GridAxis]) -> [f64; 4] {
    let mut points: Vec<[i64; 2]> = rooms
        .iter()
        .flat_map(|s| &s.contour)
        .map(|q| [q.0 .0, q.1 .0])
        .collect();
    if points.is_empty() {
        let along = |dir| {
            let mut v: Vec<i64> = (grid.iter().filter(|g| g.dir == dir))
                .map(|g| g.pos_mm.0)
                .collect();
            v.sort_unstable();
            [
                v.first().copied().unwrap_or(0),
                v.last().copied().unwrap_or(0),
            ]
        };
        let (x, y) = (
            along(sikkatu_model::GridDir::X),
            along(sikkatu_model::GridDir::Y),
        );
        points = vec![[x[0], y[0]], [x[1], y[1]]];
    }
    let least = |k: usize| points.iter().map(|p| p[k]).min().unwrap_or(0) as f64;
    let most = |k: usize| points.iter().map(|p| p[k]).max().unwrap_or(0) as f64;
    [least(0), least(1), most(0), most(1)]
}

/// The storey `level` of `house`: a variant of `candidates.json`, or the project as [`house`]
/// gives it. None when it has no such storey.
pub fn storey(house: &Value, level: &str) -> Result<Option<String>, String> {
    let v = Variant::new(house)?;
    let Some(at) = v.levels.iter().position(|l| l.id.as_str() == level) else {
        return Ok(None);
    };
    let l = &v.levels[at];
    let mut under = String::from("<g class=\"rooms\" fill=\"#f3f5f8\">");
    for s in v.arch.spaces.iter().filter(|s| s.level == l.id) {
        under.push_str(&room(&v, s));
    }
    under.push_str("</g>");
    let frame = light_frame(&v.levels, &v.grid, &v.arch, &frame_rules());
    let word = |k: &str| words().get(k).cloned().unwrap_or_default();
    let point = |v: &Value| [0, 1].map(|i| v[i].as_f64().unwrap_or(0.0));
    let points =
        |v: &Value| -> Vec<[f64; 2]> { v.as_array().into_iter().flatten().map(point).collect() };
    let machines = house["machines"].as_array().into_iter().flatten();
    let machines: Vec<_> = machines
        .filter(|m| m["level"] == level)
        .map(|m| {
            let lines = m["lines"].as_array().into_iter().flatten();
            (
                m["id"].as_str(),
                points(&m["corners"]),
                lines.map(points).collect::<Vec<_>>(),
            )
        })
        .collect();
    let rooms = v.arch.spaces.iter().filter(|s| s.level == l.id);
    let corners = |s: &Space| box_of(s.contour.iter().map(|q| [q.0 .0 as f64, q.1 .0 as f64]));
    let mut pen = Svg {
        rooms: rooms.map(corners).collect(),
        machines: machines
            .iter()
            .map(|(_, body, lines)| box_of(body.iter().chain(lines.iter().flatten()).copied()))
            .collect(),
        ..Svg::default()
    };
    let same = |p: [f64; 2]| p;
    let top = at + 1 == v.levels.len();
    draw_storey(&mut pen, &v, l, &same, &frame.columns, top, &word);
    let things = house["things"].as_array().into_iter().flatten();
    for t in things.filter(|t| t["level"] == level) {
        let at = |i: usize| t["rect"][i].as_f64().unwrap_or(0.0);
        let (a, b) = ([at(0), at(1)], [at(2), at(3)]);
        pen.element(t["id"].as_str());
        pen.solid(&[a, [b[0], a[1]], b, [a[0], b[1]]], "THING");
    }
    for (id, body, lines) in &machines {
        pen.element(*id);
        pen.solid(body, "MACHINE");
        for l in lines {
            pen.polyline(l, false, "MACHINE");
        }
    }
    Ok(Some(pen.page(&under)))
}

/// A room filled, with what a page tells of it.
fn room(v: &Variant, s: &Space) -> String {
    let kind = serde_json::to_value(s.kind).unwrap_or_default();
    let mut out = format!(
        "<path data-id=\"{}\" data-kind=\"{}\" data-name=\"{}\" data-area=\"{}\"",
        s.id,
        kind.as_str().unwrap_or(""),
        escaped(&s.name),
        s.net_area_m2.0,
    );
    if let Some([w, d]) = between_walls(v, s) {
        let _ = write!(out, " data-w=\"{w}\" data-d=\"{d}\"");
    }
    let points = s.contour.iter().map(|q| [q.0 .0 as f64, q.1 .0 as f64]);
    let _ = write!(out, " d=\"{}\"/>", path(points, true));
    out
}

/// The width and the depth of a room of four corners from wall to wall, mm: its contour runs
/// along the middles of its walls. On a side with walls of two thicknesses, by the thicker.
fn between_walls(v: &Variant, s: &Space) -> Option<[i64; 2]> {
    if s.contour.len() != 4 {
        return None;
    }
    let side = |i: usize| -> (Xy, Xy) { (s.contour[i], s.contour[(i + 1) % 4]) };
    // How far the walls along a side come into the room.
    let thick = |(a, b): (Xy, Xy)| -> Option<f64> {
        let level = |p: Xy, q: Xy| p.1 == q.1;
        let upright = |p: Xy, q: Xy| p.0 == q.0;
        let along = |w: &&sikkatu_model::Wall| {
            let on =
                |lo: i64, hi: i64, p: i64, q: i64| p.min(q) < hi.max(lo) && p.max(q) > lo.min(hi);
            if level(a, b) && level(w.a, w.b) {
                w.a.1 == a.1 && on(a.0 .0, b.0 .0, w.a.0 .0, w.b.0 .0)
            } else if upright(a, b) && upright(w.a, w.b) {
                w.a.0 == a.0 && on(a.1 .0, b.1 .0, w.a.1 .0, w.b.1 .0)
            } else {
                false
            }
        };
        let walls = v.arch.walls.iter().filter(|w| w.level == s.level);
        walls
            .filter(along)
            .filter_map(|w| v.inside(w.wall_type.as_str()))
            .fold(None, |most, t| Some(most.map_or(t, |m: f64| m.max(t))))
    };
    let length = |(a, b): (Xy, Xy)| ((b.0 .0 - a.0 .0).abs() + (b.1 .0 - a.1 .0).abs()) as f64;
    let straight = |(a, b): (Xy, Xy)| (a.0 == b.0) != (a.1 == b.1);
    if !(0..4).all(|i| straight(side(i))) {
        return None;
    }
    // Between the sides `i + 1` and `i + 3` along the side `i`.
    let clear = |i: usize| -> Option<i64> {
        let walls = thick(side(i + 1))? + thick(side((i + 3) % 4))?;
        Some((length(side(i)) - walls).round() as i64)
    };
    let first_is_width = side(0).0 .1 == side(0).1 .1;
    let (one, other) = (clear(0)?, clear(1)?);
    Some(if first_is_width {
        [one, other]
    } else {
        [other, one]
    })
}

/// What the house stands on: its piles, the caps, the grade beams or the raft over them, and
/// the feet of its columns, under the outline of the lowest storey. None before the frame has
/// a foundation.
pub fn foundation(p: &Project) -> Option<String> {
    let s = &p.structure;
    if s.footings.is_empty() && s.piles.is_empty() {
        return None;
    }
    let mut pen = Svg::default();
    let same = |q: [f64; 2]| q;
    axes(&mut pen, &p.grid, around(&p.arch.spaces, &p.grid), &same);
    let axis = |id: &str| {
        p.grid
            .iter()
            .find(|g| g.id.as_str() == id)
            .map(|g| g.pos_mm.0)
    };
    let size = |id: &str| {
        let found = p.lib.sections.iter().find(|x| x.id.as_str() == id);
        found.map_or([200.0, 200.0], |x| [x.b_mm.0 as f64, x.h_mm.0 as f64])
    };
    let square = |x: f64, y: f64, [b, h]: [f64; 2]| {
        let (b, h) = (b / 2.0, h / 2.0);
        [
            [x - b, y - h],
            [x + b, y - h],
            [x + b, y + h],
            [x - b, y + h],
        ]
    };
    // The beams go under the caps, the raft under both.
    let mut footings: Vec<_> = s.footings.iter().collect();
    footings.sort_by_key(|f| match f.kind {
        FootingKind::Raft => 0,
        FootingKind::GradeBeam => 1,
        FootingKind::PileCap => 2,
    });
    for f in footings {
        pen.element(Some(f.id.as_str()));
        if let Some(c) = &f.contour {
            let points: Vec<[f64; 2]> = c.iter().map(|q| [q.0 .0 as f64, q.1 .0 as f64]).collect();
            pen.solid(&points, "CAP");
            continue;
        }
        let node = |n: &sikkatu_model::Node| Some([axis(n.x.as_str())?, axis(n.y.as_str())?]);
        let ends = f.a.as_ref().and_then(node).zip(f.b.as_ref().and_then(node));
        let Some(([ax, ay], [bx, by])) = ends else {
            continue;
        };
        let wide = f.section.as_ref().map_or(200.0, |id| size(id.as_str())[0]) / 2.0;
        let (x, y) = if ay == by { (0.0, wide) } else { (wide, 0.0) };
        let (x0, x1) = (ax.min(bx) as f64, ax.max(bx) as f64);
        let (y0, y1) = (ay.min(by) as f64, ay.max(by) as f64);
        let corners = [
            [x0 - x, y0 - y],
            [x1 + x, y0 - y],
            [x1 + x, y1 + y],
            [x0 - x, y1 + y],
        ];
        pen.solid(&corners, "CAP");
        // The flank its facing stands on (PR 4.9).
        if let Some(r) = sikkatu_model::facade::flank_rect(p, f) {
            let [x0, y0, x1, y1] = [r.x0, r.y0, r.x1, r.y1].map(|v| v as f64);
            pen.solid(&[[x0, y0], [x1, y0], [x1, y1], [x0, y1]], "CAP");
        }
    }
    for c in &s.columns {
        let node = axis(c.node.x.as_str()).zip(axis(c.node.y.as_str()));
        if let Some((x, y)) = node {
            pen.element(Some(c.id.as_str()));
            pen.solid(&square(x as f64, y as f64, size(c.section.as_str())), "COL");
        }
    }
    for q in &s.piles {
        pen.element(Some(q.id.as_str()));
        let at = square(q.x_mm.0 as f64, q.y_mm.0 as f64, size(q.section.as_str()));
        pen.solid(&at, "PILE");
    }
    let lowest = p.levels.iter().min_by_key(|l| l.elevation_mm.0);
    let mut under = String::from("<g class=\"outline\" fill=\"#f3f5f8\">");
    for r in p
        .arch
        .spaces
        .iter()
        .filter(|r| Some(&r.level) == lowest.map(|l| &l.id))
    {
        let points = r.contour.iter().map(|q| [q.0 .0 as f64, q.1 .0 as f64]);
        let _ = write!(under, "<path d=\"{}\"/>", path(points, true));
    }
    under.push_str("</g>");
    Some(pen.page(&under))
}

/// The plot with the house in it: each side is an element, `edge-0` from the first corner to
/// the second and so on, with its length; the road lies along its side, the house keeps inside
/// the line of the setbacks, an arrow shows the north. None while there is no plot.
pub fn plot(p: &Project) -> Option<String> {
    let boundary = &p.site.boundary.as_ref()?.value;
    let real = |q: &Xy| [q.0 .0 as f64, q.1 .0 as f64];
    let ring: Vec<[f64; 2]> = boundary.iter().map(real).collect();
    let word = |name: &str| {
        let words = &TextFile::Messages.value()["screen"]["picture"];
        words[name].as_str().unwrap_or("").to_string()
    };
    let mut pen = Svg::default();
    pen.reach(&ring);
    let [x0, y0, x1, y1] = pen.around?;
    // A plot is much larger than a house: its lines and letters grow with it.
    let size = (x1 - x0).max(y1 - y0);
    let high = (size / 18.0).clamp(LETTERS[0], 40.0 * LETTERS[0]);
    let line = (size / 300.0).round() as i64;
    let mark = |x: f64, y: f64, text: &str| {
        let (x, y) = (x.round() as i64, -(y - 0.35 * high).round() as i64);
        format!("<tspan x=\"{x}\" y=\"{y}\">{}</tspan>", escaped(text))
    };
    let road = p.site.road_edge.as_ref().map(|r| r.value as usize);
    let outwards = if poly(boundary).signed_area_x2() < 0 {
        -1.0
    } else {
        1.0
    };
    let (mut sides, mut letters, mut along) = (String::new(), String::new(), String::new());
    for (i, a) in ring.iter().enumerate() {
        let b = ring[(i + 1) % ring.len()];
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let long = (dx * dx + dy * dy).sqrt();
        if long == 0.0 {
            continue;
        }
        let out = [outwards * dy / long, -outwards * dx / long];
        let to = |q: [f64; 2], by: f64| [q[0] + by * out[0], q[1] + by * out[1]];
        let _ = write!(
            sides,
            "<path data-id=\"edge-{i}\" d=\"{}\"/>",
            path([*a, b], false)
        );
        let is_road = road == Some(i);
        if is_road {
            let strip = [*a, b, to(b, 3.0 * high), to(*a, 3.0 * high)];
            pen.reach(&strip);
            let _ = write!(along, "<path d=\"{}\"/>", path(strip, true));
        }
        // Letters lie flat, so beside an upright side they need more room.
        let metres = num((long / 10.0).round() / 100.0);
        let length = word("length").replace("{n}", &metres);
        let wide = 0.3 * high * length.chars().count() as f64;
        if long < 2.4 * high {
            continue;
        }
        let mid = [a[0] + dx / 2.0, a[1] + dy / 2.0];
        let away = 0.9 * high + wide * out[0].abs();
        let [x, y] = to(mid, if is_road { away.max(1.5 * high) } else { away });
        let mut inside = mark(x, y, &length);
        if is_road {
            inside = mark(x, y + 0.65 * high, &word("road")) + &mark(x, y - 0.65 * high, &length);
        }
        pen.reach(&[[x - wide, y - high], [x + wide, y + high]]);
        let _ = write!(letters, "<text data-id=\"edge-{i}\">{inside}</text>");
    }
    let mut north = String::new();
    if let Some(n) = &p.site.north_angle_deg {
        let (nx, ny) = sikkatu_geom::from_north(n.value.0);
        let [_, _, right, top] = pen.around?;
        let from = [right + 2.5 * high, top - 3.5 * high];
        let at = |along: f64, aside: f64| {
            let (along, aside) = (along * high, aside * high);
            [
                from[0] + along * nx - aside * ny,
                from[1] + along * ny + aside * nx,
            ]
        };
        let arrow = [at(2.4, 0.0), at(0.0, 0.7), at(0.5, 0.0), at(0.0, -0.7)];
        let [x, y] = at(3.2, 0.0);
        pen.reach(&arrow);
        pen.reach(&[[x - high, y - high], [x + high, y + high]]);
        north = format!("<path d=\"{}\"/>", path(arrow, true));
        let _ = write!(letters, "<text>{}</text>", mark(x, y, &word("north")));
    }
    let keep = p.site.setbacks.as_ref().and_then(|s| {
        let by: Vec<i64> = s.value.iter().map(|m| m.0).collect();
        poly(boundary).buildable(&by).ok()
    });
    let mut kept = String::new();
    for shape in keep.iter().flat_map(|r| &r.shapes) {
        let points = shape.outer.points().iter();
        let points = points.map(|q| [q.x as f64, q.y as f64]);
        let _ = write!(kept, "<path d=\"{}\"/>", path(points, true));
    }
    let lowest = p.levels.iter().min_by_key(|l| l.elevation_mm.0);
    let mut house = String::new();
    let rooms = p.arch.spaces.iter();
    for r in rooms.filter(|r| Some(&r.level) == lowest.map(|l| &l.id)) {
        let _ = write!(
            house,
            "<path d=\"{}\"/>",
            path(r.contour.iter().map(real), true)
        );
    }
    let [x0, y0, x1, y1] = pen.around?;
    let air = 0.5 * high;
    let (left, top) = ((x0 - air).round() as i64, -((y1 + air).round() as i64));
    let width = (x1 + air).round() as i64 - left;
    let height = -((y0 - air).round() as i64) - top;
    let ground = path(ring, true);
    let (dash, halo) = (6 * line, (high / 5.0).round() as i64);
    Some(format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{left} {top} {width} {height}\" \
         font-family=\"sans-serif\">\
         <g class=\"road\" fill=\"#dde1e7\">{along}</g>\
         <g class=\"ground\" fill=\"#eaf2e6\"><path d=\"{ground}\"/></g>\
         <g class=\"keep\" stroke=\"#8aa583\" fill=\"none\" stroke-width=\"{line}\" \
         stroke-dasharray=\"{dash} {dash}\">{kept}</g>\
         <g class=\"house\" fill=\"#8d99a8\" stroke=\"#8d99a8\" stroke-width=\"{line}\">{house}</g>\
         <g class=\"sides\" fill=\"none\" stroke=\"#4d6b47\" stroke-width=\"{}\" \
         stroke-linecap=\"round\">{sides}</g>\
         <g class=\"north\" fill=\"#4a5563\">{north}</g>\
         <g class=\"letters\" fill=\"#1d2329\" text-anchor=\"middle\" stroke=\"#ffffff\" \
         stroke-width=\"{halo}\" stroke-linejoin=\"round\" paint-order=\"stroke\" \
         font-size=\"{}\">{letters}</g></svg>",
        2 * line,
        high.round() as i64,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(path: &str) -> String {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        std::fs::read_to_string(root.join(path)).unwrap()
    }

    /// The first variant of b01 of reference.
    fn b01() -> Value {
        let run: Value = serde_json::from_str(&read("tests/plans/b01.seed1.json")).unwrap();
        run["candidates"][0].clone()
    }

    fn house_a() -> Project {
        sikkatu_model::from_json_str(&read("tests/fixtures/house-a/project.json")).unwrap()
    }

    /// The values of the attribute `name` in `svg`, in their order.
    fn all<'a>(svg: &'a str, name: &str) -> Vec<&'a str> {
        let start = format!(" {name}=\"");
        svg.split(&start)
            .skip(1)
            .map(|t| t.split('"').next().unwrap())
            .collect()
    }

    /// Every room, wall and opening of a storey is in its picture under its own id, and
    /// nothing of another storey; the same house gives the same bytes.
    #[test]
    fn picture_has_every_element_of_its_storey() {
        for house in [b01(), super::house(&house_a())] {
            for level in house["levels"].as_array().unwrap() {
                let level = level["id"].as_str().unwrap();
                let svg = storey(&house, level).unwrap().unwrap();
                assert_eq!(svg, storey(&house, level).unwrap().unwrap());
                let mut shown = all(&svg, "data-id");
                shown.sort_unstable();
                shown.dedup();
                let arch = &house["arch"];
                let of = |kind: &str| arch[kind].as_array().unwrap().clone();
                let id = |v: &Value| v["id"].as_str().unwrap().to_string();
                let here = |v: &&Value| v["level"] == level;
                let walls: Vec<String> = of("walls").iter().filter(here).map(id).collect();
                let hosted = |o: &&Value| walls.iter().any(|w| o["host"] == **w);
                let climbs = |s: &&Value| s["from"] == level || s["to"] == level;
                let mut real: Vec<String> = of("spaces").iter().filter(here).map(id).collect();
                real.extend(of("openings").iter().filter(hosted).map(id));
                real.extend(of("stairs").iter().filter(climbs).map(id));
                real.extend(walls);
                real.sort_unstable();
                assert_eq!(shown, real, "{level}");
            }
            assert_eq!(storey(&house, "lvl-9").unwrap(), None);
        }
    }

    /// The risers of the waste pipes of a variant are on every storey they go through (PR 5.7).
    #[test]
    fn picture_has_the_risers() {
        let run: Value = serde_json::from_str(&read("tests/plans/b02.seed1.json")).unwrap();
        let house = &run["candidates"][0];
        for level in house["levels"].as_array().unwrap() {
            let level = level["id"].as_str().unwrap();
            let svg = storey(house, level).unwrap().unwrap();
            assert_eq!(svg.matches("<g class=\"drain\"").count(), 1, "{level}");
        }
        let svg = storey(&super::house(&house_a()), "lvl-1").unwrap().unwrap();
        assert!(!svg.contains("drain"));
    }

    /// The size a person is told of a room is the one its area is counted by.
    #[test]
    fn picture_tells_a_room_from_wall_to_wall() {
        let mut told = 0;
        for house in [b01(), super::house(&house_a())] {
            for level in house["levels"].as_array().unwrap() {
                let svg = storey(&house, level["id"].as_str().unwrap())
                    .unwrap()
                    .unwrap();
                for room in svg.split("<path data-id=\"spc-").skip(1) {
                    let one = |name: &str| {
                        let text = room.split_once("d=\"M").unwrap().0;
                        let found = all(text, name);
                        found.first().map(|v| v.parse::<f64>().unwrap())
                    };
                    let (Some(w), Some(d)) = (one("data-w"), one("data-d")) else {
                        continue;
                    };
                    let area = one("data-area").unwrap();
                    assert!(
                        (w * d / 1e6 - area).abs() < 0.02 * area,
                        "{w} x {d}: {area}"
                    );
                    told += 1;
                }
            }
        }
        assert!(told > 12, "{told}");
    }

    /// A door opens where the plan says it does: the leaf and its arc meet at the free end.
    /// The words of a project cannot be taken for markup.
    #[test]
    fn picture_is_not_mirrored_and_holds_any_name() {
        let mut house = b01();
        let level = house["levels"][0]["id"].as_str().unwrap().to_string();
        let spaces = house["arch"]["spaces"].as_array_mut().unwrap();
        let room = spaces.iter_mut().find(|s| s["level"] == *level).unwrap();
        room["name"] = json!("<b>\"Kitchen\" & 'bar'\u{7}");
        let svg = storey(&house, &level).unwrap().unwrap();
        assert!(!svg.contains("<b>") && !svg.contains('\u{7}'));
        assert!(svg.contains("data-name=\"&lt;b&gt;&quot;Kitchen&quot; &amp; &#39;bar&#39; \""));
        let doors = svg.split("<g class=\"door\"").nth(1).unwrap();
        let doors = doors.split("</g>").next().unwrap();
        let mut swung = 0;
        for d in all(doors, "d").into_iter().filter(|d| d.contains('A')) {
            let (lines, arc) = d.rsplit_once('M').unwrap();
            let leaf = lines.rsplit_once('L').unwrap().1;
            let ends = [
                arc.split('A').next().unwrap(),
                arc.rsplit(" 0 0 0 ").next().unwrap(),
            ];
            assert!(ends.contains(&leaf), "{d}");
            swung += 1;
        }
        assert!(swung > 3, "{swung}");
    }

    /// Every pile, cap, grade beam and column is in the picture of the foundation; a house
    /// without a frame has none.
    #[test]
    fn picture_of_the_foundation() {
        let mut p = house_a();
        let svg = foundation(&p).unwrap();
        let mut shown = all(&svg, "data-id");
        shown.sort_unstable();
        let s = &p.structure;
        let mut real: Vec<&str> = s.piles.iter().map(|x| x.id.as_str()).collect();
        real.extend(s.footings.iter().map(|x| x.id.as_str()));
        real.extend(s.columns.iter().map(|x| x.id.as_str()));
        real.sort_unstable();
        assert_eq!(shown, real);
        p.structure = Default::default();
        assert_eq!(foundation(&p), None);
    }

    /// What is inside the group `name` of a picture.
    fn group<'a>(svg: &'a str, name: &str) -> &'a str {
        let start = format!("<g class=\"{name}\"");
        let from = svg.split_once(&start).unwrap_or_else(|| panic!("{name}")).1;
        from.split("</g>").next().unwrap()
    }

    /// Every side of the plot is there under its number and has its length, however the plot
    /// was drawn round; the road lies along its side and outside; the house is in it.
    #[test]
    fn picture_of_the_plot() {
        let mut p = house_a();
        let point = |x: i64, y: i64| Xy::new(x, y);
        let ring = vec![point(0, 0), point(30_000, 0), point(24_000, 18_000)];
        for turned in [false, true] {
            let site = p.site.boundary.as_mut().unwrap();
            site.value = ring.clone();
            if turned {
                site.value.reverse();
            }
            // The side along the bottom.
            let road = u32::from(turned);
            p.site.road_edge.as_mut().unwrap().value = road;
            p.site.setbacks.as_mut().unwrap().value.truncate(3);
            let svg = plot(&p).unwrap();
            let sides = group(&svg, "sides");
            assert_eq!(all(sides, "data-id"), ["edge-0", "edge-1", "edge-2"]);
            let letters = group(&svg, "letters");
            let lengths = ["30", "19", "30"].map(|n| format!("{n} \u{43c}"));
            for n in &lengths {
                assert!(letters.contains(n.as_str()), "{n}: {letters}");
            }
            let of_road = format!("<text data-id=\"edge-{road}\">");
            let of_road = letters.split_once(&of_road).unwrap().1;
            let of_road = of_road.split("</text>").next().unwrap();
            assert_eq!(of_road.matches("<tspan").count(), 2, "{of_road}");
            // Below the plot, where `y` of a picture is more than nothing.
            let strip = all(group(&svg, "road"), "d")[0].to_string();
            let ys = strip.split(['M', 'L', 'Z']).filter(|q| !q.is_empty());
            let ys = ys.map(|q| q.split_once(' ').unwrap().1.parse::<i64>().unwrap());
            assert!(
                ys.clone().all(|y| y >= 0) && ys.max() > Some(1000),
                "{strip}"
            );
            let rooms = p.arch.spaces.iter().filter(|s| s.level.as_str() == "lvl-1");
            assert_eq!(group(&svg, "house").matches("<path").count(), rooms.count());
            assert_eq!(group(&svg, "keep").matches("<path").count(), 1);
            assert_eq!(group(&svg, "north").matches("<path").count(), 1);
            assert_eq!(svg, plot(&p).unwrap());
        }
        p.site.boundary = None;
        assert_eq!(plot(&p), None);
    }

    /// A heavy thing of the user stands on its storey, and on no other; one on the roof stands
    /// in no room.
    #[test]
    fn picture_has_the_heavy_things() {
        let mut p = house_a();
        let thing = |id: &str, room: &str, on_roof: bool| {
            let source = json!({"kind": "assumption", "reason": "a sample"});
            let size = [1000, 800, 1200];
            serde_json::from_value(json!({
                "id": id, "kind": "water_tank", "mass_kg": 1030, "size_mm": size,
                "room": room, "on_roof": on_roof, "source": source,
            }))
            .unwrap()
        };
        let upstairs = p.arch.spaces.iter().find(|s| s.level.as_str() == "lvl-2");
        let upstairs = upstairs.unwrap().id.to_string();
        p.design_settings.things = Some(vec![
            thing("thg-1", "spc-1", false),
            thing("thg-2", &upstairs, true),
        ]);
        let house = super::house(&p);
        let ground = storey(&house, "lvl-1").unwrap().unwrap();
        assert_eq!(all(group(&ground, "thing"), "data-id"), ["thg-1"]);
        let above = storey(&house, "lvl-2").unwrap().unwrap();
        assert!(!above.contains("thg-"));
    }
}
