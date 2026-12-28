// SPDX-License-Identifier: AGPL-3.0-or-later
//! The two plans of a roof: that of the rafters with their marks, and that of the plates, the
//! posts and all that has to stand in the concrete before it is poured. Both lie in the
//! millimetres of the house.

use sikkatu_model::rafters::{batten_places, Fix, JointKind, Member, Part, PartKind, SetKind, Way};
use sikkatu_model::roof::Slope;
use sikkatu_model::solid::around;

use super::house::{outline, side, House};
use super::table::{fits, Table};
use super::words::words;
use super::{Page, Refs};
use crate::paper::{
    far, plus, raised_steps, sheets, wide, Fill, Ink, Paper, Stand, Taken, BUBBLE_END, P2,
};

/// Beside the edge of the roof on the paper: the rows of sizes with the marks of the axes, and
/// one row alone.
const WIDE: f64 = 39.0;
const NARROW: f64 = 18.0;
/// From the edge to the first row: the lines of the sections begin between them.
const FIRST: f64 = 11.0;

/// The sheet of a plan: its paper with the lower left corner, and what room is left beside the
/// plan for a table.
struct Ground {
    paper: Paper,
    format: &'static str,
    corner: P2,
    /// The upper left corner of the room for a table and how wide and high it is, on paper.
    beside: P2,
    room: P2,
    /// How much farther out the rows of the axes go on the left and below: the numbers of the
    /// narrow bays in the row before them stand there.
    more: P2,
}

/// The least scale the plan fits its sheet at; the places told along its left side and below it.
fn ground(h: &House, left: &[f64], below: &[f64]) -> Result<Ground, String> {
    let [x0, y0, x1, y1] = h.edge;
    let title = sheets().title_mm;
    let of = |format: &'static str, k: f64| -> Option<(P2, P2)> {
        let [w, t] = sheets().formats_mm[format];
        let [l, b, r, u] = sheets().margins_mm;
        let inner = [w - l - r - 4.0, t - b - u - 4.0];
        let need = [
            (x1 - x0) / k + WIDE + raised_steps(left, k) + NARROW,
            (y1 - y0) / k + WIDE + raised_steps(below, k) + NARROW + 8.0,
        ];
        let over = need[0] <= inner[0] && need[1] <= inner[1] - title[1];
        let beside = need[0] <= inner[0] - title[0] && need[1] <= inner[1];
        (over || beside).then_some((need, inner))
    };
    let scales = &sheets().scales;
    let mut found = None;
    for format in ["A3", "A2"] {
        for k in scales.iter().filter(|k| **k >= 50.0 && **k <= 100.0) {
            if found.is_none() {
                found = of(format, *k).map(|(need, inner)| (format, *k, need, inner));
            }
        }
    }
    let (format, k, need, inner) = found
        .or_else(|| of("A2", 200.0).map(|(n, i)| ("A2", 200.0, n, i)))
        .ok_or("no sheet is large enough for the roof")?;
    let paper = Paper::new(k)?;
    let more = [left, below].map(|at| raised_steps(at, k));
    let [l, _, _, u] = sheets().margins_mm;
    let high = sheets().formats_mm[format][1];
    // The upper left corner of the plan with its sizes is that of the frame.
    let corner = [
        x0 - (WIDE + more[0] + l + 2.0) * k,
        y1 + (NARROW + 8.0 + u + 2.0 - high) * k,
    ];
    let beside = [
        corner[0] + (l + 2.0 + need[0] + 4.0) * k,
        corner[1] + (high - u - 3.0) * k,
    ];
    Ok(Ground {
        paper,
        format,
        corner,
        beside,
        room: [inner[0] - need[0] - 6.0, inner[1] - title[1] - 4.0],
        more,
    })
}

/// The concrete, the edge of the roof and the axes with their sizes, on the left and below so
/// much farther out.
fn base(h: &House, p: &mut Paper, more: P2, taken: &mut Taken) {
    let [x0, y0, x1, y1] = h.edge;
    // Beams that meet go on to their outer faces: all of them are one body.
    let beams = h.beams.iter().map(|b| {
        let half = b.wide / 2.0;
        let (lo, hi, a, c) = (b.lo - half, b.hi + half, b.pos - half, b.pos + half);
        if b.along_x {
            [lo, a, hi, c]
        } else {
            [a, lo, c, hi]
        }
    });
    for ring in around(&beams.collect::<Vec<_>>()) {
        p.path(&ring, true, "CONC", Ink::Thin);
    }
    let on = [
        x0 - p.mm(WIDE + more[0] - 4.5),
        y0 - p.mm(WIDE + more[1] - 4.5),
    ];
    for (dir, axes) in h.axes.iter().enumerate() {
        let mut points: Vec<P2> = Vec::new();
        let mut marks: Vec<(P2, &str)> = Vec::new();
        for (v, label) in axes {
            let (from, to) = match dir {
                0 => ([*v, on[1] + p.mm(BUBBLE_END)], [*v, y1 + p.mm(3.0)]),
                _ => ([on[0] + p.mm(BUBBLE_END), *v], [x1 + p.mm(3.0), *v]),
            };
            p.axis(from, to);
            marks.push((if dir == 0 { [*v, on[1]] } else { [on[0], *v] }, label));
            points.push(if dir == 0 { [*v, y0] } else { [x0, *v] });
        }
        p.bubbles(&marks, if dir == 0 { [0.0, -1.0] } else { [-1.0, 0.0] });
        let way = if dir == 0 { [1.0, 0.0] } else { [0.0, 1.0] };
        let row = |n: f64| {
            let out = FIRST + 7.0 * n;
            [x0 - p.mm(out + more[0]), y0 - p.mm(out + more[1])]
        };
        let (one, all) = (row(1.0), row(2.0));
        // Under the line where it has another row over it.
        p.chain_by(&points, way, one, dir == 0, &[]);
        for b in p.numbers(&points, way, one, dir == 0) {
            taken.take([b[0], b[1]], [b[2], b[3]]);
        }
        if let (true, Some(a), Some(b)) = (points.len() > 2, points.first(), points.last()) {
            p.chain(&[*a, *b], way, all);
        }
    }
}

