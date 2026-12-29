// SPDX-License-Identifier: AGPL-3.0-or-later
//! Where a drawing and its tables stand on the paper, and which paper that is.

use crate::form;
use crate::paper::{sheets, P2};
use crate::rafters::free;

/// From the frame to what stands inside it, and between two things there, millimetres of paper.
const EDGE_MM: f64 = 2.0;
const GAP_MM: f64 = 6.0;

/// A paper with its scale and the places on it, the upper left corner of each from that of the frame,
/// downwards.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Laid {
    pub format: &'static str,
    pub scale: f64,
    /// Of the drawing.
    pub at: P2,
    /// Of what stands beside it, in its order.
    pub beside: Vec<P2>,
}

impl Laid {
    /// The point of the house in the lower left corner of the paper, where the upper left corner of
    /// the drawing is `at` in the millimetres of the house.
    pub fn corner(&self, at: P2) -> P2 {
        let [left, _, _, above] = sheets().margins_mm;
        let high = sheets().formats_mm[self.format][1];
        [
            at[0] - (left + self.at[0]) * self.scale,
            at[1] - (high - above - self.at[1]) * self.scale,
        ]
    }

    /// Where such a place on the paper is in the millimetres of the house.
    pub fn on(&self, corner: P2, place: P2) -> P2 {
        let [left, _, _, above] = sheets().margins_mm;
        let high = sheets().formats_mm[self.format][1];
        [
            corner[0] + (left + place[0]) * self.scale,
            corner[1] + (high - above - place[1]) * self.scale,
        ]
    }
}

/// The room inside the frame of a paper, millimetres.
fn inside(format: &str) -> P2 {
    let [w, h] = sheets().formats_mm[format];
    let [l, b, r, t] = sheets().margins_mm;
    [w - l - r, h - b - t]
}

/// The first of the papers and scales a view of this kind is tried on that has room for a drawing,
/// `size` of it at a scale, and for all that stands `beside` it. The drawing stands in the middle of
/// what the others leave.
pub(super) fn laid(kind: &str, size: &dyn Fn(f64) -> P2, beside: &[P2]) -> Option<Laid> {
    let all = form::tries(kind).into_iter();
    all.filter_map(|(format, scale)| on(format, scale, size(scale), beside))
        .next()
}

