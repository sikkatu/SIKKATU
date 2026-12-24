// SPDX-License-Identifier: AGPL-3.0-or-later
//! The contours of a file of a map or a registry (PR 4.8): GeoJSON (RFC 7946, and the
//! member `crs` of files written before it), KML, and KMZ, which is KML in a zip.
//!
//! A closed contour is a polygon. Where the file has none, a line is one once its ends are
//! joined, and where it has no lines either, its points are the corners in their order:
//! people walk round a plot with their pins. The coordinates come out as longitude and
//! latitude, degrees, whatever the file has.

use std::io::{Cursor, Read};

use roxmltree::Node;
use serde::Serialize;
use serde_json::Value;
use sikkatu_geom::utm::inverse;

use super::{long, on_grid, tenth, twice, PlotError};

/// The most a KMZ unpacks to, bytes.
const KML_MAX: u64 = 20 * 1024 * 1024;
/// The most contours a file is read for.
const CONTOURS_MAX: usize = 500;
/// The most points of one contour.
const POINTS_MAX: usize = 5000;
/// The most contours a refusal names.
const NAMED: usize = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    Geojson,
    Kml,
    Kmz,
}

/// What a contour was made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MadeOf {
    Polygon,
    /// A line whose ends are joined.
    Line,
    /// Points in the order of the file.
    Points,
}

/// A contour of a file.
#[derive(Clone, Debug, PartialEq)]
pub struct Contour {
    /// What the file calls it; empty when it does not.
    pub name: String,
    /// Where it is in the file.
    pub pointer: String,
    /// Longitude and latitude, degrees.
    pub ring: Vec<(f64, f64)>,
    pub holes: usize,
    pub made_of: MadeOf,
}

impl Contour {
    /// Its area, square metres; nothing is put in order for it.
    fn area_m2(&self) -> f64 {
        twice(&on_grid(&self.ring).ring).abs() / 2.0
    }
}

/// What a file of a map holds.
#[derive(Debug, Default)]
struct Found {
    polygons: Vec<Contour>,
    lines: Vec<Contour>,
    points: Vec<(f64, f64)>,
    /// It only tells where on the net the map is.
    link: bool,
}

fn bad(detail: impl std::fmt::Display) -> PlotError {
    PlotError::new("plot-file-format", &[("detail", detail.to_string())])
}

/// Reads the contours of a file, in the order of the file.
pub fn read(bytes: &[u8]) -> Result<(Format, Vec<Contour>), PlotError> {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let first = bytes.iter().find(|b| !b.is_ascii_whitespace());
    let (format, found) = match first {
        Some(b'P') if bytes.starts_with(b"PK") => (Format::Kmz, kml(&unzip(bytes)?)?),
        Some(b'<') => (Format::Kml, kml(bytes)?),
        Some(b'{') => (Format::Geojson, geojson(bytes)?),
        _ => return Err(PlotError::new("plot-file-unknown", &[])),
    };
    let one = |pointer: &str, ring: Vec<(f64, f64)>, made_of| Contour {
        name: String::new(),
        pointer: pointer.to_string(),
        ring,
        holes: 0,
        made_of,
    };
    let all = match found {
        f if !f.polygons.is_empty() => f.polygons,
        f if f.lines.iter().any(|l| l.ring.len() > 2) => {
            f.lines.into_iter().filter(|l| l.ring.len() > 2).collect()
        }
        f if f.points.len() > 2 => vec![one("", f.points, MadeOf::Points)],
        f if f.link => return Err(PlotError::new("plot-file-link", &[])),
        _ => return Err(PlotError::new("plot-no-contour", &[])),
    };
    if all.len() > CONTOURS_MAX {
        let n = [("n", all.len().to_string())];
        return Err(PlotError::new("plot-too-many", &n));
    }
    Ok((format, all))
}