/// The layer a member is on.
fn layer(part: &Part) -> &'static str {
    if part.made.t_mm.is_some() {
        "STEEL"
    } else {
        "TIMBER"
    }
}

fn flat(v: [i64; 3]) -> P2 {
    [v[0] as f64, v[1] as f64]
}

/// The letters of the marks on a plan, millimetres of paper, and how far some of them go under
/// their line.
const MARK: f64 = 2.0;
const LOW: f64 = 0.45;

/// The mark of a member beside its line, `from` millimetres of paper from its lower end or as
/// near to that as there is room for it.
///
/// It stands first on the side that looks to `mid`, away from the corner of the roof.
fn mark(p: &mut Paper, taken: &mut Taken, (m, part): (&Member, &Part), from: f64, mid: P2) {
    let w = Way::of(m);
    let a = [w.a[0], w.a[1]];
    let back = w.along[0] < -1e-9 || w.along[0].abs() < 1e-9 && w.along[1] < 0.0;
    let read = if back { w.along.map(|v| -v) } else { w.along };
    let up = [-read[1], read[0]];
    let long = p.mm(wide(&m.mark) * MARK);
    let half = side(&part.made) / 2.0 + p.mm(0.6);
    let inwards = (mid[0] - a[0]) * up[0] + (mid[1] - a[1]) * up[1] >= -1.0;
    let mut sides = [half, -half - p.mm(MARK)];
    if !inwards {
        sides.reverse();
    }
    let mut places = Vec::new();
    // Nearer to its end where that keeps the mark clear, else a little off its line.
    let steps = (0..12).map(|i| (from + f64::from(i) * 3.0, 0.0));
    let near = [0.2, 0.7].into_iter().filter(|v| *v < from);
    let off = [0.6, 1.2].map(|o| [from, 0.2].map(|s| (s, o))).concat();
    let others = near.map(|s| (s, 0.0)).chain(off);
    for (i, (start, off)) in steps.chain(others).enumerate() {
        let start = p.mm(start);
        if (1..12).contains(&i) && start + long > w.long {
            continue;
        }
        let along = if back { start + long } else { start };
        for side in sides {
            let off = side + side.signum() * p.mm(off) - p.mm(LOW);
            places.push((plus(plus(a, w.along, along), up, off), read));
        }
    }
    // Else right before one of its ends, on its line.
    for start in [-long - p.mm(0.8), w.long + p.mm(0.8)] {
        let along = if back { start + long } else { start };
        let off = -p.mm(MARK / 2.0 + LOW);
        places.push((plus(plus(a, w.along, along), up, off), read));
    }
    // With the room of the letters that go under their line.
    let high = p.mm(MARK + LOW);
    if !taken.is_free(&places, long, high) && aside(p, taken, (&w, &m.mark), long) {
        return;
    }
    if let Some((at, way)) = taken.first(&places, long, high) {
        p.text_along(&m.mark, plus(at, up, LOW * p.scale), MARK, way, Stand::Left);
    }
}

/// The mark of a member that has no room beside it: on a shelf aside, with a line to the member.
fn aside(p: &mut Paper, taken: &mut Taken, (w, name): (&Way, &str), long: f64) -> bool {
    let (long, high) = (long + p.mm(0.8), p.mm(MARK + 1.0));
    let mut places = Vec::new();
    for far in [4.0, 6.0, 9.0, 13.0] {
        for part in [0.5, 0.3, 0.7] {
            let from = plus([w.a[0], w.a[1]], w.along, w.long * part);
            for [x, y] in [[1.0, 1.0], [-1.0, 1.0], [1.0, -1.0], [-1.0, -1.0]] {
                let to = plus(from, [x, y], p.mm(far * core::f64::consts::FRAC_1_SQRT_2));
                let left = if x < 0.0 { to[0] - long } else { to[0] };
                places.push(([left, to[1]], from, to));
            }
        }
    }
    let free = |x: &&(P2, P2, P2)| taken.is_free(&[(x.0, [1.0, 0.0])], long, high);
    let Some(&(at, from, to)) = places.iter().find(free) else {
        return false;
    };
    taken.first(&[(at, [1.0, 0.0])], long, high);
    p.line(from, to, "TEXT", Ink::Thin);
    p.line(at, plus(at, [1.0, 0.0], long), "TEXT", Ink::Thin);
    p.dot(from);
    let on = plus(at, [0.4, 0.6], p.scale);
    p.text(name, on, MARK, Stand::Left, "TEXT");
    true
}

