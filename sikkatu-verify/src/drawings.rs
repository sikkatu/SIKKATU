// SPDX-License-Identifier: AGPL-3.0-or-later
//! The drawings of a release read back (PR 6.4), by a reader of its own: it takes a DXF group by
//! group, as any CAD does, and knows nothing of who wrote it.
//!
//! `dxf-roundtrip-mismatch` says where a drawing is not what was released. It holds as many
//! entities of each kind on each layer as `counts.dxf` of `manifest.json` says and the same
//! strings; a dimension says what there is between its two points, and so does the number in its
//! picture; every layer is one of `data/layers.json`; all but the title block lies in the frame.
//!
//! `sheet-incomplete` says where one cannot build by a sheet though the file is whole. Its `rule` is
//!
//! - `empty`: nothing is drawn on it;
//! - `room`: a room of the house has no number on the plans, or its area does not stand there;
//! - `opening`: a door or a window has no mark there, or the list beside the plan not its size;
//! - `reference`: the sheet leads to one that is not in the release;
//! - `overlap`: one text stands on another;
//! - `stamp`: the title block lacks the number of the sheet or the name of the house.
//!
//! The rooms and the openings are looked for while the release is of the house as it stands.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use std::sync::OnceLock;

use serde::Deserialize;
use serde_json::{json, Value};
use sikkatu_ifc::guid;
use sikkatu_model::lang::{num2, object, ByLang, TextFile};
use sikkatu_model::{sha256_hex, Code, Issue, Project};

type P2 = [f64; 2];

/// How far a dimension may be from what it measures, mm.
const SIZE_MM: f64 = 0.5;
/// So much of an entity may be beyond the frame: a part of the width of the paper.
const EDGE: f64 = 0.001;
/// No text is narrower than that, by the height of its letters: a part of the width of a usual one.
/// So two that meet by this width stand on each other whatever font there is.
const LETTER: f64 = 0.55;
/// So much of the height of a text may be on another one.
const TOUCH: f64 = 0.25;
/// How many of the differences the message of a finding tells; its data has them all.
const TOLD: usize = 6;

/// An entity of a drawing: its kind and its groups.
struct Entity<'a> {
    kind: &'a str,
    groups: Vec<(i32, &'a str)>,
}

impl<'a> Entity<'a> {
    fn text(&self, code: i32) -> &'a str {
        self.groups.iter().find(|g| g.0 == code).map_or("", |g| g.1)
    }

    fn numbers(&self, code: i32) -> impl Iterator<Item = f64> + '_ {
        let own = self.groups.iter().filter(move |g| g.0 == code);
        own.filter_map(|g| g.1.trim().parse().ok())
    }

    fn number(&self, code: i32) -> f64 {
        self.numbers(code).next().unwrap_or(0.0)
    }

    fn point(&self, code: i32) -> P2 {
        [self.number(code), self.number(code + 10)]
    }

    fn layer(&self) -> &'a str {
        self.text(8)
    }

    /// What it says, where it is a text or a paragraph; a long one of these is in pieces.
    fn says(&self) -> Option<String> {
        match self.kind {
            "TEXT" => Some(self.text(1).to_string()),
            "MTEXT" => {
                let pieces = self.groups.iter().filter(|g| g.0 == 3 || g.0 == 1);
                Some(pieces.map(|g| g.1).collect())
            }
            _ => None,
        }
    }

    /// What its XDATA tells after `of`: the elements it shows (`guid:`), the sheet it leads to
    /// (`sheet:`).
    fn tells<'b>(&'b self, of: &'b str) -> impl Iterator<Item = &'a str> + 'b {
        let own = self.groups.iter().filter(|g| g.0 == 1000);
        own.filter_map(move |g| g.1.strip_prefix(of))
    }

    /// The points it reaches to.
    fn reach(&self) -> Vec<P2> {
        let all = || self.numbers(10).zip(self.numbers(20)).map(|(x, y)| [x, y]);
        match self.kind {
            "LINE" => vec![self.point(10), self.point(11)],
            "LWPOLYLINE" => all().collect(),
            // The first point is how high it lies.
            "HATCH" => all()
                .skip(1)
                .take(self.numbers(93).sum::<f64>() as usize)
                .collect(),
            "CIRCLE" => {
                let ([x, y], r) = (self.point(10), self.number(40));
                vec![[x - r, y - r], [x + r, y + r]]
            }
            "ARC" => {
                let ([x, y], r) = (self.point(10), self.number(40));
                let end = |code: i32| {
                    let (sin, cos) = libm::sincos(self.number(code).to_radians());
                    [x + r * cos, y + r * sin]
                };
                vec![end(50), end(51)]
            }
            "DIMENSION" => [10, 11, 13, 14].map(|c| self.point(c)).to_vec(),
            "TEXT" => vec![self.stands()],
            "MTEXT" => vec![self.point(10)],
            _ => Vec::new(),
        }
    }

    /// The point a text stands by: one that is not set out from its left end has a second one.
    fn stands(&self) -> P2 {
        let left = self.number(72) == 0.0 && self.number(73) == 0.0;
        self.point(if left { 10 } else { 11 })
    }

    /// The least room its letters take, by its corners.
    fn room(&self) -> [P2; 4] {
        let high = self.number(40);
        // What Thai writes over and under a letter stands on it.
        let over = |c: char| matches!(c, '\u{e31}' | '\u{e34}'..='\u{e3a}' | '\u{e47}'..='\u{e4e}');
        let letters = self.text(1).trim().chars().filter(|c| !over(*c)).count();
        let long = letters as f64 * LETTER * high;
        let from = match self.number(72) as i64 {
            1 | 4 => -long / 2.0,
            2 => -long,
            _ => 0.0,
        };
        let foot = match self.number(73) as i64 {
            2 => -high / 2.0,
            3 => -high,
            _ => 0.0,
        };
        let (sin, cos) = libm::sincos(self.number(50).to_radians());
        let [x, y] = self.stands();
        let on = |u: f64, v: f64| [x + cos * u - sin * v, y + sin * u + cos * v];
        [
            on(from, foot),
            on(from + long, foot),
            on(from + long, foot + high),
            on(from, foot + high),
        ]
    }
}