/// The same, and after it the smallest larger papers that have room for a larger drawing, the next
/// scale first: for a drawing whose words have no room on the first one.
pub(super) fn larger(kind: &str, size: &dyn Fn(f64) -> P2, beside: &[P2]) -> Vec<Laid> {
    /// So many of them.
    const MORE: usize = 2;
    let Some(first) = laid(kind, size, beside) else {
        return Vec::new();
    };
    let area = |[w, h]: &P2| w * h;
    let mut papers: Vec<(&'static String, f64)> = form::papers()
        .iter()
        .map(|(name, size)| (name, area(size)))
        .collect();
    papers.sort_by(|a, b| a.1.total_cmp(&b.1));
    let own = area(&sheets().formats_mm[first.format]);
    let mut scales: Vec<f64> = form::tries(kind).into_iter().map(|t| t.1).collect();
    scales.retain(|k| *k < first.scale);
    scales.sort_by(|a, b| b.total_cmp(a));
    scales.dedup();
    let next = scales.into_iter().filter_map(|k| {
        let mut all = papers.iter().filter(|p| p.1 > own * 1.01);
        all.find_map(|(name, _)| on(name, k, size(k), beside))
    });
    let next: Vec<Laid> = next.take(MORE).collect();
    std::iter::once(first).chain(next).collect()
}

fn on(format: &'static str, scale: f64, size: P2, beside: &[P2]) -> Option<Laid> {
    let [wide, high] = inside(format);
    let title = sheets().title_mm;
    // Inside the frame with a little air, and off the title block.
    let clear = |lo: P2, hi: P2| {
        let inside = lo[0] >= EDGE_MM && lo[1] >= EDGE_MM;
        let inside = inside && hi[0] <= wide - EDGE_MM && hi[1] <= high - EDGE_MM;
        let off = hi[0] <= wide - title[0] - EDGE_MM || hi[1] <= high - title[1] - EDGE_MM;
        inside && off
    };
    let first = [EDGE_MM; 2];
    let mut boxes = vec![[first[0], first[1], first[0] + size[0], first[1] + size[1]]];
    if !clear(first, [boxes[0][2], boxes[0][3]]) {
        return None;
    }
    // The tables stand one under another in a column on the right, in a second one beside it where
    // the first is full, and anywhere where there is no room for that.
    let mut columns = vec![wide - EDGE_MM];
    let mut places = Vec::new();
    for s in beside {
        let find = |right: &f64| {
            let ends = boxes.iter().map(|b| b[3] + GAP_MM);
            let mut from: Vec<f64> = std::iter::once(EDGE_MM).chain(ends).collect();
            from.sort_by(f64::total_cmp);
            let own = |y: f64| [right - s[0], y, *right, y + s[1]];
            let apart = |b: &[f64; 4], a: &[f64; 4]| {
                b[2] + GAP_MM <= a[0] + 1e-6
                    || a[2] + GAP_MM <= b[0] + 1e-6
                    || b[3] + GAP_MM <= a[1] + 1e-6
                    || a[3] + GAP_MM <= b[1] + 1e-6
            };
            from.into_iter()
                .map(own)
                .find(|b| clear([b[0], b[1]], [b[2], b[3]]) && boxes.iter().all(|a| apart(b, a)))
        };
        let next = boxes[1..].iter().map(|b| b[0]).fold(wide, f64::min) - GAP_MM;
        let own = columns.iter().find_map(&find).or_else(|| find(&next));
        let own = match own {
            Some(b) => b,
            None => {
                let on = |c: P2| c.map(|v| v + EDGE_MM);
                let taken: Vec<_> = boxes.iter().map(|b| b.map(|v| v - EDGE_MM)).collect();
                let ok = |lo: P2, hi: P2| clear(on(lo), on(hi)).then_some(());
                let (x, y) = free(&taken, *s, [GAP_MM; 2], ok)?;
                let [x, y] = on([x, y]);
                [x, y, x + s[0], y + s[1]]
            }
        };
        if !columns.contains(&own[2]) {
            columns.push(own[2]);
        }
        boxes.push(own);
        places.push([own[0], own[1]]);
    }
    // The drawing goes to the middle of the room that is left to it, first across, then down.
    let mut own = boxes[0];
    for k in [0, 1] {
        let far = [wide, high][k] - EDGE_MM;
        let mut to = far;
        for b in &boxes[1..] {
            let beside = b[1 - k] < own[3 - k] + GAP_MM && own[1 - k] < b[3 - k] + GAP_MM;
            if beside && b[k] >= own[k + 2] {
                to = to.min(b[k] - GAP_MM);
            }
        }
        let corner = [wide - title[0] - EDGE_MM, high - title[1] - EDGE_MM];
        if own[3 - k] > corner[1 - k] {
            to = to.min(corner[k]);
        }
        let shift = ((to - own[k + 2]) / 2.0).max(0.0);
        own[k] += shift;
        own[k + 2] += shift;
    }
    Some(Laid {
        format,
        scale,
        at: [own[0], own[1]],
        beside: places,
    })
}

/// A sheet of several drawings of one scale, and of what stands beside them: the box of each,
/// millimetres of paper from the upper left corner of the frame, downwards.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Spread {
    pub format: &'static str,
    pub scale: f64,
    /// Which drawings stand on it, in the order of their boxes; other things have the boxes after
    /// these.
    pub on: Vec<usize>,
    boxes: Vec<[f64; 4]>,
}

/// How much a sheet more is worth against a smaller scale: at 1:50 nothing is lost, at 1:100 not as
/// much as one sheet costs where one looks at the whole, more than that where it is about its
/// parts (`fine`).
fn loss(scale: f64, fine: bool) -> f64 {
    (if fine { 2.5 } else { 0.75 }) * (scale / 50.0 - 1.0)
}

/// The place of something on a sheet: the number of the sheet, and of the box there.
pub(super) type Spot = (usize, usize);

/// The sheets some drawings stand on, and the places of what stands beside them.
type Pages = (Vec<Spread>, Vec<Spot>);

/// Drawings on as few sheets as they need, at the scale that is worth the sheets it takes. All of
/// them have one, `sizes` tells how large they are on paper at a scale, with all that stands about
/// them. What is in `more` finds room beside them on one of the sheets.
pub(super) fn pages(sizes: &dyn Fn(f64) -> Vec<P2>, more: &[P2], fine: bool) -> Option<Pages> {
    let mut best: Option<(f64, Pages)> = None;
    let mut last = "";
    for (format, scale) in form::tries("plan") {
        // Larger paper only where nothing has room on the smaller one.
        if format != last && best.is_some() {
            break;
        }
        last = format;
        let Some(mut all) = spread(format, scale, &sizes(scale)) else {
            continue;
        };
        let one = |size: &P2| {
            let mut own = all.iter_mut().enumerate();
            own.find_map(|(n, s)| Some((n, s.put(*size)?)))
        };
        let Some(spots) = more.iter().map(one).collect::<Option<Vec<Spot>>>() else {
            continue;
        };
        let cost = all.len() as f64 + loss(scale, fine);
        if best.as_ref().is_none_or(|(c, _)| cost < *c - 1e-9) {
            best = Some((cost, (all, spots)));
        }
    }
    best.map(|b| b.1)
}

