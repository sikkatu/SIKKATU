// SPDX-License-Identifier: AGPL-3.0-or-later
//! The frame of a roof on paper (`roof.run`, PR 5.7): the sheets a carpenter builds by, and the
//! schedule `rafters.csv` one buys and cuts by.
//!
//! A sheet is a DXF of its own, in millimetres of the house, with a frame and a title block
//! ([`crate::paper`]): what the roof was reckoned for and what it is made of; the whole frame
//! from above one corner; the plan of the plates, the posts and all that stands in the concrete
//! before it is poured; the plan of the rafters; two sections, over a house that is no rectangle
//! more of them; every kind of joint in two or three views with its sizes; the members as they are cut. The words are those of
//! `data/texts_*.json`, object `rafters`.
//!
//! The terraces on the roofs of a house have sheets of their own at the end ([`terrace`]); where the
//! house has no such frame these are all there are ([`of_terraces`]).

use sikkatu_model::rafters::{JointKind, RoofFrame};
use sikkatu_model::Project;

use crate::paper::{sheets, Paper, Title, P2};

mod buy;
mod cover;
mod cuts;
mod house;
mod joint;
mod notes;
mod parts;
mod plan;
pub(crate) mod table;
pub(crate) mod terrace;
mod terrace_joint;
mod valley;
mod whole;
mod words;

pub use buy::csv;
pub use words::{words, Words};

pub(crate) use cuts::metres;
pub(crate) use joint::free;
pub(crate) use plan::holds;

use house::House;
use joint::Drawing;
use table::Table;

/// Between two joints on a sheet, millimetres of paper.
const JOINTS_APART: P2 = [10.0, 6.0];

/// A sheet before it has its number.
pub(crate) struct Page {
    /// The end of the name of its file.
    name: String,
    title: String,
    paper: Paper,
    format: &'static str,
    /// Its lower left corner in the millimetres it is drawn in.
    corner: P2,
    /// Seen at a slant: no length on it is to scale.
    aslant: bool,
}

/// Where each joint of the frame is drawn with what number, and where that is told: on the
/// plan, or on one of the sections.
pub(crate) struct Refs {
    numbers: Vec<String>,
    sheets: Vec<String>,
    on_plan: Vec<bool>,
    on_section: Vec<Option<usize>>,
}

fn number(sheet: usize) -> String {
    format!("R-{sheet:02}")
}

/// The sheet of the plates and of all that stands in the concrete.
const PLATES: usize = 3;

/// The room of an A3 sheet over its title block, millimetres of paper.
fn room() -> P2 {
    let [w, h] = sheets().formats_mm["A3"];
    let [l, b, r, u] = sheets().margins_mm;
    [w - l - r - 6.0, h - b - u - 4.0]
}

/// A sheet of joints: its scale, and the upper left corner of each of them from that of the
/// room.
struct Spread {
    scale: f64,
    joints: Vec<(usize, P2)>,
}

/// Whether a box is on the sheet, beside the title block or over it.
fn clear(lo: P2, hi: P2) -> Option<()> {
    let [wide, high] = room();
    let title = sheets().title_mm.map(|v| v + 2.0);
    let beside = hi[0] <= wide - title[0] || hi[1] <= high - title[1];
    (lo[0] >= 0.0 && hi[0] <= wide && hi[1] <= high && beside).then_some(())
}

/// Where a joint stands on a sheet beside those that are there, as high as there is room for
/// it, on the left; it is made as wide as it may be there.
fn place(d: &mut Drawing, scale: f64, boxes: &[[f64; 4]]) -> Option<P2> {
    let [wide, high] = room();
    let title = sheets().title_mm.map(|v| v + 2.0);
    let mut rooms: Vec<f64> = vec![wide, wide - title[0]];
    rooms.extend(boxes.iter().map(|b| wide - b[2] - JOINTS_APART[0]));
    let mut best: Option<([f64; 2], f64)> = None;
    for room in rooms {
        d.arrange(scale, room);
        // Over the title block a joint may be empty.
        let on = |lo: P2, hi: P2| {
            let part = |p: &[f64; 4]| {
                let at = |i: usize| [lo[0] + p[i], lo[1] + p[i + 1]];
                clear(at(0), at(2)).is_some()
            };
            let inside = hi[0] <= wide && hi[1] <= high;
            (inside && d.parts.iter().all(part)).then_some(())
        };
        if let Some((x, y)) = free(boxes, d.size, JOINTS_APART, on) {
            if best.is_none_or(|b| [y, x] < [b.0[1], b.0[0]]) {
                best = Some(([x, y], room));
            }
        }
    }
    let (at, room) = best?;
    d.arrange(scale, room);
    Some(at)
}