/// How far two rooms go into one another, across the narrowest way; none where they are apart.
fn into(a: &[P2; 4], b: &[P2; 4]) -> f64 {
    let along = |of: &[P2; 4], k: usize| {
        let side = [of[k + 1][0] - of[k][0], of[k + 1][1] - of[k][1]];
        let long = (side[0] * side[0] + side[1] * side[1]).sqrt();
        if long < 1e-9 {
            return 0.0;
        }
        let span = |r: &[P2; 4]| {
            let on = r.map(|p| (p[0] * side[0] + p[1] * side[1]) / long);
            on.into_iter()
                .fold([f64::MAX, f64::MIN], |[lo, hi], v| [lo.min(v), hi.max(v)])
        };
        let ([a0, a1], [b0, b1]) = (span(a), span(b));
        a1.min(b1) - a0.max(b0)
    };
    let all = [along(a, 0), along(a, 1), along(b, 0), along(b, 1)];
    all.into_iter().fold(f64::MAX, f64::min)
}

/// A drawing: what it shows, and the pictures of its dimensions by their names.
struct Drawing<'a> {
    all: Vec<Entity<'a>>,
    pictures: BTreeMap<&'a str, Vec<Entity<'a>>>,
}

impl<'a> Drawing<'a> {
    /// None when the text is no DXF, or its end is missing.
    fn read(text: &'a str) -> Option<Drawing<'a>> {
        let mut out = Drawing {
            all: Vec::new(),
            pictures: BTreeMap::new(),
        };
        let (mut section, mut block, mut last) = ("", "", None::<Entity>);
        let mut lines = text.lines();
        while let (Some(code), Some(value)) = (lines.next(), lines.next()) {
            let code: i32 = code.trim().parse().ok()?;
            let value = value.trim_end_matches('\r');
            if code != 0 {
                if let Some(e) = &mut last {
                    e.groups.push((code, value));
                }
                continue;
            }
            // One is over where the next begins.
            if let Some(e) = last.take() {
                match (e.kind, section) {
                    ("SECTION", _) => section = e.text(2),
                    ("ENDSEC", _) => section = "",
                    ("BLOCK", _) => block = e.text(2),
                    ("ENDBLK", _) => block = "",
                    (_, "ENTITIES") => out.all.push(e),
                    (_, "BLOCKS") if block.starts_with("*D") => {
                        out.pictures.entry(block).or_default().push(e);
                    }
                    _ => {}
                }
            }
            if value == "EOF" {
                return (!out.all.is_empty()).then_some(out);
            }
            last = Some(Entity {
                kind: value,
                groups: Vec::new(),
            });
        }
        None
    }

    /// How many entities of each kind there are on each layer.
    fn layers(&self) -> BTreeMap<&'a str, BTreeMap<&'a str, u64>> {
        let mut out: BTreeMap<&str, BTreeMap<&str, u64>> = BTreeMap::new();
        for e in &self.all {
            *out.entry(e.layer()).or_default().entry(e.kind).or_default() += 1;
        }
        out
    }

    /// The hash of its strings with the numbers of its dimensions: in the order of their letters,
    /// a line for each.
    fn texts(&self) -> String {
        let pictures = self.pictures.values().flatten();
        let mut all: Vec<String> = self
            .all
            .iter()
            .chain(pictures)
            .filter_map(Entity::says)
            .collect();
        all.sort_unstable();
        let lines: String = all.iter().flat_map(|t| [t.as_str(), "\n"]).collect();
        sha256_hex(lines.as_bytes()).as_str().to_string()
    }

    /// The corners of its frame: the largest closed line of four points on the layer of the frame.
    fn frame(&self) -> Option<[P2; 2]> {
        let closed = |e: &&Entity| {
            let line = e.kind == "LWPOLYLINE" && e.layer() == "FRAME";
            line && e.number(70) as i64 & 1 == 1 && e.number(90) as i64 == 4
        };
        let about = |e: &Entity| {
            let all = e.reach();
            let of = |k: usize| all.iter().map(move |p| p[k]);
            let lo = [0, 1].map(|k| of(k).fold(f64::MAX, f64::min));
            [lo, [0, 1].map(|k| of(k).fold(f64::MIN, f64::max))]
        };
        let own = self.all.iter().filter(closed).map(about);
        own.max_by(|a, b| (a[1][0] - a[0][0]).total_cmp(&(b[1][0] - b[0][0])))
    }

    /// What it shows of the house, and what is told about that.
    fn drawn(&self) -> impl Iterator<Item = &Entity<'a>> {
        let own = |e: &&Entity| !matches!(e.layer(), "FRAME" | "TITLE" | "PAPER");
        self.all.iter().filter(own)
    }