/// The contour that is the plot: the only one, or the one `pick` names by its name or its
/// number in the file, from 1.
pub fn pick(all: Vec<Contour>, pick: Option<&str>) -> Result<Contour, PlotError> {
    let list = || {
        let named = all.iter().enumerate().take(NAMED).map(|(i, c)| {
            let name = if c.name.is_empty() {
                "\u{2013}"
            } else {
                &c.name
            };
            format!("{}: {name}, {} m\u{b2}", i + 1, tenth(c.area_m2()))
        });
        let more = if all.len() > NAMED { "; \u{2026}" } else { "" };
        named.collect::<Vec<_>>().join("; ") + more
    };
    let refuse = |reason, what: &str| {
        let vars = [("pick", what.to_string()), ("list", list())];
        Err(PlotError::new(reason, &vars))
    };
    let at = match pick.map(str::trim).filter(|p| !p.is_empty()) {
        None if all.len() == 1 => 0,
        None => return refuse("plot-which", ""),
        Some(want) => {
            let is = |c: &Contour| c.name.trim().to_lowercase() == want.to_lowercase();
            let by_name: Vec<usize> = (0..all.len()).filter(|&i| is(&all[i])).collect();
            let number = want.parse::<usize>().ok();
            match (by_name.as_slice(), number) {
                ([i], _) => *i,
                (_, Some(n)) if (1..=all.len()).contains(&n) => n - 1,
                ([], _) => return refuse("plot-no-such", want),
                _ => return refuse("plot-which", want),
            }
        }
    };
    let c = all.into_iter().nth(at).ok_or_else(|| bad(""))?;
    if c.holes > 0 {
        return Err(PlotError::new("plot-hole", &[("name", c.name.clone())]));
    }
    Ok(c)
}

// ---------------------------------------------------------------- the grids of a file

#[derive(Clone, Copy, Debug, PartialEq)]
enum Grid {
    /// Longitude and latitude.
    Degrees,
    /// The metres of the maps on the net.
    WebMercator,
    Utm(u8, bool),
}

impl Grid {
    /// Of a code of the register of coordinate systems.
    fn of_code(code: u32) -> Option<Grid> {
        match code {
            4326 | 4979 => Some(Grid::Degrees),
            3857 | 900_913 => Some(Grid::WebMercator),
            32_601..=32_660 => Some(Grid::Utm((code - 32_600) as u8, false)),
            32_701..=32_760 => Some(Grid::Utm((code - 32_700) as u8, true)),
            _ => None,
        }
    }

    fn degrees(self, (x, y): (f64, f64)) -> (f64, f64) {
        match self {
            Grid::Degrees => (x, y),
            Grid::WebMercator => {
                const R: f64 = 6_378_137.0;
                let lat = libm::atan(libm::sinh(y / R));
                ((x / R).to_degrees(), lat.to_degrees())
            }
            Grid::Utm(zone, south) => {
                let (lat, lon) = inverse(zone, south, x, y);
                (lon, lat)
            }
        }
    }
}

/// The points of a ring as longitude and latitude. Some programs write them the other way
/// round: it shows where a "latitude" is beyond 90.
fn settle(grid: Grid, points: Vec<(f64, f64)>) -> Result<Vec<(f64, f64)>, PlotError> {
    if points.len() > POINTS_MAX {
        let n = [("n", points.len().to_string())];
        return Err(PlotError::new("plot-many-corners", &n));
    }
    let ring: Vec<(f64, f64)> = points.into_iter().map(|q| grid.degrees(q)).collect();
    let within = |lon: f64, lat: f64| lon.abs() <= 180.0 && lat.abs() <= 84.0;
    if ring.iter().all(|q| within(q.0, q.1)) {
        return Ok(ring);
    }
    if ring.iter().all(|q| within(q.1, q.0)) {
        return Ok(ring.into_iter().map(|q| (q.1, q.0)).collect());
    }
    Err(PlotError::new("plot-not-degrees", &[]))
}

// ---------------------------------------------------------------- GeoJSON

fn geojson(bytes: &[u8]) -> Result<Found, PlotError> {
    let v: Value = serde_json::from_slice(bytes).map_err(bad)?;
    let crs = &v["crs"]["properties"]["name"];
    let grid = match crs.as_str() {
        None => Grid::Degrees,
        Some(name) if name.ends_with("CRS84") => Grid::Degrees,
        Some(name) => name
            .rsplit(|c: char| !c.is_ascii_digit())
            .next()
            .and_then(|c| c.parse().ok())
            .and_then(Grid::of_code)
            .ok_or_else(|| PlotError::new("plot-not-degrees", &[]))?,
    };
    let mut found = Found::default();
    walk(&v, "", "", grid, &mut found)?;
    Ok(found)
}

