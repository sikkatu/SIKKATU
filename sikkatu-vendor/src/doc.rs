// SPDX-License-Identifier: AGPL-3.0-or-later
//! A document of a maker: its pages with the tables on them, and what the whole of it tells of
//! every table: its decimal mark, its cover, the one model it is about.

use std::collections::BTreeMap;

use sikkatu_brief::geology_data::mark_in;
use sikkatu_brief::grids::{self, is_figure, Grid};
use sikkatu_brief::pdf::{self, Page, PdfError};

use crate::charts::{self, Chart};
use crate::kinds::{Curve, KindSpec};
use crate::printed::clean;
use crate::take::{model_of, Place};

/// The pages a cover takes.
const COVER: usize = 3;

/// A document opened for reading.
pub struct Doc {
    /// `d1`, as the values of a pack name it.
    pub id: String,
    pub pages: Vec<Page>,
    /// All of its tables, page after page.
    pub grids: Vec<Grid>,
    pub mark: char,
    /// What its first pages say.
    pub about: String,
    /// The one model it is about, and the page that names it.
    pub model: Option<(String, u32)>,
    /// What its maker calls the thing, for one that has no name of a model.
    pub series: Option<String>,
    /// The charts whose lines the program has read, each with its page.
    pub charts: Vec<(u32, Chart)>,
}

impl Doc {
    pub fn open(id: &str, bytes: &[u8]) -> Result<Doc, PdfError> {
        let doc = pdf::open(bytes)?;
        let pages = (0..doc.page_count())
            .map(|i| doc.marked(i))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Doc::of_pages(id, pages))
    }

    pub fn of_pages(id: &str, pages: Vec<Page>) -> Doc {
        let grids: Vec<Grid> = pages.iter().flat_map(grids::find).collect();
        let mark = mark_in(pages.iter().flat_map(|p| &p.lines)).unwrap_or('.');
        let cover: Vec<String> = pages
            .iter()
            .take(COVER)
            .flat_map(|p| p.lines.clone())
            .collect();
        let model = named(&pages);
        let charts = |p: &Page| {
            charts::find(p)
                .into_iter()
                .map(|c| (p.number, c))
                .collect::<Vec<_>>()
        };
        let charts = pages.iter().flat_map(charts).collect();
        Doc {
            id: id.to_string(),
            grids,
            mark,
            about: cover.join(" "),
            model,
            series: None,
            charts,
            pages,
        }
    }

    /// What a sheet that names nothing is about, and the page that says so.
    pub fn called(&self) -> Option<(&str, u32)> {
        let model = self.model.as_ref().map(|(m, page)| (&m[..], *page));
        model.or_else(|| self.series.as_ref().map(|s| (&s[..], 1)))
    }

    pub fn page(&self, number: u32) -> Option<&Page> {
        self.pages.iter().find(|p| p.number == number)
    }

    /// The table `i` on its page.
    pub fn place(&self, i: usize) -> Place<'_> {
        let grid = &self.grids[i];
        Place {
            doc: &self.id,
            page: self
                .page(grid.page)
                .expect("a table is of a page of its document"),
            grid,
            mark: self.mark,
            about: &self.about,
        }
    }

    /// The pages of which nothing can be read: pictures of a sheet, with no text of their own.
    pub fn pictures(&self) -> Vec<u32> {
        let none = |p: &&Page| p.scan() || p.recognized;
        self.pages.iter().filter(none).map(|p| p.number).collect()
    }

    /// Whether the line `i` of the page is of a table.
    pub fn in_table(&self, page: u32, i: usize) -> bool {
        self.grids
            .iter()
            .any(|g| g.page == page && g.lines.0 <= i && i <= g.lines.1)
    }

    /// The curves of a kind it draws: the name of each, the page and the title.
    pub fn curves<'a>(&self, spec: &'a KindSpec) -> Vec<(&'a str, u32, String)> {
        let of = |curve: &Curve| {
            let is =
                |l: &&String| is_figure(l) && curve.words.found(&clean(l).to_lowercase()).is_some();
            let found = |p: &Page| p.lines.iter().find(is).map(|l| (p.number, clean(l)));
            // The contents name it too, first.
            self.pages.iter().filter_map(found).next_back()
        };
        let all = spec.curves.iter();
        all.filter_map(|(n, c)| of(c).map(|(page, title)| (n, page, title)))
            .collect()
    }
}

/// The one model a document is about: the cover names it, or the line at the head of every page.
fn named(pages: &[Page]) -> Option<(String, u32)> {
    let first = |p: &Page| model_of(&p.lines).map(|m| (m, p.number));
    let cover = pages.iter().take(1).find_map(first);
    cover.or_else(|| {
        let mut heads: BTreeMap<&str, usize> = BTreeMap::new();
        for line in pages.iter().flat_map(|p| p.lines.iter().take(2)) {
            *heads.entry(line).or_default() += 1;
        }
        let often = |n: &usize| pages.len() > 2 && *n * 2 > pages.len();
        let heads: Vec<String> = heads
            .into_iter()
            .filter(|(_, n)| often(n))
            .map(|(l, _)| l.to_string())
            .collect();
        let model = model_of(&heads)?;
        let has = |p: &&Page| p.lines.iter().take(2).any(|l| l.contains(&model));
        let page = pages.iter().find(has).map_or(1, |p| p.number);
        Some((model, page))
    })
}