/// Keeps other words off the circle of a joint.
pub fn circled(p: &Paper, taken: &mut Taken, at: P2) {
    let r = p.mm(3.0);
    taken.take(plus(at, [-r, -r], 1.0), plus(at, [r, r], 1.0));
}

/// Where a joint is drawn: its circle, and the shelf where there is room for it; first where
/// `out` points.
pub fn call(p: &mut Paper, taken: &mut Taken, at: P2, out: P2, number: &str, sheet: &str) {
    let high = 2.5;
    let long = p.mm(wide(number).max(wide(sheet)) * high + 1.6);
    let mut places = Vec::new();
    for far in [7.0, 11.0, 16.0, 22.0] {
        for [x, y] in [[1.0, 1.0], [1.0, -1.0], [-1.0, 1.0], [-1.0, -1.0]] {
            let shelf = [
                at[0] + p.mm(far * out[0] * x),
                at[1] + p.mm(far * out[1] * y),
            ];
            let left = if shelf[0] < at[0] {
                shelf[0] - long
            } else {
                shelf[0]
            };
            places.push(([left, shelf[1] - p.mm(3.6)], [1.0, 0.0]));
        }
    }
    let Some((low, _)) = taken.first(&places, long, p.mm(7.4)) else {
        return;
    };
    let y = low[1] + p.mm(3.6);
    let shelf = if low[0] + long <= at[0] {
        [low[0] + long, y]
    } else {
        [low[0], y]
    };
    p.callout(at, shelf, number, sheet);
}

/// Where the rafters stand along each side of the house: below, above, on the left, on the
/// right.
fn rows(h: &House) -> [Vec<f64>; 4] {
    let mut out: [Vec<f64>; 4] = Default::default();
    for (m, part) in h.members() {
        if !matches!(
            part.kind,
            PartKind::Rafter | PartKind::Edge | PartKind::Jack
        ) {
            continue;
        }
        let (a, way) = (flat(m.a), Way::of(m).along);
        let side = match (way[0] > 0.5, way[0] < -0.5, way[1] > 0.5) {
            (true, ..) => 2,
            (_, true, _) => 3,
            (_, _, true) => 0,
            _ => 1,
        };
        out[side].push(if side < 2 { a[0] } else { a[1] });
    }
    let [x0, y0, x1, y1] = h.walls;
    for (side, at) in out.iter_mut().enumerate().filter(|x| !x.1.is_empty()) {
        at.extend(if side < 2 { [x0, x1] } else { [y0, y1] });
    }
    out
}

/// The plan of the rafters.
pub fn rafters(h: &House, refs: &Refs) -> Result<Page, String> {
    let w = words();
    let rows = rows(h);
    let mut g = ground(h, &rows[2], &rows[0])?;
    let more = g.more;
    let p = &mut g.paper;
    let mut taken = Taken::default();
    base(h, p, more, &mut taken);
    let [x0, y0, x1, y1] = h.edge;
    let mid = [(x0 + x1) / 2.0, (y0 + y1) / 2.0];
    let own: Vec<usize> = (0..h.f.details.len())
        .filter(|i| refs.on_plan[*i])
        .collect();
    for i in &own {
        circled(p, &mut taken, flat(h.f.details[*i].at));
    }
    for (m, part) in h.members() {
        if !matches!(part.kind, PartKind::Plate | PartKind::Batten) {
            let ring = outline(m, &part.made);
            for (i, a) in ring.iter().enumerate() {
                taken.line(*a, ring[(i + 1) % ring.len()]);
            }
        }
    }
    slopes(h, p, &mut taken);
    lookouts(h, p, &mut taken);
    // What lies under the rafters first, in dashes.
    let mut hips: Vec<(&Member, &Part)> = Vec::new();
    let mut rafters: Vec<(&Member, &Part)> = Vec::new();
    for (m, part) in h.members() {
        let ring = outline(m, &part.made);
        match part.kind {
            PartKind::Plate | PartKind::Batten => {}
            PartKind::Post => p.fill(&ring, Fill::Solid),
            PartKind::Purlin => p.path(&ring, true, "HIDDEN", Ink::Seen),
            _ => p.path(&ring, true, layer(part), Ink::Seen),
        }
        match part.kind {
            PartKind::Rafter | PartKind::Edge | PartKind::Jack => rafters.push((m, part)),
            PartKind::Hip => hips.push((m, part)),
            PartKind::Purlin | PartKind::Ridge => hips.push((m, part)),
            _ => {}
        }
    }
    // The shortest first: there are not many places beside them.
    rafters.sort_by(|x, y| Way::of(x.0).long.total_cmp(&Way::of(y.0).long));
    for of in rafters {
        mark(p, &mut taken, of, 1.5, mid);
    }
    for (m, part) in hips {
        let from = if part.kind == PartKind::Hip {
            18.0
        } else {
            6.0
        };
        mark(p, &mut taken, (m, part), from, mid);
    }
    braces(h, p, &mut taken);
    let out = FIRST * p.scale;
    for (side, at) in rows.into_iter().enumerate() {
        if at.is_empty() {
            continue;
        }
        let (way, on) = match side {
            0 => ([1.0, 0.0], [0.0, y0 - out]),
            1 => ([1.0, 0.0], [0.0, y1 + out]),
            2 => ([0.0, 1.0], [x0 - out, 0.0]),
            _ => ([0.0, 1.0], [x1 + out, 0.0]),
        };
        let points = at.iter().map(|v| match side {
            0 => [*v, y0],
            1 => [*v, y1],
            2 => [x0, *v],
            _ => [x1, *v],
        });
        let points: Vec<P2> = points.collect();
        // Short ones have their numbers away from the house.
        for b in p.steps(&points, way, on, matches!(side, 0 | 3)) {
            taken.take([b[0], b[1]], [b[2], b[3]]);
        }
    }
    super::cuts::marks(h, p, &mut taken);
    // The joints no section shows.
    for i in own {
        let at = flat(h.f.details[i].at);
        // Outwards from the middle of the house.
        let k = [0, 1].map(|c| if at[c] < mid[c] - 1.0 { -1.0 } else { 1.0 });
        call(p, &mut taken, at, k, &refs.numbers[i], &refs.sheets[i]);
    }
    let table = members(h, &|k| !matches!(k, PartKind::Batten | PartKind::Plate));
    beside(&mut g, vec![table]);
    Ok(Page {
        name: "rafters".into(),
        title: w.head("plan"),
        paper: g.paper,
        format: g.format,
        corner: g.corner,
        aslant: false,
    })
}