/// The name of a feature: whatever its writer calls it by.
fn name_of(v: &Value) -> String {
    let keys = ["name", "Name", "title", "label", "cad_num", "id"];
    let said = keys.iter().find_map(|k| match &v["properties"][k] {
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    });
    said.unwrap_or_default()
}

fn walk(v: &Value, at: &str, name: &str, grid: Grid, out: &mut Found) -> Result<(), PlotError> {
    let list = |key: &str| v[key].as_array().map(Vec::as_slice).unwrap_or_default();
    let point = |q: &Value| Some((q.get(0)?.as_f64()?, q.get(1)?.as_f64()?));
    let line = |v: &Value| -> Result<Vec<(f64, f64)>, PlotError> {
        let all = v.as_array().map(Vec::as_slice).unwrap_or_default();
        let points: Option<Vec<_>> = all.iter().map(point).collect();
        settle(grid, points.ok_or_else(|| bad(at))?)
    };
    let contour = |name: String, pointer: String, ring, holes, made_of| Contour {
        name,
        pointer,
        ring,
        holes,
        made_of,
    };
    let polygon = |rings: &Value, name: String, pointer: String| -> Result<Contour, PlotError> {
        let holes = rings.as_array().map_or(0, |r| r.len().saturating_sub(1));
        Ok(contour(
            name,
            pointer,
            line(&rings[0])?,
            holes,
            MadeOf::Polygon,
        ))
    };
    match v["type"].as_str().unwrap_or("") {
        "FeatureCollection" => {
            for (i, f) in list("features").iter().enumerate() {
                walk(f, &format!("{at}/features/{i}"), name, grid, out)?;
            }
        }
        "Feature" if v["geometry"].is_object() => {
            walk(
                &v["geometry"],
                &format!("{at}/geometry"),
                &name_of(v),
                grid,
                out,
            )?;
        }
        "GeometryCollection" => {
            for (i, g) in list("geometries").iter().enumerate() {
                walk(g, &format!("{at}/geometries/{i}"), name, grid, out)?;
            }
        }
        "Polygon" => {
            let c = polygon(&v["coordinates"], name.to_string(), at.to_string())?;
            out.polygons.push(c);
        }
        "MultiPolygon" => {
            let parts = list("coordinates");
            for (i, rings) in parts.iter().enumerate() {
                let name = if parts.len() > 1 && !name.is_empty() {
                    format!("{name} ({})", i + 1)
                } else {
                    name.to_string()
                };
                out.polygons
                    .push(polygon(rings, name, format!("{at}/coordinates/{i}"))?);
            }
        }
        "LineString" => {
            let ring = line(&v["coordinates"])?;
            let c = contour(name.to_string(), at.to_string(), ring, 0, MadeOf::Line);
            out.lines.push(c);
        }
        "MultiLineString" => {
            for (i, l) in list("coordinates").iter().enumerate() {
                let pointer = format!("{at}/coordinates/{i}");
                let c = contour(name.to_string(), pointer, line(l)?, 0, MadeOf::Line);
                out.lines.push(c);
            }
        }
        "Point" => {
            let q = point(&v["coordinates"]).ok_or_else(|| bad(at))?;
            out.points.extend(settle(grid, vec![q])?);
        }
        "MultiPoint" => out.points.extend(line(&v["coordinates"])?),
        "Feature" => {}
        other => return Err(bad(format!("{at}/type: {other:?}"))),
    }
    Ok(())
}

// ---------------------------------------------------------------- KML