/// Which joints stand on which sheet at these scales: those of one scale together, the first
/// one that is left and as many of the next ones as there is room for.
fn pack(all: &mut [Drawing], scales: &[f64]) -> Vec<Spread> {
    let mut left: Vec<usize> = (0..all.len()).collect();
    let mut out = Vec::new();
    while let Some(first) = left.first().copied() {
        let scale = scales[first];
        let mut boxes: Vec<[f64; 4]> = Vec::new();
        let mut joints: Vec<(usize, P2)> = Vec::new();
        left.retain(|i| {
            let at = if scales[*i] == scale {
                place(&mut all[*i], scale, &boxes)
            } else {
                None
            };
            // One that is too large for any sheet stands alone.
            let at = at.or_else(|| {
                (*i == first).then(|| {
                    all[first].arrange(scale, room()[0]);
                    [0.0; 2]
                })
            });
            let Some([x, y]) = at else { return true };
            let [w, h] = all[*i].size;
            boxes.push([x, y, x + w, y + h]);
            joints.push((*i, [x, y]));
            false
        });
        joints.sort_by(|a, b| a.1[1].total_cmp(&b.1[1]).then(a.1[0].total_cmp(&b.1[0])));
        out.push(Spread { scale, joints });
    }
    out
}

/// The joints on as few sheets as they need, each as large as it may be there.
fn spread(all: &mut [Drawing]) -> Vec<Spread> {
    /// Two of them stand on a sheet, one over another, that are no higher than this together.
    const HALF_MM: f64 = 132.0;
    let mut scales: Vec<f64> = Vec::new();
    // The two scales a joint may have.
    let mut may: Vec<[bool; 2]> = Vec::new();
    for d in all.iter_mut() {
        let own = d.scales();
        let mut high = |k: f64| place(d, k, &[]).map(|_| d.size[1]);
        let two = own[..2]
            .iter()
            .find(|k| high(**k).is_some_and(|h| h <= HALF_MM));
        let one = || own.iter().find(|k| high(**k).is_some());
        let last = &own[own.len() - 1];
        scales.push(*two.or_else(one).unwrap_or(last));
        may.push([0, 1].map(|k| high(own[k]).is_some()));
    }
    // Another scale for one of them where that saves a sheet.
    let mut count = pack(all, &scales).len();
    loop {
        let before = count;
        for i in 0..all.len() {
            for k in [0, 1] {
                let mut other = scales.clone();
                other[i] = all[i].scales()[k];
                if may[i][k] && other[i] != scales[i] {
                    let n = pack(all, &other).len();
                    if n < count {
                        (scales, count) = (other, n);
                    }
                }
            }
        }
        if count == before {
            return pack(all, &scales);
        }
    }
}

/// Without a capital at its beginning.
fn lowered(text: &str) -> String {
    let mut all = text.chars();
    let first = all
        .next()
        .map(|c| c.to_lowercase().to_string())
        .unwrap_or_default();
    first + all.as_str()
}

/// The sheets with what is on them.
fn sheet_list(names: &[(String, String)]) -> Table {
    let w = words();
    let heads = [
        (w.column("sheet"), 18.0, false),
        (w.column("title"), column() - 18.0, false),
    ];
    let mut list = Table::new(w.head("sheets"), &heads);
    let row = |(n, t): &(String, String)| vec![n.clone(), t.clone()];
    list.rows = names.iter().map(row).collect();
    list.of_sheets = true;
    list.fitted()
}

/// Whether the list of the sheets has room under the notes.
fn under_notes(h: &House, list: &Table) -> Result<bool, String> {
    let mut scratch = Paper::new(1.0)?;
    let all = buy::notes(h.f);
    let used = table::notes(&mut scratch, "", &all, [0.0; 2], column());
    Ok(FIRST_MM + used + 6.0 + list.high() <= room()[1])
}

/// The sheet the others are told on: what the roof was reckoned for, the sheets, under that or
/// `beside` it, what is to be bought.
fn first(h: &House, list: &Table, beside: bool, lists: &[Table]) -> Result<Page, String> {
    let w = words();
    let mut paper = Paper::new(1.0)?;
    let [l, b, _, _] = sheets().margins_mm;
    let top = [l + 4.0, b + room()[1] + 1.0];
    p_title(&mut paper, h, top);
    let (column, y) = (column(), FIRST_MM);
    let used = table::notes(
        &mut paper,
        &w.head("notes"),
        &buy::notes(h.f),
        [top[0], top[1] - y],
        column,
    );
    let mut down = y;
    let right = top[0] + column + COLUMNS_APART;
    if beside {
        list.draw(&mut paper, [right, top[1] - down]);
        down += list.high() + TABLES_APART;
    } else {
        list.draw(&mut paper, [top[0], top[1] - y - used - 6.0]);
    }
    for t in lists {
        t.draw(&mut paper, [right, top[1] - down]);
        down += t.high() + TABLES_APART;
    }
    Ok(Page {
        name: "notes".into(),
        title: w.head("general"),
        paper,
        format: "A3",
        corner: [0.0; 2],
        aslant: false,
    })
}