/// The slopes of the roof: their edges, and in each an arrow down it with its angle, between two
/// rafters as near to its middle as there is room.
fn slopes(h: &House, p: &mut Paper, taken: &mut Taken) {
    const HIGH: f64 = 3.5;
    for plane in &h.roof.planes {
        let ring: Vec<P2> = plane
            .points
            .iter()
            .map(|q| [q.0 .0 as f64, q.1 .0 as f64])
            .collect();
        p.path(&ring, true, "ROOF", Ink::Thin);
        let Some(s) = Slope::of(plane) else { continue };
        let [gx, gy] = s.rise;
        let long = (gx * gx + gy * gy).sqrt();
        if long < 1e-6 {
            continue;
        }
        let down = [-gx / long, -gy / long];
        let back = down[0] < -1e-9 || down[0].abs() < 1e-9 && down[1] < 0.0;
        let read = if back { down.map(|v| -v) } else { down };
        let up = [-read[1], read[0]];
        let n = ring.len().max(1) as f64;
        let mid = ring
            .iter()
            .fold([0.0; 2], |a, q| [a[0] + q[0] / n, a[1] + q[1] / n]);
        // The room of the arrow with the text over it: from a little under its line.
        let text = format!("{}\u{b0}", sikkatu_model::lang::num(s.degrees()));
        let arrow = 12.0f64.max(wide(&text) * HIGH + 1.0);
        let (long, high, under) = (p.mm(arrow), p.mm(HIGH + 2.3), p.mm(1.0));
        let mut places = Vec::new();
        for i in 0..=24 {
            for side in [1.0, -1.0] {
                for along in [0.0, 1.0, -1.0, 2.0, -2.0] {
                    let at = plus(mid, up, side * f64::from(i) * h.f.spacing_mm as f64 / 8.0);
                    let at = plus(at, read, along * p.mm(7.0) - long / 2.0);
                    let low = plus(at, up, -under);
                    let far = [plus(low, read, long), plus(low, up, high)];
                    let last = plus(far[0], up, high);
                    if [low, far[0], far[1], last].iter().all(|q| holds(&ring, *q)) {
                        places.push((low, read));
                    }
                }
            }
        }
        let Some((low, _)) = taken.first(&places, long, high) else {
            continue;
        };
        let a = plus(low, up, under);
        let b = plus(a, read, long);
        let (tail, head) = if back { (b, a) } else { (a, b) };
        p.arrow(tail, head);
        let at = plus(a, read, (long - p.mm(wide(&text) * HIGH)) / 2.0);
        p.text_along(&text, plus(at, up, p.mm(1.0)), HIGH, read, Stand::Left);
    }
}

/// Whether a point is inside a ring.
fn holds(ring: &[P2], at: P2) -> bool {
    let mut inside = false;
    for (i, a) in ring.iter().enumerate() {
        let b = ring[(i + 1) % ring.len()];
        if (a[1] > at[1]) != (b[1] > at[1]) {
            let x = a[0] + (b[0] - a[0]) * (at[1] - a[1]) / (b[1] - a[1]);
            inside ^= at[0] < x;
        }
    }
    inside
}

/// The straps over the rafters, each with its mark.
fn braces(h: &House, p: &mut Paper, taken: &mut Taken) {
    for b in &h.f.braces {
        let (a, c) = (flat(b.a), flat(b.b));
        p.line(a, c, "STEEL", Ink::Seen);
        let long = far(a, c).max(1.0);
        let way = [(c[0] - a[0]) / long, (c[1] - a[1]) / long];
        // Read from the left, over the line or under it.
        let read = if way[0] < 0.0 { way.map(|v| -v) } else { way };
        let up = [-read[1], read[0]];
        let word = p.mm(wide(&b.mark) * MARK);
        let mut places = Vec::new();
        for k in [0.12, 0.2, 0.28, 0.36, 0.64, 0.72, 0.8] {
            let mid = plus(a, way, long * k);
            for off in [p.mm(0.6), -p.mm(0.6 + MARK)] {
                places.push((plus(plus(mid, read, -word / 2.0), up, off), read));
            }
        }
        if let Some((at, way)) = taken.first(&places, word, p.mm(MARK)) {
            p.text_along(&b.mark, at, MARK, way, Stand::Left);
        }
    }
}