fn spread(format: &'static str, scale: f64, sizes: &[P2]) -> Option<Vec<Spread>> {
    let mut left: Vec<usize> = (0..sizes.len()).collect();
    let mut out: Vec<Spread> = Vec::new();
    while !left.is_empty() {
        let mut one = Spread {
            format,
            scale,
            on: Vec::new(),
            boxes: Vec::new(),
        };
        left.retain(|i| {
            let has_room = one.put(sizes[*i]).is_some();
            if has_room {
                one.on.push(*i);
            }
            !has_room
        });
        if one.on.is_empty() {
            return None;
        }
        out.push(one);
    }
    // As many on each sheet as on the others.
    let most = sizes.len().div_ceil(out.len());
    if out.iter().any(|s| s.on.len() > most) {
        let even = sizes.chunks(most).enumerate().map(|(n, own)| {
            let mut all = spread(format, scale, own)?;
            let mut one = all.pop().filter(|_| all.is_empty())?;
            one.on.iter_mut().for_each(|i| *i += n * most);
            Some(one)
        });
        if let Some(even) = even.collect::<Option<Vec<Spread>>>() {
            return Some(even);
        }
    }
    Some(out)
}

impl Spread {
    /// Finds room for one thing more on the sheet, as high as it can stand.
    pub fn put(&mut self, size: P2) -> Option<usize> {
        let [wide, high] = inside(self.format);
        let title = sheets().title_mm;
        let ok = |lo: P2, hi: P2| {
            let hi = hi.map(|v| v + EDGE_MM);
            let inside = lo[0] >= 0.0 && lo[1] >= 0.0;
            let inside = inside && hi[0] <= wide - EDGE_MM && hi[1] <= high - EDGE_MM;
            let off = hi[0] <= wide - title[0] - EDGE_MM || hi[1] <= high - title[1] - EDGE_MM;
            (inside && off).then_some(())
        };
        let taken: Vec<[f64; 4]> = self.boxes.iter().map(|b| b.map(|v| v - EDGE_MM)).collect();
        let (x, y) = free(&taken, size, [GAP_MM; 2], ok)?;
        let at = [x + EDGE_MM, y + EDGE_MM];
        self.boxes
            .push([at[0], at[1], at[0] + size[0], at[1] + size[1]]);
        Some(self.boxes.len() - 1)
    }

    /// All of it as far in the middle of the sheet as the title block lets it.
    pub fn centre(&mut self) {
        let [wide, high] = inside(self.format);
        let title = sheets().title_mm;
        let far = |c: usize| self.boxes.iter().map(|b| b[c]).fold(0.0, f64::max);
        let over = high - title[1] - EDGE_MM;
        // To the right first: what is beside the title block stays beside it.
        let beside = self.boxes.iter().filter(|b| b[3] > over);
        let beside = beside
            .map(|b| wide - title[0] - EDGE_MM - b[2])
            .fold(f64::MAX, f64::min);
        let x = ((wide - EDGE_MM - far(2)) / 2.0).min(beside).max(0.0);
        let down = self.boxes.iter().map(|b| {
            let above = b[2] + x > wide - title[0] - EDGE_MM && b[3] <= over;
            (if above { over } else { high - EDGE_MM }) - b[3]
        });
        let down = down.fold(f64::MAX, f64::min);
        let low = if far(3) > over { high - EDGE_MM } else { over };
        let y = ((low - far(3)) / 2.0).min(down).max(0.0);
        for b in &mut self.boxes {
            *b = [b[0] + x, b[1] + y, b[2] + x, b[3] + y];
        }
    }