fn p_title(p: &mut Paper, h: &House, at: P2) {
    let text = words().title(h.f);
    p.text(
        &text,
        [at[0], at[1] - 6.0],
        5.0,
        crate::paper::Stand::Left,
        "TEXT",
    );
}

/// Between the two columns of the first sheet, and how wide each of them is.
const COLUMNS_APART: f64 = 8.0;

fn column() -> f64 {
    (room()[0] - COLUMNS_APART) / 2.0
}

/// The head of the first sheet over its columns.
const FIRST_MM: f64 = 12.0;

/// Between two tables one under another.
const TABLES_APART: f64 = 8.0;

/// All that holds the roof together, and the steel of its joints by their numbers: what has
/// room over the title block of the first sheet under what is `used` there, and what goes on in
/// the schedule.
fn lists(h: &House, numbers: &[String], mut used: f64) -> [Vec<Table>; 2] {
    let w = words();
    let room = room()[1] - sheets().title_mm[1] - FIRST_MM - 4.0;
    let heads = [
        (w.column("thing"), column() - 34.0, false),
        (w.column("count"), 16.0, true),
        (w.column("total"), 18.0, true),
    ];
    let mut t = Table::new(w.head("fastenings"), &heads);
    t.rows = buy::things(w, h.f);
    let mut all = t.trimmed().parts(room);
    const WIDE: [f64; 6] = [14.0, 0.0, 44.0, 20.0, 20.0, 22.0];
    let heads: Vec<(String, f64, bool)> = buy::PIECE_COLUMNS
        .iter()
        .zip(WIDE)
        .enumerate()
        .map(|(i, (k, wide))| {
            let rest = column() - WIDE.iter().sum::<f64>();
            (w.column(k), if i == 1 { rest } else { wide }, i > 2)
        })
        .collect();
    let mut t = Table::new(w.head("steel"), &heads);
    t.rows = buy::piece_rows(w, h.f, Some(numbers));
    all.extend(t.trimmed().parts(room));
    let mut out = [Vec::new(), Vec::new()];
    for t in all {
        let more = t.high() + TABLES_APART;
        // One after another: none stands before one that comes before it.
        let here = out[1].is_empty() && used + t.high() <= room;
        used += more;
        out[usize::from(!here)].push(t);
    }
    out
}

/// The schedule of the members on sheets of its own, with how much of each section there is and
/// what of the other lists has no room on the first sheet.
fn schedule(h: &House, rest: Vec<Table>) -> Result<Vec<Page>, String> {
    let w = words();
    let [l, _, _, u] = sheets().margins_mm;
    let high = room()[1] - sheets().title_mm[1] - 2.0;
    let wide = [14.0, 52.0, 44.0, 18.0, 14.0, 20.0, 20.0, 34.0, 30.0];
    let columns: Vec<(String, f64, bool)> = buy::COLUMNS
        .iter()
        .zip(wide)
        .enumerate()
        .map(|(i, (k, wide))| (w.column(k), wide, i > 2 && i != 7))
        .collect();
    let mut t = Table::new(w.head("schedule"), &columns);
    t.rows = buy::members(w, h.f);
    let mut all = t.trimmed().parts(high);
    let heads = [
        (w.column("section"), 60.0, false),
        (w.column("total"), 24.0, true),
        (w.column("volume"), 24.0, true),
        (w.column("kg"), 24.0, true),
    ];
    let mut t = Table::new(w.head("materials"), &heads);
    t.rows = buy::materials(w, h.f);
    all.extend(t.trimmed().parts(high));
    all.extend(rest);
    let top = sheets().formats_mm["A3"][1] - u - 3.0;
    let mut out: Vec<Page> = Vec::new();
    // Beside each other and one under another as long as there is room.
    let mut boxes: Vec<[f64; 4]> = Vec::new();
    for t in all {
        let size = [t.wide(), t.high()];
        let at = match out.last() {
            Some(_) => free(&boxes, size, [TABLES_APART; 2], clear),
            None => None,
        };
        let [x, y] = at.map_or([0.0; 2], |(x, y)| [x, y]);
        if at.is_none() {
            out.push(Page {
                name: format!("schedule-{}", out.len() + 1),
                title: t.name.clone(),
                paper: Paper::new(1.0)?,
                format: "A3",
                corner: [0.0; 2],
                aslant: false,
            });
            boxes.clear();
        }
        boxes.push([x, y, x + size[0], y + size[1]]);
        if let Some(page) = out.last_mut() {
            t.draw(&mut page.paper, [l + 4.0 + x, top - y]);
        }
    }
    Ok(out)
}