    /// The dimensions that say something else than they measure.
    fn untrue(&self) -> Vec<String> {
        let mut out = Vec::new();
        for e in self.all.iter().filter(|e| e.kind == "DIMENSION") {
            let ([a, b], said) = ([13, 14].map(|c| e.point(c)), e.number(42));
            let (sin, cos) = libm::sincos(e.number(50).to_radians());
            let long = ((b[0] - a[0]) * cos + (b[1] - a[1]) * sin).abs();
            if (long - said).abs() > SIZE_MM {
                out.push(format!("{said} \u{2260} {long:.1}"));
            }
            let seen = self.pictures.get(e.text(2)).into_iter().flatten();
            let mut seen = seen
                .filter_map(Entity::says)
                .filter_map(|t| t.parse::<f64>().ok());
            match seen.next() {
                None => out.push(format!("{said} \u{2260} -")),
                Some(v) if (v - said).abs() > SIZE_MM => out.push(format!("{said} \u{2260} {v}")),
                Some(_) => {}
            }
        }
        out
    }
}

/// The names of the layers of our drawings.
fn known_layers() -> &'static BTreeSet<String> {
    #[derive(Deserialize)]
    struct File {
        layers: Vec<Layer>,
    }
    #[derive(Deserialize)]
    struct Layer {
        name: String,
    }
    static L: OnceLock<BTreeSet<String>> = OnceLock::new();
    L.get_or_init(|| {
        let file: File = serde_json::from_str(include_str!("../../data/layers.json"))
            .expect("data/layers.json holds the layers of the drawings");
        file.layers.into_iter().map(|l| l.name).collect()
    })
}

/// The number of the sheet a file is: `A-01` of `drawings/A-01_plan-lvl-1.dxf`.
fn number(path: &str) -> &str {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.split(['_', '.']).next().unwrap_or(name)
}

/// The paths of the drawings the manifest counts.
fn paths(m: &Value) -> Vec<&str> {
    let all = m["counts"]["dxf"].as_object();
    all.into_iter()
        .flat_map(|a| a.keys())
        .map(String::as_str)
        .collect()
}

/// Whether the manifest counts any drawing.
pub fn lists_drawings(m: &Value) -> bool {
    !paths(m).is_empty()
}