    /// The lower left corner of a box in the millimetres of the house, from that of the paper, and
    /// its upper left one.
    pub fn corner(&self, i: usize) -> [P2; 2] {
        let [l, _, _, t] = sheets().margins_mm;
        let paper = sheets().formats_mm[self.format][1];
        let [x, y0, _, y1] = self.boxes[i];
        [y1, y0].map(|y| [(l + x) * self.scale, (paper - t - y) * self.scale])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A house of 12 by 9 m with rows of sizes 40 mm wide beside it stands on an A3 at 1:75 with a
    /// table 80 mm wide on its right; a larger one goes to 1:100.
    #[test]
    fn the_first_paper_with_room_is_taken() {
        let size = |a: P2| move |k: f64| [a[0] / k + 55.0, a[1] / k + 55.0];
        let table = [[80.0, 90.0], [80.0, 60.0]];
        let small = laid("plan", &size([12000.0, 9000.0]), &table).unwrap();
        assert_eq!((small.format, small.scale), ("A3", 75.0));
        // One table under the other at the right side of the frame.
        assert_eq!(small.beside, [[313.0, 2.0], [313.0, 98.0]]);
        // The drawing is 215 wide: in the middle of the room up to them.
        assert!(
            (small.at[0] - (2.0 + 307.0 - 215.0) / 2.0).abs() < 1e-9,
            "{small:?}"
        );
        let large = laid("plan", &size([18000.0, 16000.0]), &table).unwrap();
        assert_eq!((large.format, large.scale), ("A3", 100.0));
        assert!(laid("plan", &size([900000.0, 900000.0]), &[]).is_none());
        // The corner of the paper: the frame begins 20 mm from its edge.
        let c = small.corner([0.0, 0.0]);
        assert_eq!(small.on(c, small.at), [0.0, 0.0]);
        assert_eq!(c[0], -(20.0 + small.at[0]) * 75.0);
    }

    /// Four sides of a small house stand on one sheet at 1:75; those of a larger one on two, two on
    /// each of them, at 1:100.
    #[test]
    fn the_sides_share_sheets() {
        let of = |w: f64, h: f64| {
            let size = |k: f64| vec![[w / k + 32.0, h / k + 37.0]; 4];
            pages(&size, &[], false).unwrap().0
        };
        let small = of(11000.0, 5000.0);
        assert_eq!(
            (small.len(), small[0].scale, small[0].on.len()),
            (1, 75.0, 4)
        );
        let mut large = of(13000.0, 9500.0);
        assert_eq!(
            (large.len(), large[0].scale, &large[1].on[..]),
            (2, 100.0, &[2, 3][..])
        );
        // There is room for a table under them, and nothing covers another thing.
        let one = &mut large[0];
        assert_eq!(one.put([100.0, 60.0]), Some(2));
        one.centre();
        for (i, a) in one.boxes.iter().enumerate() {
            for b in &one.boxes[i + 1..] {
                let apart = a[2] <= b[0] || b[2] <= a[0] || a[3] <= b[1] || b[3] <= a[1];
                assert!(apart, "{a:?} {b:?}");
            }
        }
        let [low, up] = one.corner(2);
        assert!((up[1] - low[1] - 6000.0).abs() < 1e-6 && low[0] == up[0]);
    }

    /// Two drawings with a list one has to read by them, which stands beside one of them; at a
    /// larger scale they have a sheet each.
    #[test]
    fn a_list_finds_room_beside_the_drawings() {
        let size = |k: f64| vec![[10_000.0 / k + 60.0, 9_000.0 / k + 40.0]; 2];
        let (all, at) = pages(&size, &[[84.0, 90.0]], true).unwrap();
        assert_eq!((all.len(), all[0].scale, &at[..]), (2, 50.0, &[(0, 1)][..]));
        let (all, _) = pages(&size, &[[84.0, 90.0]], false).unwrap();
        assert_eq!((all.len(), all[0].scale), (1, 100.0));
        // A list no paper has room for.
        assert!(pages(&size, &[[1300.0, 90.0]], true).is_none());
    }

    /// In the middle of the sheet nothing comes to the title block.
    #[test]
    fn the_middle_is_off_the_title_block() {
        let [wide, high] = inside("A3");
        let title = sheets().title_mm;
        let mut s = Spread {
            format: "A3",
            scale: 50.0,
            on: Vec::new(),
            boxes: Vec::new(),
        };
        // One deep on the left, one on the right that ends just over the title block.
        s.put([150.0, high - 10.0]).unwrap();
        s.put([200.0, high - title[1] - 8.0]).unwrap();
        s.centre();
        for b in &s.boxes {
            assert!(b[2] <= wide - title[0] || b[3] <= high - title[1], "{b:?}");
            assert!(b[2] <= wide && b[3] <= high);
        }
    }
}