/// All sheets of the frame of a roof with the names of their files.
pub fn papers(p: &Project, f: &RoofFrame) -> Result<Vec<(String, Vec<u8>)>, String> {
    let h = House::new(p, f).ok_or("the house has no roof with a frame")?;
    let w = words();
    let tops: Vec<f64> = h.beams.iter().map(|b| b.top).collect();
    let mut joints: Vec<Drawing> = f
        .details
        .iter()
        .map(|d| Drawing::new(f, d, tops.clone()))
        .collect();
    let on = spread(&mut joints);
    // The notes, the whole of it, two plans and the sections come before the joints.
    let lines = cuts::cuts(&h);
    let before = 4 + lines.len();
    let mut refs = Refs {
        numbers: vec![String::new(); joints.len()],
        sheets: vec![String::new(); joints.len()],
        on_plan: vec![false; joints.len()],
        on_section: vec![None; joints.len()],
    };
    // The joints have their numbers in the order one finds them in.
    let mut last = 0;
    for (n, sheet) in on.iter().enumerate() {
        for (i, _) in &sheet.joints {
            last += 1;
            refs.numbers[*i] = last.to_string();
            refs.sheets[*i] = number(before + n + 1);
        }
    }
    for i in 0..joints.len() {
        let seen = |c: &cuts::Cut| cuts::place(&h, c, i).is_some();
        refs.on_section[i] = lines.iter().position(seen);
        // The foot of a post is on the plan of the plates.
        let foot = h.f.details[i].kind == JointKind::PostFoot;
        refs.on_plan[i] = refs.on_section[i].is_none() && !foot;
    }
    let mut pages = vec![
        whole::page(&h)?,
        plan::plates(&h, &refs)?,
        plan::rafters(&h, &refs)?,
    ];
    pages.extend(cuts::sections(&h, &refs)?);
    debug_assert_eq!(pages[PLATES - 2].name, "plates");
    let mut names = vec![(number(1), w.head("general"))];
    names.extend(
        pages
            .iter()
            .enumerate()
            .map(|(i, p)| (number(i + 2), p.title.clone())),
    );
    let [l, _, _, u] = sheets().margins_mm;
    let top = sheets().formats_mm["A3"][1] - u - 2.0;
    for (n, sheet) in on.iter().enumerate() {
        let k = sheet.scale;
        let mut paper = Paper::new(k)?;
        for (i, [x, y]) in &sheet.joints {
            let at = [(l + 3.0 + x) * k, (top - y - joints[*i].size[1]) * k];
            joints[*i].draw(&mut paper, at, &refs.numbers[*i]);
        }
        let own: Vec<(&str, String)> = sheet
            .joints
            .iter()
            .map(|(i, _)| (refs.numbers[*i].as_str(), joints[*i].name()))
            .collect();
        let (title, told) = match &own[..] {
            [(n, name)] => {
                let title = |name: &str| format!("{} {n}. {name}", w.head("joint"));
                (title(&joints[sheet.joints[0].0].brief()), title(name))
            }
            all => {
                let (from, to) = (all[0].0, all[all.len() - 1].0);
                let dash = if all.len() > 2 { "\u{2013}" } else { ", " };
                let title = format!("{} {from}{dash}{to}", w.head("joints"));
                let each: Vec<String> = all.iter().map(|(_, name)| lowered(name)).collect();
                (title.clone(), format!("{title}: {}", each.join("; ")))
            }
        };
        names.push((number(pages.len() + 2), told));
        pages.push(Page {
            name: format!("joints-{}", n + 1),
            title,
            paper,
            format: "A3",
            corner: [0.0; 2],
            aslant: false,
        });
    }
    let before = pages.len();
    pages.extend(parts::pages(&h)?);
    let told = names.len();
    let decks = terrace::decks(p);
    // Many sheets have no room under the notes: they are told in the other column.
    let mut used = 0.0;
    let (list, on_first) = loop {
        let [on_first, rest] = lists(&h, &refs.numbers, used);
        let more = schedule(&h, rest)?;
        let roofs = terraces(&decks, last, 1 + pages.len() + more.len())?;
        names.truncate(told);
        let own = pages[before..]
            .iter()
            .chain(&more)
            .chain(&roofs)
            .enumerate();
        names.extend(own.map(|(i, p)| (number(before + i + 2), p.title.clone())));
        let list = sheet_list(&names);
        if used > 0.0 || under_notes(&h, &list)? {
            pages.extend(more);
            pages.extend(roofs);
            break (list, on_first);
        }
        used = list.high() + TABLES_APART;
    };
    pages.insert(0, first(&h, &list, used > 0.0, &on_first)?);
    framed(p, pages)
}

/// The sheets of the terraces after so many others, their joints with the numbers after `last`: the
/// plan, then the joints.
fn terraces(decks: &[terrace::Deck], last: usize, before: usize) -> Result<Vec<Page>, String> {
    if decks.is_empty() {
        return Ok(Vec::new());
    }
    let joints = terrace_joint::numbered(decks, last, before + 2);
    let mut out = vec![terrace::plan(decks, &joints)?];
    out.extend(terrace_joint::pages(decks, &joints)?);
    Ok(out)
}