/// The boards that carry the eaves beyond the last rafters, over what they lie on, and their
/// mark once on each side: at a gable from inside over the last rafter to the edge of the roof,
/// at a corner from the second jack rafter to the hip.
fn lookouts(h: &House, p: &mut Paper, taken: &mut Taken) {
    let of = |k: PartKind| h.f.parts.iter().find(|x| x.kind == k);
    let (Some(own), Some(batten)) = (of(PartKind::Lookout), of(PartKind::Batten)) else {
        return;
    };
    let edge = [[h.edge[0], h.edge[2]], [h.edge[1], h.edge[3]]];
    let step = h.f.batten_step_mm as f64;
    let (broad, apart) = (side(&own.made), h.f.spacing_mm as f64);
    // The last rafters: from the lower edge, on each side of the house.
    let mut last: Vec<(&Member, &Part)> = Vec::new();
    let from_edge = |m: &Member| {
        let k = usize::from(Way::of(m).along[0].abs() > 0.5);
        let at = m.a[k] as f64;
        (at - edge[k][0]).min(edge[k][1] - at)
    };
    for (m, part) in h.members() {
        let first = !h.f.members.iter().any(|o| o.b == m.a);
        match part.kind {
            PartKind::Edge => last.push((m, part)),
            PartKind::Jack if first => {
                // Nearer to a corner than any other on that side of the house.
                let w = Way::of(m);
                let k = usize::from(w.along[0].abs() > 0.5);
                let mid = (edge[k][0] + edge[k][1]) / 2.0;
                let nearer = h.members().any(|(o, q)| {
                    let v = Way::of(o);
                    q.kind == PartKind::Jack
                        && far(v.along, w.along) < 0.1
                        && (o.a[k] as f64 > mid) == (m.a[k] as f64 > mid)
                        && o.a[1 - k] == m.a[1 - k]
                        && from_edge(o) < from_edge(m) - 1.0
                });
                if !nearer {
                    last.push((m, part));
                }
            }
            _ => {}
        }
    }
    for (m, part) in last {
        let w = Way::of(m);
        let steep = w.steep();
        let k = usize::from(w.along[0].abs() > 0.5);
        let gable = part.kind == PartKind::Edge;
        // From the edge of the roof inwards.
        let [lo, hi] = edge[k];
        let (from, way) = if w.a[k] - lo < hi - w.a[k] {
            (lo, 1.0)
        } else {
            (hi, -1.0)
        };
        let here = from_edge(m);
        let on = |x: f64, s: f64| {
            let at = w.at(s, 0.0, 0.0);
            let x = from + way * x;
            if k == 0 {
                [x, at[1]]
            } else {
                [at[0], x]
            }
        };
        let rows = batten_places(w.long * steep, step, side(&batten.made));
        // The hip is as far from one edge of the roof as from the other.
        let begins = |s: f64| if gable { 0.0 } else { s };
        let far_in = if gable {
            own.length_mm as f64
        } else {
            here + apart
        };
        let rows: Vec<f64> = rows.into_iter().map(|r| r / steep).collect();
        let rows: Vec<f64> = rows
            .into_iter()
            .filter(|r| gable || here - r > apart + 1.0)
            .collect();
        let wide_on = broad / steep;
        for r in &rows {
            let (a, b) = (*r, r + wide_on);
            let ring = [
                on(begins(a), a),
                on(far_in, a),
                on(far_in, b),
                on(begins(b), b),
            ];
            p.path(&ring, true, "BATTEN", Ink::Thin);
        }
        // The mark between two of them, beyond the last rafter.
        let at = if gable { rows.len().div_ceil(2) } else { 0 };
        let Some(r) = rows.get(at) else { continue };
        let (a, room) = (r + wide_on, (step - broad) / steep);
        let high = p.mm(MARK);
        let long = p.mm(wide(&own.mark) * MARK);
        let free = [begins(a + room), here - side(&part.made) / 2.0];
        if room < 1.1 * high || long > free[1] - free[0] {
            continue;
        }
        let c = plus(on((free[0] + free[1]) / 2.0, a + room / 2.0), [0.0; 2], 0.0);
        let (at, read) = if k == 0 {
            ([c[0] - long / 2.0, c[1] - high / 2.0], [1.0, 0.0])
        } else {
            ([c[0] + high / 2.0, c[1] - long / 2.0], [0.0, 1.0])
        };
        if let Some((at, read)) = taken.first(&[(at, read)], long, high) {
            p.text_along(&own.mark, at, MARK, read, Stand::Left);
        }
    }
}

/// The tables that fit into the room beside a plan, one under another.
fn beside(g: &mut Ground, tables: Vec<Table>) {
    let mut y = 0.0;
    for t in tables {
        let high = t.high();
        if t.wide() <= g.room[0] && y + high <= g.room[1] {
            let at = plus(g.beside, [0.0, -y], g.paper.scale);
            t.draw(&mut g.paper, at);
            y += high + 6.0;
        }
    }
}