/// The KML of a KMZ: `doc.kml`, or the first file of its kind.
fn unzip(bytes: &[u8]) -> Result<Vec<u8>, PlotError> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(bad)?;
    let names = zip.file_names().filter_map(Result::ok);
    let mut names: Vec<String> = names.map(|n| n.to_string()).collect();
    names.retain(|n| n.to_lowercase().ends_with(".kml"));
    names.sort_by_key(|n| {
        (
            n.to_lowercase() != "doc.kml",
            n.matches('/').count(),
            n.clone(),
        )
    });
    let name = names.first().ok_or_else(|| bad("no .kml"))?;
    let file = zip.by_name(name).map_err(bad)?;
    let mut out = Vec::new();
    file.take(KML_MAX + 1).read_to_end(&mut out).map_err(bad)?;
    if out.len() as u64 > KML_MAX {
        return Err(bad(format!("{name}: > {} MB", KML_MAX >> 20)));
    }
    Ok(out)
}

fn kml(bytes: &[u8]) -> Result<Found, PlotError> {
    let text = std::str::from_utf8(bytes).map_err(bad)?;
    let doc = roxmltree::Document::parse(text.trim_start_matches('\u{feff}').trim_start())
        .map_err(bad)?;
    let is = |n: &Node, name: &str| n.is_element() && n.tag_name().name() == name;
    let root = doc.root_element();
    if !is(&root, "kml") {
        return Err(PlotError::new("plot-file-unknown", &[]));
    }
    let child = |n: &Node, name: &str| -> Option<String> {
        let c = n.children().find(|c| is(c, name))?;
        c.text().map(|t| t.trim().to_string())
    };
    let coordinates = |n: &Node| -> Result<Vec<(f64, f64)>, PlotError> {
        let text = n.descendants().find(|d| is(d, "coordinates"));
        settle(
            Grid::Degrees,
            tuples(text.and_then(|t| t.text()).unwrap_or(""))?,
        )
    };
    let mut found = Found {
        link: doc.descendants().any(|n| is(&n, "NetworkLink")),
        ..Found::default()
    };
    let places = doc.descendants().filter(|n| is(n, "Placemark"));
    for (i, place) in places.enumerate() {
        let name = child(&place, "name").unwrap_or_default();
        let count = |what: &str| place.descendants().filter(|n| is(n, what)).count();
        let parts = count("Polygon") + count("LineString");
        let mut k = 0;
        for n in place.descendants() {
            let line = is(&n, "LineString");
            if is(&n, "Point") {
                found.points.extend(coordinates(&n)?);
            }
            if !line && !is(&n, "Polygon") {
                continue;
            }
            k += 1;
            let ring = match n.descendants().find(|d| is(d, "outerBoundaryIs")) {
                Some(outer) => coordinates(&outer)?,
                None => coordinates(&n)?,
            };
            let c = Contour {
                name: if parts > 1 && !name.is_empty() {
                    format!("{name} ({k})")
                } else {
                    name.clone()
                },
                pointer: format!("/Placemark/{i}"),
                ring,
                holes: n.descendants().filter(|d| is(d, "innerBoundaryIs")).count(),
                made_of: if line { MadeOf::Line } else { MadeOf::Polygon },
            };
            if line {
                found.lines.push(c);
            } else {
                found.polygons.push(c);
            }
        }
    }
    Ok(found)
}

/// The points of an element `coordinates`: longitude, latitude and maybe a height, parted by
/// commas, the points by spaces; some writers put a space behind a comma.
fn tuples(text: &str) -> Result<Vec<(f64, f64)>, PlotError> {
    let mut joined = String::with_capacity(text.len());
    let mut after_comma = false;
    for c in text.chars() {
        if c.is_whitespace() && after_comma {
            continue;
        }
        after_comma = c == ',';
        joined.push(c);
    }
    let point = |t: &str| -> Option<(f64, f64)> {
        let mut n = t.split(',').map(|v| v.parse::<f64>().ok());
        let q = (n.next()??, n.next()??);
        (q.0.is_finite() && q.1.is_finite()).then_some(q)
    };
    let all = joined.split_whitespace();
    all.map(|t| point(t).ok_or_else(|| bad(t.chars().take(40).collect::<String>())))
        .collect()
}

/// How far apart the ends of a line are, metres: how much was joined for the user.
pub fn gap_m(c: &Contour) -> f64 {
    let ring = on_grid(&c.ring).ring;
    match (ring.first(), ring.last()) {
        (Some(a), Some(b)) if c.made_of == MadeOf::Line => long(*a, *b),
        _ => 0.0,
    }
}