/// The sheets of the terraces on the roofs of a house whose own roof has no frame, with the names
/// of their files; none where there are no terraces with a slab.
pub fn of_terraces(p: &Project) -> Result<Vec<(String, Vec<u8>)>, String> {
    framed(p, terraces(&terrace::decks(p), 0, 0)?)
}

/// The pages with their frames and numbers, as files.
fn framed(p: &Project, pages: Vec<Page>) -> Result<Vec<(String, Vec<u8>)>, String> {
    let w = words();
    let date = date(p);
    let mut out = Vec::new();
    for (i, mut page) in pages.into_iter().enumerate() {
        let scale = page.paper.scale;
        let title = Title {
            house: p.meta.title.to_string(),
            name: page.title,
            number: number(i + 1),
            scale: if scale > 1.0 && !page.aslant {
                format!("1:{}", scale as i64)
            } else {
                String::new()
            },
            date: date.clone(),
            units: w.head("units"),
        };
        page.paper.frame(page.corner, page.format, &title);
        out.push((
            format!("{}_{}.dxf", number(i + 1), page.name),
            page.paper.bytes()?,
        ));
    }
    Ok(out)
}

/// What the sheets of the joints name by its sizes and the lists beside them do not have: a bolt,
/// an angle, a plate. Empty for sheets that are in order.
pub fn unlisted(sheets: &[(String, Vec<u8>)]) -> Vec<String> {
    // `M12\u{d7}170`, `8\u{d7}150\u{d7}270`, `90\u{d7}90\u{d7}65\u{d7}2,5`, whatever stands around them.
    let sizes = |t: &str| -> Vec<String> {
        let own = |c: char| c.is_ascii_digit() || "\u{d7},.M\u{41c}".contains(c);
        let words = t
            .split(|c: char| !own(c))
            .map(|w| w.trim_matches([',', '.']));
        let told = words.filter(|w| {
            let n = w.matches('\u{d7}').count();
            n > 1 || n == 1 && w.starts_with(['M', '\u{41c}'])
        });
        told.map(String::from).collect()
    };
    let (joints, lists): (Vec<_>, Vec<_>) = sheets.iter().partition(|s| s.0.contains("_joints"));
    let of = |dxf: &[u8]| -> Vec<String> {
        let all = crate::legible::texts(dxf);
        all.iter().flat_map(|t| sizes(t)).collect()
    };
    let listed: Vec<String> = lists.iter().flat_map(|s| of(&s.1)).collect();
    let mut out: Vec<String> = Vec::new();
    for (name, dxf) in joints {
        for size in of(dxf) {
            let told = format!("{name}: {size} is on no list");
            if !listed.contains(&size) && !out.contains(&told) {
                out.push(told);
            }
        }
    }
    out
}