/// The marks on a plan with what they are.
fn members(h: &House, own: &dyn Fn(PartKind) -> bool) -> Table {
    let w = words();
    let rows: Vec<Vec<String>> =
        h.f.parts
            .iter()
            .filter(|p| own(p.kind))
            .map(|p| {
                vec![
                    p.mark.clone(),
                    w.part(p.kind, h.f.material),
                    w.made(&p.made),
                    p.length_mm.to_string(),
                    p.count.to_string(),
                ]
            })
            .collect();
    let heads = ["mark", "name", "section", "length", "count"].map(|k| w.column(k));
    let wide = |i: usize, least: f64, most: f64| {
        let cells = rows.iter().map(|r| &r[i]);
        fits(cells, least).min(most)
    };
    // Another program may write the names of the parts with wider letters.
    const LETTERS_MM: f64 = 2.0;
    let sizes = [
        wide(0, 14.0, 20.0),
        wide(1, 24.0, 44.0) + LETTERS_MM,
        wide(2, 24.0, 40.0),
        16.0,
        12.0,
    ];
    let columns: Vec<(String, f64, bool)> = heads
        .into_iter()
        .zip(sizes)
        .enumerate()
        .map(|(i, (h, s))| (h, s, i > 2))
        .collect();
    let mut t = Table::new(w.head("schedule"), &columns);
    t.rows = rows;
    t
}

/// The posts on a beam inside with the axes beside them: along `k`, the beam at `pos` on the
/// other axis.
struct Along {
    k: usize,
    pos: f64,
    on: Vec<f64>,
}

impl Along {
    fn way(&self) -> P2 {
        [[1.0, 0.0], [0.0, 1.0]][self.k]
    }

    fn at(&self, along: f64, off: f64) -> P2 {
        if self.k == 0 {
            [along, self.pos + off]
        } else {
            [self.pos + off, along]
        }
    }

    fn points(&self) -> Vec<P2> {
        self.on.iter().map(|v| self.at(*v, 0.0)).collect()
    }

    /// The room its numbers take where the row stands so far from the beam, and its line.
    fn laid(&self, p: &Paper, off: f64) -> (Vec<[f64; 4]>, [P2; 2]) {
        let numbers = p.numbers(&self.points(), self.way(), self.at(0.0, off), false);
        let ends = [self.on[0], self.on[self.on.len() - 1]];
        (numbers, ends.map(|v| self.at(v, off)))
    }
}

/// Rows of sizes along beams that cross: each beside its beam where its numbers stand clear of
/// the others, and those of its line.
fn along_beams(rows: &[Along], p: &mut Paper, taken: &mut Taken) {
    const PLACES: [f64; 10] = [
        -7.5, 7.5, -13.0, 13.0, -10.0, 10.0, -16.0, 16.0, -20.0, 20.0,
    ];
    let mut at = vec![0; rows.len()];
    // Each in its turn, until none has a better place.
    for _ in 0..4 {
        let was = at.clone();
        for (i, row) in rows.iter().enumerate() {
            let others = rows.iter().zip(&at).enumerate().filter(|(j, _)| *j != i);
            let others = others.map(|(_, (r, n))| r.laid(p, p.mm(PLACES[*n])));
            let others: Vec<(Vec<[f64; 4]>, [P2; 2])> = others.collect();
            let mut all = taken.clone();
            for (boxes, [a, b]) in &others {
                for b in boxes {
                    all.take([b[0], b[1]], [b[2], b[3]]);
                }
                all.line(*a, *b);
            }
            let worse = |n: &usize| {
                let (boxes, [a, b]) = row.laid(p, p.mm(PLACES[*n]));
                let mut line = Taken::default();
                line.line(a, b);
                let theirs: usize = others.iter().map(|(b, _)| line.covered(b)).sum();
                all.covered(&boxes) + theirs
            };
            at[i] = (0..PLACES.len()).min_by_key(worse).unwrap_or(0);
        }
        if at == was {
            break;
        }
    }
    for (row, n) in rows.iter().zip(at) {
        let off = p.mm(PLACES[n]);
        let (boxes, [a, b]) = row.laid(p, off);
        for b in boxes {
            taken.take([b[0], b[1]], [b[2], b[3]]);
        }
        taken.line(a, b);
        p.chain(&row.points(), row.way(), row.at(0.0, off));
    }
}