/// What of the drawings of the release in `dir` is not as its manifest `m` says, or not true in
/// itself.
pub fn differences(dir: &Path, m: &Value) -> Vec<String> {
    let mut out = Vec::new();
    for path in paths(m) {
        let (said, sheet) = (&m["counts"]["dxf"][path], number(path));
        let Ok(bytes) = fs::read(dir.join(path)) else {
            out.push(format!("{path} -"));
            continue;
        };
        let text = String::from_utf8_lossy(&bytes);
        let Some(d) = Drawing::read(&text) else {
            out.push(format!("{path} ?"));
            continue;
        };
        let found = d.layers();
        let count = |layer: &str, kind: &str| {
            let own = found.get(layer).and_then(|own| own.get(kind));
            own.copied().unwrap_or(0)
        };
        let listed = said["layers"].as_object().into_iter().flatten();
        let listed = listed.flat_map(|(l, own)| {
            let own = own.as_object().into_iter().flatten();
            own.map(move |(kind, n)| (l.as_str(), kind.as_str(), n.as_u64()))
        });
        let want: BTreeMap<(&str, &str), Option<u64>> =
            listed.map(|(l, kind, n)| ((l, kind), n)).collect();
        for ((layer, kind), n) in &want {
            let got = count(layer, kind);
            if *n != Some(got) {
                let n = n.map_or("?".to_string(), |n| n.to_string());
                out.push(format!("{sheet} {layer} {kind} {n}/{got}"));
            }
        }
        for (layer, own) in &found {
            for (kind, n) in own
                .iter()
                .filter(|(kind, _)| !want.contains_key(&(*layer, **kind)))
            {
                out.push(format!("{sheet} {layer} {kind} 0/{n}"));
            }
            if !known_layers().contains(*layer) {
                out.push(format!("{sheet} {layer}?"));
            }
        }
        if said["texts"] != d.texts().as_str() {
            out.push(format!("{sheet} texts"));
        }
        out.extend(d.untrue().into_iter().map(|t| format!("{sheet} {t}")));
        let Some([lo, hi]) = d.frame() else {
            out.push(format!("{sheet} FRAME?"));
            continue;
        };
        let edge = (hi[0] - lo[0]) * EDGE;
        let beyond = |p: &P2| (0..2).any(|k| p[k] < lo[k] - edge || p[k] > hi[k] + edge);
        let mut out_of: BTreeMap<(&str, &str), u64> = BTreeMap::new();
        for e in d.drawn().filter(|e| e.reach().iter().any(beyond)) {
            *out_of.entry((e.layer(), e.kind)).or_default() += 1;
        }
        let of = |((layer, kind), n)| format!("{sheet} {layer} {kind} {n} > FRAME");
        out.extend(out_of.into_iter().map(of));
    }
    out
}

/// The finding for differences.
pub fn mismatch(differences: &[String]) -> Issue {
    let mut told = differences[..differences.len().min(TOLD)].join("; ");
    if differences.len() > TOLD {
        told.push_str("; \u{2026}");
    }
    Issue::new(Code::DxfRoundtripMismatch, Vec::new(), &[("detail", told)])
        .with_data("differences", json!(differences))
}

/// How the findings about a sheet are told, `data/texts_*.json`, object `sheets_check`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Words {
    empty: String,
    room: String,
    opening: String,
    reference: String,
    overlap: String,
    stamp: String,
}

fn words() -> &'static Words {
    static W: ByLang<Words> = ByLang::new();
    object(TextFile::Texts, "sheets_check", &W)
}

/// `sheet-incomplete` for the sheet with the number `sheet`; `vars` go into the words of the rule.
fn lacks(sheet: &str, rule: &str, words: &str, ids: &[&str], vars: &[(&str, &str)]) -> Issue {
    let detail = vars.iter().fold(words.to_string(), |t, (k, v)| {
        t.replace(&format!("{{{k}}}"), v)
    });
    let vars = [("sheet", sheet.to_string()), ("detail", detail)];
    let ids = ids.iter().map(|id| id.to_string()).collect();
    Issue::new(Code::SheetIncomplete, ids, &vars)
        .with_data("rule", json!(rule))
        .with_data("sheet", json!(sheet))
}

