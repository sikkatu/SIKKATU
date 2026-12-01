// SPDX-License-Identifier: AGPL-3.0-or-later
// Probe S-GEOM (PR 0.2): i_overlay 9.2 on integer millimetres.
use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::core::point_location::IntPointContainment;
use i_overlay::core::single::SingleIntOverlay;
use i_overlay::i_float::int::angle::Angle;
use i_overlay::i_float::int::point::IntPoint;
use i_overlay::mesh::int::outline::offset::IntOutlineOffset;
use i_overlay::mesh::int::style::{IntLineJoin, IntOutlineStyle};
use serde::Deserialize;
use serde_json::{json, Value};

type Pt = IntPoint<i64>;

#[derive(Deserialize)]
pub struct Case {
    pub id: String,
    pub op: String,
    pub poly: Vec<[i64; 2]>,
    #[serde(default)]
    pub other: Option<Vec<[i64; 2]>>,
    #[serde(default)]
    pub offset_mm: Option<i64>,
    #[serde(default)]
    pub edge_offsets_mm: Option<Vec<i64>>,
    #[serde(default)]
    pub pt: Option<[i64; 2]>,
    /// Hand-computed expected answer (fields compared against `result`;
    /// `note` and `tol_mm2` are auxiliary).
    pub expected: Value,
}

fn to_pts(poly: &[[i64; 2]]) -> Vec<Pt> {
    poly.iter().map(|[x, y]| Pt::new(*x, *y)).collect()
}

fn signed_area2(poly: &[[i64; 2]]) -> i64 {
    let n = poly.len();
    let mut s = 0i64;
    for i in 0..n {
        let a = poly[i];
        let b = poly[(i + 1) % n];
        s += a[0] * b[1] - b[0] * a[1];
    }
    s / 2
}

fn is_closed(poly: &[[i64; 2]]) -> bool {
    // explicitly closed input list: first point equals last point
    if poly.len() >= 2 {
        return poly[0] == poly[poly.len() - 1];
    }
    false
}

/// Orientation sign of a point triple: 1, 0 or -1 (computed in `i128`, no overflow).
fn orient(a: &[i64; 2], b: &[i64; 2], c: &[i64; 2]) -> i32 {
    let v = (b[0] - a[0]) as i128 * (c[1] - a[1]) as i128
        - (b[1] - a[1]) as i128 * (c[0] - a[0]) as i128;
    v.signum() as i32
}

/// Point `p` lying on the line through `ab` is inside segment `ab` (endpoints included).
fn within(a: &[i64; 2], b: &[i64; 2], p: &[i64; 2]) -> bool {
    p[0] >= a[0].min(b[0])
        && p[0] <= a[0].max(b[0])
        && p[1] >= a[1].min(b[1])
        && p[1] <= a[1].max(b[1])
}

/// Segments `ab` and `cd` share at least one point (touching and overlap count).
fn segments_touch(a: &[i64; 2], b: &[i64; 2], c: &[i64; 2], d: &[i64; 2]) -> bool {
    let (o1, o2, o3, o4) = (
        orient(a, b, c),
        orient(a, b, d),
        orient(c, d, a),
        orient(c, d, b),
    );
    if o1 != o2 && o3 != o4 {
        return true;
    }
    (o1 == 0 && within(a, b, c))
        || (o2 == 0 && within(a, b, d))
        || (o3 == 0 && within(c, d, a))
        || (o4 == 0 && within(c, d, b))
}

/// The contour crosses itself: an intersection, a vertex touching a side, or an
/// overlap of collinear sides. Adjacent sides share a vertex; they "cross" only
/// when they run from it in the same direction along one line (overlap).
fn self_intersects(poly: &[[i64; 2]]) -> bool {
    let n = poly.len();
    if n < 4 {
        return false;
    }
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        for j in (i + 1)..n {
            let (c, d) = (poly[j], poly[(j + 1) % n]);
            if j == i + 1 || (i == 0 && j == n - 1) {
                // shared vertex: `b == c` (j = i + 1) or `a == d` (wrap-around pair)
                let (shared, p, q) = if j == i + 1 { (b, a, d) } else { (a, b, c) };
                let (v1, v2) = (
                    (p[0] - shared[0], p[1] - shared[1]),
                    (q[0] - shared[0], q[1] - shared[1]),
                );
                let cross = v1.0 as i128 * v2.1 as i128 - v1.1 as i128 * v2.0 as i128;
                let dot = v1.0 as i128 * v2.0 as i128 + v1.1 as i128 * v2.1 as i128;
                if cross == 0 && dot > 0 {
                    return true;
                }
            } else if segments_touch(&a, &b, &c, &d) {
                return true;
            }
        }
    }
    false
}

fn isqrt(n: i128) -> i128 {
    let mut x = (n as f64).sqrt() as i128;
    while x * x > n {
        x -= 1;
    }
    while (x + 1) * (x + 1) <= n {
        x += 1;
    }
    x
}

