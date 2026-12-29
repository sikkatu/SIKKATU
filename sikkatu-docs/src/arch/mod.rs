// SPDX-License-Identifier: AGPL-3.0-or-later
//! The drawings of a house (PR 6.4): the plan of every storey, the four sides, what one builds and
//! gets a permit by. A sheet is a DXF of its own in millimetres of the house ([`crate::paper`]); its
//! number begins with `A`, the letter of the architecture in a set of sheets.
//!
//! Nothing on them is put down by hand: the sizes, the marks and the names find their places by
//! themselves, off each other and off the lines, and the paper and its scale are the first of
//! `data/gost-r-21.101-2026.json` that have room for all of it.
//!
//! A line that shows an element of the model says which one: `guid:<GlobalId>` in its XDATA. This
//! crate does not know the names of the file of the model, so whoever asks for the sheets gives them.

use std::collections::BTreeMap;

use serde::Deserialize;
use sikkatu_model::lang::{object, ByLang, TextFile};
use sikkatu_model::{Level, Project};

use crate::paper::{Paper, Title, P2};
use crate::sheet::fill;

mod axes;
mod blocks;
mod cut;
mod face;
mod fills;
mod inside;
mod lay;
mod layers;
mod levels;
mod lists;
mod makes;
mod marks;
mod plan;
mod planes;
mod plot;
mod roof;
mod rows;
mod setout;
mod sides;
mod soft;
mod solids;
mod storey;

pub use marks::opening_marks;
pub use setout::points;
pub use solids::leaves;

/// How an element of the model is called in the file of the model, by its `id`.
pub type Name<'a> = &'a dyn Fn(&str) -> String;

/// The words of the sheets in the current language: `data/texts_*.json`, object `arch`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Words {
    /// What a sheet and a drawing on it are called.
    titles: BTreeMap<String, String>,
    /// The beginnings of the marks.
    marks: BTreeMap<String, String>,
    heads: BTreeMap<String, String>,
    columns: BTreeMap<String, String>,
    /// What stands on a drawing.
    told: BTreeMap<String, String>,
    /// What the floors and the roofs are made of.
    layers: BTreeMap<String, String>,
    notes: BTreeMap<String, String>,
}

pub fn words() -> &'static Words {
    static W: ByLang<Words> = ByLang::new();
    object(TextFile::Texts, "arch", &W)
}

fn of(map: &BTreeMap<String, String>, k: &str) -> String {
    map.get(k).cloned().unwrap_or_else(|| k.to_string())
}

impl Words {
    fn title(&self, k: &str, vars: &[(&str, String)]) -> String {
        fill(&of(&self.titles, k), vars)
    }

    fn mark(&self, k: &str) -> String {
        of(&self.marks, k)
    }

    fn head(&self, k: &str) -> String {
        of(&self.heads, k)
    }

    fn column(&self, k: &str) -> String {
        of(&self.columns, k)
    }

    fn told(&self, k: &str, vars: &[(&str, String)]) -> String {
        fill(&of(&self.told, k), vars)
    }

    fn layer(&self, k: &str) -> String {
        of(&self.layers, k)
    }

    fn note(&self, k: &str, vars: &[(&str, String)]) -> String {
        fill(&of(&self.notes, k), vars)
    }
}

/// The sheet of the roof, the first of the sides of the house, of its sections, of its doors and
/// windows, of what it is set out by: those of each kind begin at a ten, so that one more plan moves no other sheet.
const ROOF: usize = 10;
const SIDES: usize = 20;
const CUTS: usize = 30;
const FILLS: usize = 40;
const SETOUT: usize = 50;

/// A sheet before it has its frame.
struct Page {
    /// `A-01`.
    number: String,
    /// The end of the name of its file, `plan-lvl-1`.
    name: String,
    title: String,
    paper: Paper,
    format: &'static str,
    /// The lower left corner of its paper in the millimetres it is drawn in.
    corner: P2,
}

/// The storeys from the lowest.
fn storeys(p: &Project) -> Vec<&Level> {
    let mut all: Vec<&Level> = p.levels.iter().collect();
    all.sort_by_key(|l| l.elevation_mm.0);
    all
}

/// All drawings of the architecture of a house with the names of their files; none before it has
/// walls. `name`: how an element is called in the file of the model.
pub fn papers(p: &Project, name: Name) -> Result<Vec<(String, Vec<u8>)>, String> {
    let mut pages = Vec::new();
    if p.arch.walls.is_empty() {
        return Ok(Vec::new());
    }
    let (sections, cuts) = cut::sheets(p, CUTS, name)?;
    for (n, level) in storeys(p).into_iter().enumerate() {
        pages.push(plan::page(p, level, n + 1, &cuts, name)?);
    }
    pages.extend(roof::page(p, ROOF, name)?);
    pages.extend(face::sheets(p, SIDES, name)?);
    pages.extend(sections);
    pages.extend(fills::sheets(p, FILLS, name)?);
    let plot = plot::page(p, SETOUT)?;
    let next = SETOUT + usize::from(plot.is_some());
    let axes = axes::page(p, next, plot.as_ref().map(|q| q.number.as_str()), name)?;
    pages.extend(plot.into_iter().chain(axes));
    let date = crate::rafters::date(p);
    let units = crate::rafters::words().head("units");
    let one = |mut page: Page| {
        let title = Title {
            house: p.meta.title.to_string(),
            name: page.title,
            number: page.number.clone(),
            scale: format!("1:{}", page.paper.scale as i64),
            date: date.clone(),
            units: units.clone(),
        };
        page.paper.frame(page.corner, page.format, &title);
        let file = format!("{}_{}.dxf", page.number, page.name);
        Ok((file, page.paper.bytes()?))
    };
    pages.into_iter().map(one).collect()
}