/// What one lacks who builds by the drawings of the release in `dir` with the manifest `m`; `now` is
/// the house while the release is of it.
pub fn incomplete(dir: &Path, m: &Value, now: Option<&Project>) -> Vec<Issue> {
    let read = |path: &str| fs::read(dir.join(path)).ok();
    let files = paths(m)
        .into_iter()
        .filter_map(|p| Some((number(p), read(p)?)));
    let files: Vec<(&str, String)> = files
        .map(|(n, b)| (n, String::from_utf8_lossy(&b).into_owned()))
        .collect();
    // A file that is no drawing has a finding of its own.
    let sheets = files
        .iter()
        .filter_map(|(n, text)| Some((*n, Drawing::read(text)?)));
    let sheets: Vec<(&str, Drawing)> = sheets.collect();
    let known: BTreeSet<&str> = files.iter().map(|f| f.0).collect();
    let house = m["project"]["title"].as_str().unwrap_or("");
    let t = words();
    let mut out = Vec::new();
    for (sheet, d) in &sheets {
        if d.drawn().next().is_none() {
            out.push(lacks(sheet, "empty", &t.empty, &[], &[]));
        }
        if !titled(d, sheet, house) {
            out.push(lacks(sheet, "stamp", &t.stamp, &[], &[]));
        }
        let to: BTreeSet<&str> = d.all.iter().flat_map(|e| e.tells("sheet:")).collect();
        for to in to.difference(&known) {
            out.push(lacks(sheet, "reference", &t.reference, &[], &[("to", to)]));
        }
        let numbers = d.pictures.values().flatten();
        let texts = d.all.iter().chain(numbers).filter(|e| e.kind == "TEXT");
        let texts: Vec<(&str, f64, [P2; 4])> =
            texts.map(|e| (e.text(1), e.number(40), e.room())).collect();
        for (i, (a, high, room)) in texts.iter().enumerate() {
            for (b, other, at) in &texts[i + 1..] {
                if into(room, at) > TOUCH * high.min(*other) {
                    let vars = [("a", *a), ("b", *b)];
                    out.push(lacks(sheet, "overlap", &t.overlap, &[], &vars));
                }
            }
        }
    }
    if let Some(p) = now.filter(|_| known.iter().any(|n| n.starts_with("A-"))) {
        unnamed(p, &sheets, &mut out);
    }
    out
}

/// Whether the title block of a drawing says which sheet of which house it is.
fn titled(d: &Drawing, sheet: &str, house: &str) -> bool {
    let own = d.all.iter().filter(|e| e.layer() == "TITLE");
    let said: Vec<String> = own.filter_map(Entity::says).collect();
    // A long name is in rows.
    let bare = |t: &str| t.chars().filter(|c| !c.is_whitespace()).collect::<String>();
    said.iter().any(|t| t == sheet) && bare(&said.concat()).contains(&bare(house))
}

/// The rooms and the openings of the house `p` that are not told on its plans.
fn unnamed(p: &Project, sheets: &[(&str, Drawing)], out: &mut Vec<Issue>) {
    let mut storeys: Vec<_> = p.levels.iter().collect();
    storeys.sort_by_key(|l| l.elevation_mm.0);
    let plan = |level: &sikkatu_model::LvlId| {
        let at = storeys.iter().position(|l| &l.id == level).unwrap_or(0);
        format!("A-{:02}", at + 1)
    };
    // The plan has a text about the element, and `more` stands on it too.
    let told = |sheet: &str, id: &str, more: &str| {
        let name = guid(p.meta.uuid.as_str(), &[id]);
        let own = sheets.iter().find(|(n, _)| *n == sheet);
        own.is_some_and(|(_, d)| {
            let texts = || d.all.iter().filter(|e| e.kind == "TEXT");
            let mark = texts().any(|e| e.tells("guid:").any(|g| g == name));
            mark && texts().any(|e| e.text(1) == more)
        })
    };
    let t = words();
    for s in &p.arch.spaces {
        let (sheet, id) = (plan(&s.level), s.id.as_str());
        if !told(&sheet, id, &num2(s.net_area_m2.0)) {
            out.push(lacks(&sheet, "room", &t.room, &[id], &[("id", id)]));
        }
    }
    for o in &p.arch.openings {
        let Some(wall) = p.arch.walls.iter().find(|w| w.id == o.host) else {
            continue;
        };
        let (sheet, id) = (plan(&wall.level), o.id.as_str());
        let size = format!("{}\u{d7}{}", o.width_mm.0, o.head_mm.0 - o.sill_mm.0);
        if !told(&sheet, id, &size) {
            out.push(lacks(&sheet, "opening", &t.opening, &[id], &[("id", id)]));
        }
    }
}