/// Division with rounding to the nearest integer (halves away from zero).
fn div_round(a: i128, b: i128) -> i128 {
    let half = b / 2;
    if a >= 0 {
        (a + half) / b
    } else {
        -((-a + half) / b)
    }
}

/// Plot minus the strips along every side: side i has width offs[i] (mm, along
/// the inward normal). The contour must go counter-clockwise.
fn buildable_edges(poly: &[[i64; 2]], offs: &[i64]) -> Vec<Vec<Vec<Pt>>> {
    assert_eq!(poly.len(), offs.len(), "one offset per side");
    let n = poly.len();
    let mut bands: Vec<Vec<Pt>> = Vec::new();
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        let d = offs[i] as i128;
        if d == 0 {
            continue;
        }
        let (dx, dy) = ((b[0] - a[0]) as i128, (b[1] - a[1]) as i128);
        let len = isqrt(dx * dx + dy * dy);
        // inward normal for a counter-clockwise contour: (-dy, dx) / len
        let (ox, oy) = (
            div_round(-dy * d, len) as i64,
            div_round(dx * d, len) as i64,
        );
        bands.push(to_pts(&[
            a,
            b,
            [b[0] + ox, b[1] + oy],
            [a[0] + ox, a[1] + oy],
        ]));
    }
    // Strips run counter-clockwise only when the contour does; the (a, b, b+n, a+n)
    // walk order stays counter-clockwise when the inward normal is on the left
    let site = to_pts(poly);
    let mut cut: Vec<Vec<Pt>> = Vec::new();
    for band in bands {
        cut.push(band);
    }
    site.overlay(&cut, OverlayRule::Difference, FillRule::NonZero)
}

fn shapes_total_area(shapes: &Vec<Vec<Vec<Pt>>>) -> i64 {
    let mut total = 0i64;
    for shape in shapes {
        for (idx, contour) in shape.iter().enumerate() {
            let pts: Vec<[i64; 2]> = contour.iter().map(|p| [p.x, p.y]).collect();
            let a = signed_area2(&pts).abs();
            if idx == 0 {
                total += a;
            } else {
                total -= a;
            }
        }
    }
    total
}

/// Computes one case; the answer carries the same fields as `expected`.
pub fn compute(case: &Case) -> Value {
    match case.op.as_str() {
        "signed_area" => json!({"area_mm2": signed_area2(&case.poly)}),
        "orientation" => json!({"ccw": signed_area2(&case.poly) > 0}),
        "closed" => json!({"closed": is_closed(&case.poly)}),
        "self_intersects" => json!({"self_intersects": self_intersects(&case.poly)}),
        "point_in" => {
            let poly = to_pts(&case.poly);
            let p = case.pt.expect("pt");
            let inside = poly.contains_points(&[Pt::new(p[0], p[1])]);
            json!({"inside": inside.first().copied().unwrap_or(false)})
        }
        "inset" => {
            let poly = to_pts(&case.poly);
            let off = case.offset_mm.expect("offset_mm");
            let style = IntOutlineStyle::new(-off)
                .line_join(IntLineJoin::Miter(Angle::from_bits(357_913_941)));
            match poly.outline(&style) {
                Ok(shapes) => json!({"area_mm2": shapes_total_area(&shapes)}),
                Err(e) => json!({"error": format!("{:?}", e)}),
            }
        }
        "buildable" => {
            let offs = case.edge_offsets_mm.as_ref().expect("edge_offsets_mm");
            let shapes = buildable_edges(&case.poly, offs);
            json!({"area_mm2": shapes_total_area(&shapes)})
        }
        "intersection" | "union" | "difference" => {
            let a = to_pts(&case.poly);
            let b = to_pts(case.other.as_ref().expect("other"));
            let rule = match case.op.as_str() {
                "intersection" => OverlayRule::Intersect,
                "union" => OverlayRule::Union,
                _ => OverlayRule::Difference,
            };
            let shapes = a.overlay(&b, rule, FillRule::NonZero);
            json!({"area_mm2": shapes_total_area(&shapes)})
        }
        _ => json!({"error": format!("unknown op {}", case.op)}),
    }
}

/// Reads `cases.json` (next to `Cargo.toml`).
pub fn load_cases() -> Vec<Case> {
    let raw = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/cases.json"))
        .expect("no cases.json");
    let v: Value = serde_json::from_str(&raw).unwrap();
    serde_json::from_value(v["cases"].clone()).unwrap()
}

/// Comparison with the hand-computed answer: numbers exact or within `tol_mm2`, the rest exact.
pub fn matches_expected(result: &Value, expected: &Value) -> bool {
    let tol = expected["tol_mm2"].as_i64().unwrap_or(0);
    expected.as_object().unwrap().iter().all(|(k, v)| {
        if k == "note" || k == "tol_mm2" || k == "bbox_mm" {
            return true;
        }
        match (result.get(k), v.as_i64()) {
            (Some(r), Some(e)) if r.is_i64() => (r.as_i64().unwrap() - e).abs() <= tol,
            (Some(r), _) => r == v,
            _ => false,
        }
    })
}