/// The plan of the plates, the posts, the studs and the plates cast into the concrete.
pub fn plates(h: &House, refs: &Refs) -> Result<Page, String> {
    let w = words();
    // The studs of the plates on the left wall and on that below, but for those of the shoes at
    // their ends.
    let along = |k: usize| {
        const CORNER_MM: f64 = 350.0;
        let (from, to) = (h.walls[k], h.walls[k + 2]);
        let studs = h.f.sets.iter().filter(|s| s.kind == SetKind::Stud);
        let at = studs.map(|s| flat(s.at)).filter(|q| {
            let far = (q[k] - from).min(to - q[k]);
            (q[1 - k] - h.walls[1 - k]).abs() < 90.0 && far > CORNER_MM
        });
        at.map(|q| q[k]).chain([from, to]).collect::<Vec<_>>()
    };
    let mut g = ground(h, &along(1), &along(0))?;
    let more = g.more;
    let p = &mut g.paper;
    let mut taken = Taken::default();
    base(h, p, more, &mut taken);
    let [x0, y0, x1, y1] = h.edge;
    let edge = [[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
    let mid = [(x0 + x1) / 2.0, (y0 + y1) / 2.0];
    p.path(&edge, true, "ROOF", Ink::Thin);
    let own = |k: JointKind| {
        matches!(
            k,
            JointKind::HipFoot | JointKind::PostFoot | JointKind::Eaves
        )
    };
    for d in h.f.details.iter().filter(|d| own(d.kind)) {
        circled(p, &mut taken, flat(d.at));
    }
    /// How far from the middle of the shoe of a post or a hip its studs stand at the most, and
    /// from the axis of a wall those of a rafter.
    const SHOE_MM: f64 = 200.0;
    const ACROSS_MM: f64 = 90.0;
    for s in &h.f.sets {
        let (at, r) = (flat(s.at), p.mm(1.6));
        taken.take(plus(at, [-r, -r], 1.0), plus(at, [r, r], 1.0));
    }
    // The posts on each beam inside, from the axes beside them.
    let posts: Vec<P2> = h
        .members()
        .filter(|(_, q)| q.kind == PartKind::Post)
        .map(|(m, _)| flat(m.a))
        .collect();
    let mut told = vec![false; posts.len()];
    let mut lines: Vec<(usize, f64, Vec<f64>)> = Vec::new();
    for b in &h.beams {
        let k = usize::from(!b.along_x);
        let mut on = Vec::new();
        for (i, q) in posts.iter().enumerate() {
            let here = (q[1 - k] - b.pos).abs() < 1.0 && q[k] >= b.lo - 1.0 && q[k] <= b.hi + 1.0;
            if here && !told[i] {
                told[i] = true;
                on.push(q[k]);
            }
        }
        match lines
            .iter_mut()
            .find(|l| l.0 == k && (l.1 - b.pos).abs() < 1.0)
        {
            Some(l) => l.2.extend(on),
            None => lines.push((k, b.pos, on)),
        }
    }
    let rows = lines.into_iter().filter(|l| !l.2.is_empty());
    let rows = rows.map(|(k, pos, mut on)| {
        on.sort_by(f64::total_cmp);
        let (first, last) = (on[0], on[on.len() - 1]);
        let axes: Vec<f64> = h.axes[k].iter().map(|a| a.0).collect();
        let before = axes.iter().copied().filter(|a| *a < first + 1.0);
        let before = before.fold(f64::MIN, f64::max);
        let after = axes.iter().copied().filter(|a| *a > last - 1.0);
        let after = after.fold(f64::MAX, f64::min);
        on.extend(axes.into_iter().filter(|a| *a >= before && *a <= after));
        on.sort_by(f64::total_cmp);
        Along { k, pos, on }
    });
    let rows: Vec<Along> = rows.collect();
    along_beams(&rows, p, &mut taken);
    let foot = |kind: JointKind, of: Option<PartKind>| {
        let own = h.f.joints.iter();
        let own = own.filter(move |j| j.kind == kind && j.of == of);
        own.flat_map(|j| &j.held).find_map(|f| match f {
            Fix::Shoe {
                long_mm, wide_mm, ..
            }
            | Fix::Embedded {
                long_mm, wide_mm, ..
            } => Some([*long_mm, *wide_mm]),
            _ => None,
        })
    };
    for (m, part) in h.members() {
        match part.kind {
            PartKind::Plate => {
                p.path(&outline(m, &part.made), true, layer(part), Ink::Seen);
                mark(p, &mut taken, (m, part), 14.0, mid);
            }
            PartKind::Post => {
                p.path(&outline(m, &part.made), true, layer(part), Ink::Seen);
                let at = flat(m.a);
                let long = p.mm(wide(&m.mark) * MARK);
                let places = [[1.8, 2.2], [3.4, 0.0], [1.8, 5.2], [5.6, 2.2]].map(|d| {
                    let [a, b] = d.map(|v| p.mm(v));
                    [
                        [a, b],
                        [-a - long, b],
                        [a, -b - p.mm(MARK)],
                        [-a - long, -b - p.mm(MARK)],
                    ]
                });
                let places = places.concat();
                let places: Vec<(P2, P2)> = places
                    .into_iter()
                    .map(|d| (plus(at, d, 1.0), [1.0, 0.0]))
                    .collect();
                if let Some((q, _)) = taken.first(&places, long, p.mm(MARK)) {
                    p.text(&m.mark, q, MARK, Stand::Left, "TEXT");
                }
                // Under a hip it stands askew, on a shoe of its own.
                let askew = m.turn_deg.is_some_and(|t| t % 90 != 0);
                let of = askew.then_some(PartKind::Hip);
                if let Some([long, wide]) = foot(JointKind::PostFoot, of) {
                    let along = h.beams.iter().find(|b| {
                        let (off, on) = if b.along_x {
                            (at[1], at[0])
                        } else {
                            (at[0], at[1])
                        };
                        (off - b.pos).abs() < 1.0 && on >= b.lo - 1.0 && on <= b.hi + 1.0
                    });
                    let x = along.is_none_or(|b| b.along_x);
                    let [a, b] = if x { [long, wide] } else { [wide, long] };
                    p.path(&boxed(at, [a, b], [1.0, 0.0]), true, "STEEL", Ink::Seen);
                }
            }
            _ => {}
        }
    }
    // The shoes of the hips and of steel rafters: the plates about their studs.
    let studs: Vec<P2> =
        h.f.sets
            .iter()
            .filter(|s| s.kind == SetKind::Stud)
            .map(|s| flat(s.at))
            .collect();
    let mut shoes = posts;
    if let Some(size) = foot(JointKind::HipFoot, None) {
        let hips = h
            .members()
            .filter(|(m, q)| q.kind == PartKind::Hip && !h.f.members.iter().any(|o| o.b == m.a));
        for (m, _) in hips {
            let way = Way::of(m).along;
            // Its middle is that of the studs on its line.
            let a = flat(m.a);
            let near = studs.iter().filter(|s| {
                let d = [s[0] - a[0], s[1] - a[1]];
                let (on, off) = (d[0] * way[0] + d[1] * way[1], d[1] * way[0] - d[0] * way[1]);
                on > 0.0 && on < 1_500.0 && off.abs() < size[1] / 2.0
            });
            let near: Vec<&P2> = near.collect();
            let n = near.len() as f64;
            if n > 1.0 {
                let mid = near
                    .iter()
                    .fold([0.0; 2], |c, s| [c[0] + s[0] / n, c[1] + s[1] / n]);
                shoes.push(mid);
                p.path(&boxed(mid, size, way), true, "STEEL", Ink::Seen);
            }
        }
    }
    for s in &h.f.sets {
        let at = flat(s.at);
        match s.kind {
            // Those of a shoe are inside its plate.
            SetKind::Stud if shoes.iter().any(|q| far(*q, at) < SHOE_MM) => p.dot(at),
            SetKind::Stud => {
                p.circle(at, p.mm(0.8), "BOLT", Ink::Seen);
                for d in [[1.0, 0.0], [0.0, 1.0]] {
                    p.line(
                        plus(at, d, -p.mm(1.6)),
                        plus(at, d, p.mm(1.6)),
                        "BOLT",
                        Ink::Thin,
                    );
                }
            }
            SetKind::Plate => {
                let q = h.members().find(|(_, q)| q.kind == PartKind::Hip);
                let way = q.map_or([1.0, 0.0], |(m, _)| Way::of(m).along);
                p.path(&boxed(at, [s.size_mm; 2], way), true, "STEEL", Ink::Seen);
            }
        }
    }
    // Where the studs stand along each wall, from its axes.
    let [wx0, wy0, wx1, wy1] = h.walls;
    let out = FIRST * p.scale;
    for side in 0..4 {
        let (level, k, ends) = match side {
            0 => (wy0, 1, [wx0, wx1]),
            1 => (wy1, 1, [wx0, wx1]),
            2 => (wx0, 0, [wy0, wy1]),
            _ => (wx1, 0, [wy0, wy1]),
        };
        // Two of a steel rafter stand across the wall.
        let own = studs.iter().filter(|s| {
            (s[k] - level).abs() < ACROSS_MM && !shoes.iter().any(|q| far(*q, **s) < SHOE_MM)
        });
        let mut at: Vec<f64> = own.map(|s| s[1 - k]).collect();
        if at.is_empty() {
            continue;
        }
        at.extend(ends);
        let (way, on) = match side {
            0 => ([1.0, 0.0], [0.0, y0 - out]),
            1 => ([1.0, 0.0], [0.0, y1 + out]),
            2 => ([0.0, 1.0], [x0 - out, 0.0]),
            _ => ([0.0, 1.0], [x1 + out, 0.0]),
        };
        let points = at.iter().map(|v| match side {
            0 => [*v, y0],
            1 => [*v, y1],
            2 => [x0, *v],
            _ => [x1, *v],
        });
        let points: Vec<P2> = points.collect();
        for b in p.steps(&points, way, on, matches!(side, 0 | 3)) {
            taken.take([b[0], b[1]], [b[2], b[3]]);
        }
    }
    for (i, d) in h.f.details.iter().enumerate() {
        if own(d.kind) {
            call(
                p,
                &mut taken,
                flat(d.at),
                [1.0, 1.0],
                &refs.numbers[i],
                &refs.sheets[i],
            );
        }
    }
    let marked = members(h, &|k| matches!(k, PartKind::Post | PartKind::Plate));
    let sets = sets(h);
    beside(&mut g, vec![marked, sets]);
    Ok(Page {
        name: "plates".into(),
        title: w.head("plates"),
        paper: g.paper,
        format: g.format,
        corner: g.corner,
        aslant: false,
    })
}

/// A rectangle about its middle, its longer side along `way`.
fn boxed(at: P2, [long, wide]: P2, way: P2) -> [P2; 4] {
    let up = [-way[1], way[0]];
    let on = |x: f64, y: f64| plus(plus(at, way, x * long / 2.0), up, y * wide / 2.0);
    [on(-1.0, -1.0), on(1.0, -1.0), on(1.0, 1.0), on(-1.0, 1.0)]
}

/// All that stands in the concrete before it is poured.
fn sets(h: &House) -> Table {
    let w = words();
    let heads = [
        (w.column("thing"), 78.0, false),
        (w.column("count"), 14.0, true),
    ];
    let mut t = Table::new(w.head("sets"), &heads);
    t.rows = super::buy::sets(h.f);
    t
}