/// The day the house was changed the last, as its sheets tell it.
pub(crate) fn date(p: &Project) -> String {
    let ts = p.meta.updated_at.to_string();
    let day = ts.split('T').next().unwrap_or_default();
    let parts: Vec<&str> = day.split('-').collect();
    match parts[..] {
        [y, m, d] => format!("{d}.{m}.{y}"),
        _ => day.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::legible::{faults, shown, texts};
    use sikkatu_model::lang::{with, Lang};
    use sikkatu_model::rafters::{JointKind, PartKind, What};

    /// The sample with the frame of its roof (`tests/rafters/`).
    fn sample(material: &str) -> (Project, RoofFrame) {
        let tests = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests");
        let read = |file: &str| std::fs::read_to_string(tests.join(file)).unwrap();
        let p = sikkatu_model::from_json_str(&read("fixtures/house-a/project.json")).unwrap();
        let f = serde_json::from_str(&read(&format!("rafters/house-a.{material}.json"))).unwrap();
        (p, f)
    }

    /// The two houses with terraces on the roofs of their wings: under snow, with the frame of its
    /// roof, and where there is no winter, without one.
    fn terraced() -> [(Project, Option<RoofFrame>); 2] {
        let tests = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/rafters");
        let read = |file: &str| std::fs::read_to_string(tests.join(file)).unwrap();
        let house = |name: &str| {
            sikkatu_model::from_json_str(&read(&format!("{name}.project.json"))).unwrap()
        };
        let frame = serde_json::from_str(&read("b32-snow.json")).unwrap();
        [(house("b32-snow"), Some(frame)), (house("b33"), None)]
    }

    /// The first of them, its walls and its parapets of concrete with insulation and a facing before
    /// it: their joints are the widest there are.
    fn faced() -> (Project, Option<RoofFrame>) {
        use sikkatu_model::walls::{LayerOf, WallLayer};
        let [(mut p, _), _] = terraced();
        let inside = |t: &sikkatu_model::WallType| {
            let mut all = p.arch.walls.iter();
            all.any(|w| !w.external && w.wall_type == t.id)
        };
        let outer: Vec<bool> = p.lib.wall_types.iter().map(|t| !inside(t)).collect();
        for (t, _) in p.lib.wall_types.iter_mut().zip(outer).filter(|o| o.1) {
            let layer = |of: LayerOf, mm: i64| WallLayer {
                of,
                material: (of != LayerOf::Air).then(|| t.material.clone()),
                thickness_mm: sikkatu_model::Mm(mm),
                stands: of == LayerOf::Facing,
            };
            let all = [
                (LayerOf::Insulation, 100),
                (LayerOf::Air, 40),
                (LayerOf::Facing, 120),
            ];
            t.outside = all.map(|(of, mm)| layer(of, mm)).to_vec();
        }
        (p, None)
    }

    fn papers_of(material: &str) -> Vec<(String, Vec<u8>)> {
        let (p, f) = sample(material);
        papers(&p, &f).unwrap()
    }

    /// The sheets of a house: of the frame of its roof with those of its terraces, or these alone.
    fn all_of((p, f): &(Project, Option<RoofFrame>)) -> Vec<(String, Vec<u8>)> {
        let all = match f {
            Some(f) => papers(p, f),
            None => of_terraces(p),
        };
        all.unwrap()
    }

    /// Those of its terraces.
    fn decks_of(all: &[(String, Vec<u8>)]) -> Vec<&(String, Vec<u8>)> {
        all.iter()
            .filter(|(name, _)| name.contains("_terrace"))
            .collect()
    }

    /// The circle of a joint tells programs which sheet it is on (PR 5.4), and so does the list of
    /// the sheets on the first of them: the text with the name of the sheet has `sheet:<name>` in
    /// its XDATA of `SKT`, that text alone, and there is a sheet with that name.
    #[test]
    fn a_circle_says_which_sheet_it_names() {
        use acadrust::entities::EntityType;
        use acadrust::xdata::XDataValue;
        let (p, f) = sample("steel");
        let all = papers(&p, &f).unwrap();
        let is_sheet = |t: &str| {
            let n = t.strip_prefix("R-").and_then(|n| n.parse::<usize>().ok());
            n.filter(|n| (1..=all.len()).contains(n) && t == number(*n))
        };
        let (mut named, mut listed) = (Vec::new(), Vec::new());
        for (i, (name, dxf)) in all.iter().enumerate() {
            let bytes = std::io::Cursor::new(dxf.clone());
            let reader = acadrust::io::dxf::DxfReader::from_reader(bytes);
            let doc = reader.unwrap().read().unwrap();
            for e in doc.entities() {
                let EntityType::Text(t) = e else { continue };
                let says = t.common.extended_data.get_record("SKT");
                let says = says.map(|r| r.values.clone()).unwrap_or_default();
                // In the title block a sheet has its own name.
                let own = t.value == number(i + 1);
                let Some(n) = is_sheet(&t.value).filter(|_| i == 0 && !says.is_empty() || !own)
                else {
                    assert!(says.is_empty(), "{name}: {} {says:?}", t.value);
                    continue;
                };
                assert_eq!(says, [XDataValue::String(format!("sheet:{}", t.value))]);
                if i == 0 {
                    listed.push(n);
                } else {
                    assert!(all[n - 1].0.contains("_joints"), "{name}: {}", t.value);
                    named.push(n);
                }
            }
        }
        assert!(named.len() >= f.details.len(), "{named:?}");
        assert_eq!(listed, (1..=all.len()).collect::<Vec<_>>());
    }

    /// In every language no text stands on another one or beyond the frame, no word waits for its
    /// number, and every joint is drawn once.
    #[test]
    fn the_sheets_can_be_read_in_every_language() {
        for material in ["steel", "timber"] {
            let (p, f) = sample(material);
            for lang in Lang::ALL {
                let all = with(lang, || papers(&p, &f)).unwrap();
                for (name, dxf) in &all {
                    let what = format!("{material} {} {name}", lang.tag());
                    assert_eq!(faults(dxf), Vec::<String>::new(), "{what}");
                    let open = texts(dxf).into_iter().find(|t| t.contains(['{', '}']));
                    assert_eq!(open, None, "{what}");
                }
                // Each has its scale under its name.
                let own = all.iter().filter(|(name, _)| name.contains("_joints"));
                let scales = own.map(|(_, dxf)| {
                    let all = texts(dxf);
                    all.iter().filter(|t| t.starts_with("1:")).count()
                });
                let count = scales.sum::<usize>();
                assert_eq!(count, f.details.len(), "{material}: {}", lang.tag());
            }
        }
    }

    /// The sheets of terraces: a plan of them and four joints, a parapet, a door, a way of the water
    /// and an overflow, each called for on the plan; in every language no text stands on another.
    #[test]
    fn the_sheets_of_terraces_can_be_read_in_every_language() {
        for house in terraced().into_iter().chain([faced()]) {
            for lang in Lang::ALL {
                let all = with(lang, || all_of(&house));
                let own = decks_of(&all);
                let what = format!("{} {}", house.0.meta.title, lang.tag());
                assert!(own.len() >= 3, "{what}: {}", own.len());
                for (name, dxf) in &own {
                    assert_eq!(faults(dxf), Vec::<String>::new(), "{what} {name}");
                    let open = texts(dxf).into_iter().find(|t| t.contains(['{', '}']));
                    assert_eq!(open, None, "{what} {name}");
                }
                let plan = texts(&own[0].1);
                for (name, _) in &own[1..] {
                    let number = name.split('_').next().unwrap().to_string();
                    assert!(plan.contains(&number), "{what}: {name}");
                }
                let joints = own[1..].iter().flat_map(|(_, dxf)| {
                    let all = texts(dxf);
                    // Each has its scale under its name.
                    let scales = all.iter().filter(|t| t.as_str() == "1:10").count();
                    std::iter::once(scales).collect::<Vec<_>>()
                });
                assert_eq!(joints.sum::<usize>(), 4, "{what}");
                if house.1.is_some() {
                    let first = texts(&all[0].1);
                    for (i, (name, _)) in all.iter().enumerate() {
                        assert!(first.contains(&number(i + 1)), "{what}: {name}");
                    }
                }
            }
        }
    }

    /// The levels on the plan of the terraces by hand: over the slab lie the vapour barrier and the
    /// foam, where there is a winter, the screed and two layers of waterproofing; an overflow begins
    /// 50 mm higher; from the drains the screed rises by 2 %.
    #[test]
    fn the_levels_of_a_terrace_by_hand() {
        for house in terraced() {
            let all = with(Lang::En, || all_of(&house));
            let plan = texts(&decks_of(&all)[0].1);
            let p = &house.0;
            let told = |mm: i64| format!("+{}.{:03}", mm / 1000, mm % 1000);
            for s in p.arch.spaces.iter() {
                let Some(sky) = &s.open_sky else { continue };
                let level = p.levels.iter().find(|l| l.id == s.level).unwrap();
                let slab = p.structure.slabs.iter().find(|q| {
                    let mut own = q.contour.iter().map(|v| (v.0 .0, v.1 .0));
                    q.drop_mm.0 > 0 && own.any(|q| q == (s.contour[0].0 .0, s.contour[0].1 .0))
                });
                let slab = level.elevation_mm.0 - slab.unwrap().drop_mm.0;
                // On foam a screed is thicker than on concrete.
                let cold = sky.insulation_mm.0 > 0;
                let (under, thin) = if cold { (4 + 150, 40) } else { (0, 30) };
                let wet = slab + under + thin + 8;
                let gullies =
                    |q: &&sikkatu_model::Drain| q.kind != sikkatu_model::DrainKind::Overflow;
                let count = sky.drains.iter().filter(gullies).count();
                assert!(
                    plan.iter().filter(|t| **t == told(wet)).count() >= count,
                    "{wet}"
                );
                assert!(plan.contains(&told(wet + 50)), "{plan:?}");
                let far = s.contour.iter().map(|c| {
                    let own = sky.drains.iter().filter(gullies);
                    let way = |d: &sikkatu_model::Drain| {
                        (c.0 .0 - d.at.0 .0).abs().max((c.1 .0 - d.at.1 .0).abs())
                    };
                    own.map(way).min().unwrap()
                });
                let rise = (far.max().unwrap() as f64 * 0.02).round() as i64;
                let screed = format!("{thin}\u{2026}{}", thin + rise);
                assert!(
                    plan.iter().any(|t| t.starts_with(&screed)),
                    "{screed}: {plan:?}"
                );
                // The mark of the highest place is within half a metre of the farthest corner.
                let high = (0..=10).map(|less| told(wet + rise - less));
                assert!(
                    high.into_iter().any(|t| plan.contains(&t)),
                    "{rise}: {plan:?}"
                );
            }
        }
    }

    /// The first sheet lists the others; every member has its mark in the schedule and on a
    /// drawing; a joint is called for on a plan or a section by its number and its sheet.
    #[test]
    fn the_sheets_know_each_other() {
        for material in ["steel", "timber"] {
            let (p, f) = sample(material);
            let all = papers(&p, &f).unwrap();
            assert_eq!(all, papers(&p, &f).unwrap(), "{material}");
            let of = |part: &str| -> Vec<String> {
                let own = all.iter().filter(|(name, _)| name.contains(part));
                own.flat_map(|(_, dxf)| texts(dxf)).collect()
            };
            let first = of("_notes");
            for (i, (name, _)) in all.iter().enumerate() {
                let number = number(i + 1);
                assert!(name.starts_with(&number), "{name}");
                assert!(first.contains(&number), "{material}: {number}");
            }
            let called = [of("_plates"), of("_rafters"), of("_section")].concat();
            let (schedule, joints) = (of("_schedule"), of("_joints"));
            let marked = |t: &String, mark: &str| {
                let words = t.split(|c: char| !c.is_alphanumeric());
                words.into_iter().any(|w| w == mark)
            };
            for part in &f.parts {
                let mut all = called.iter().chain(&joints);
                let drawn = all.any(|t| marked(t, &part.mark));
                assert!(
                    drawn || part.kind == PartKind::Batten,
                    "{material}: {}",
                    part.mark
                );
                assert!(schedule.contains(&part.mark), "{material}: {}", part.mark);
            }
            for (i, (name, dxf)) in all.iter().enumerate() {
                if name.contains("_joints") {
                    assert!(called.contains(&number(i + 1)), "{material}: {name}");
                    assert!(!texts(dxf).is_empty(), "{name}");
                }
            }
        }
    }

    /// The bolts, the angles and the plates a joint names are on the lists, of the same sizes, in
    /// every language.
    #[test]
    fn what_a_joint_names_is_to_be_bought() {
        for material in ["steel", "timber"] {
            let (p, f) = sample(material);
            for lang in Lang::ALL {
                let all = with(lang, || papers(&p, &f)).unwrap();
                let what = format!("{material} {}", lang.tag());
                assert_eq!(unlisted(&all), Vec::<String>::new(), "{what}");
                // Without the lists on the first sheet there is much it misses.
                let missed = unlisted(&all[1..]).len();
                assert!(missed > 3, "{what}: {missed}");
            }
        }
    }

    /// The steel of the joints: as many pieces of each as there are joints of that kind times
    /// what one of them has, and their mass.
    #[test]
    fn the_steel_of_the_joints_is_counted() {
        let (_, f) = sample("steel");
        let all = buy::pieces(&f);
        let eaves = f
            .joints
            .iter()
            .find(|j| j.kind == JointKind::Eaves)
            .unwrap();
        let own = all.iter().filter(|p| p.joint.kind == JointKind::Eaves);
        let base = own.clone().find(|p| p.what == What::Base).unwrap();
        assert_eq!((base.each, base.all), (1, eaves.count));
        let [t, wide, long] = base.size.map(|v| v as f64);
        let kg = t * wide * long * 7850e-9 * f64::from(eaves.count);
        assert!((base.kg() - kg).abs() < 1e-9, "{} {kg}", base.kg());
        // On that stands the one the rafter is welded to.
        assert!(own.clone().any(|p| p.what == What::Gusset));
        // The rows end with the sum of all of them.
        let rows = buy::piece_rows(words(), &f, None);
        assert_eq!(rows.len(), all.len() + 1);
        let sum: f64 = all.iter().map(buy::Piece::kg).sum();
        assert_eq!(rows[all.len()][5], format!("{}", sum.round() as i64));
    }

    /// A high plate is laid of what the yard sells, with no thin strip on top.
    #[test]
    fn a_high_plate_is_laid_of_timbers() {
        let plate = |h_mm: f64| -> Vec<f64> {
            let made = sikkatu_model::rafters::Made {
                n: 1,
                b_mm: 150.0,
                h_mm,
                t_mm: None,
                flange_mm: None,
                tube: false,
                name: None,
            };
            let all = words().stock(PartKind::Plate, &made);
            all.iter().map(|m| m.h_mm).collect()
        };
        assert_eq!(plate(100.0), [100.0]);
        assert_eq!(plate(184.0), [200.0]);
        assert_eq!(plate(212.0), [150.0, 100.0]);
        assert_eq!(plate(400.0), [200.0, 200.0]);
        assert_eq!(plate(412.0), [200.0, 150.0, 100.0]);
        assert_eq!(plate(457.0), [200.0, 200.0, 100.0]);
    }

    /// A dimension is as long as what it measures.
    #[test]
    fn the_dimensions_are_true() {
        let frames = ["steel", "timber"].map(|m| (m, papers_of(m), 60));
        let decks = terraced().map(|h| ("terraces", all_of(&h), 30));
        for (material, all, least) in frames.into_iter().chain(decks) {
            let mut count = 0;
            for (name, dxf) in all {
                let text = String::from_utf8(dxf).unwrap();
                for d in shown(&text).iter().filter(|e| e.kind == "DIMENSION") {
                    let [x, y] = [0, 10].map(|c| d.number(14 + c) - d.number(13 + c));
                    // One along the axis of its row, one from point to point.
                    let long = match d.number(70) as i64 & 7 {
                        0 => {
                            let turn = d.number(50).to_radians();
                            (x * libm::cos(turn) + y * libm::sin(turn)).abs()
                        }
                        _ => (x * x + y * y).sqrt(),
                    };
                    let said = d.number(42);
                    assert!(
                        (long - said).abs() < 0.6,
                        "{material} {name}: {long} {said}"
                    );
                    count += 1;
                }
            }
            assert!(count > least, "{material}: {count}");
        }
    }
}
