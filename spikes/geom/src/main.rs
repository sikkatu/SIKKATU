// SPDX-License-Identifier: AGPL-3.0-or-later
// Probe S-GEOM (PR 0.2): i_overlay 9.2 on integer millimetres.
use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::core::point_location::IntPointContainment;
use i_overlay::core::single::SingleIntOverlay;
use i_overlay::i_float::int::point::IntPoint;
use i_overlay::mesh::int::outline::offset::IntOutlineOffset;
use i_overlay::mesh::int::style::IntOutlineStyle;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

type Pt = IntPoint<i64>;

#[derive(Deserialize)]
struct Case {
    id: String,
    op: String,
    poly: Vec<[i64; 2]>,
    #[serde(default)]
    other: Option<Vec<[i64; 2]>>,
    #[serde(default)]
    offset_mm: Option<i64>,
    #[serde(default)]
    offsets_mm: Option<Offsets>,
    #[serde(default)]
    pt: Option<[i64; 2]>,
}

#[derive(Deserialize, Serialize)]
struct Offsets {
    #[allow(dead_code)] min_x: i64,
    #[allow(dead_code)] max_x: i64,
    #[allow(dead_code)] min_y: i64,
    #[allow(dead_code)] max_y: i64,
}

#[derive(Serialize)]
struct Out {
    id: String,
    result: Value,
    nanos: u128,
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

fn bbox(poly: &[[i64; 2]]) -> [i64; 4] {
    let mut mn_x = i64::MAX;
    let mut mn_y = i64::MAX;
    let mut mx_x = i64::MIN;
    let mut mx_y = i64::MIN;
    for p in poly {
        mn_x = mn_x.min(p[0]);
        mn_y = mn_y.min(p[1]);
        mx_x = mx_x.max(p[0]);
        mx_y = mx_y.max(p[1]);
    }
    [mn_x, mn_y, mx_x, mx_y]
}

fn is_closed(poly: &[[i64; 2]]) -> bool {
    // explicitly closed input list: first point equals last point
    if poly.len() >= 2 {
        return poly[0] == poly[poly.len() - 1];
    }
    false
}

fn cross(a: &[i64; 2], b: &[i64; 2], c: &[i64; 2]) -> i64 {
    (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0])
}

fn self_intersects(poly: &[[i64; 2]]) -> bool {
    let n = poly.len();
    if n < 4 {
        return false;
    }
    for i in 0..n {
        for j in (i + 1)..n {
            // skip adjacent segments (share a vertex) and the wrap-around pair
            if j == i { continue; }
            if (j + 1) % n == i { continue; }
            if (i + 1) % n == j { continue; }
            let a = poly[i];
            let b = poly[(i + 1) % n];
            let c = poly[j];
            let d = poly[(j + 1) % n];
            let d1 = cross(&a, &b, &c);
            let d2 = cross(&a, &b, &d);
            let d3 = cross(&c, &d, &a);
            let d4 = cross(&c, &d, &b);
            if ((d1 > 0 && d2 < 0) || (d1 < 0 && d2 > 0))
                && ((d3 > 0 && d4 < 0) || (d3 < 0 && d4 > 0))
            {
                return true;
            }
        }
    }
    false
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

fn main() {
    let raw = std::fs::read_to_string("cases.json").expect("no cases.json");
    let v: Value = serde_json::from_str(&raw).unwrap();
    let cases: Vec<Case> = serde_json::from_value(v["cases"].clone()).unwrap();
    let mut outs: Vec<Out> = Vec::new();
    for case in &cases {
        let t0 = std::time::Instant::now();
        let result = match case.op.as_str() {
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
                let style = IntOutlineStyle::new(-off);
                match poly.outline(&style) {
                    Ok(shapes) => json!({"area_mm2": shapes_total_area(&shapes)}),
                    Err(e) => json!({"error": format!("{:?}", e)}),
                }
            }
            "buildable" => {
                let poly = to_pts(&case.poly);
                let o = case.offsets_mm.as_ref().expect("offsets_mm");
                let b = bbox(&case.poly);
                let rect = to_pts(&[[b[0] + o.min_x, b[1] + o.min_y], [b[2] - o.max_x, b[1] + o.min_y], [b[2] - o.max_x, b[3] - o.max_y], [b[0] + o.min_x, b[3] - o.max_y]]);
                let shapes = poly.overlay(&rect, OverlayRule::Intersect, FillRule::NonZero);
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
        };
        outs.push(Out { id: case.id.clone(), result, nanos: t0.elapsed().as_nanos() });
    }
    // out/geom.json must be byte-stable between x86_64 and aarch64 runs.
    let results: Vec<Value> = outs.iter().map(|o| json!({"id": o.id, "result": o.result})).collect();
    println!("{}", serde_json::to_string(&json!({"crate": "i_overlay", "results": results})).unwrap());
    let times: Vec<Value> = outs.iter().map(|o| json!({"id": o.id, "nanos": o.nanos})).collect();
    std::fs::create_dir_all("out").ok();
    std::fs::write("out/geom.times.json", serde_json::to_string(&json!(times)).unwrap()).unwrap();
}
