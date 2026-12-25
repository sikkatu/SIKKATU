// SPDX-License-Identifier: AGPL-3.0-or-later
//! The transfer of a site investigation report (`inputs/geology.json`, format
//! `sikkatu-geology/3`; files of `/2` read as they are) into the block `geology`. The file
//! repeats the report: borehole logs with SPT and laboratory values, the capacity tables
//! of piles and the allowable pressures under footings in the report's units, its
//! recommendations word for word, each number with the page of the report. Units of the
//! model are taken once, at the transfer (kN/m³, kPa); the tables keep tons, since the
//! method of the report repeats them. `/3` (PR 3.9) adds what reports of other countries
//! give: the layers or soil elements of the report with their normative and design
//! values (`layers`), the layers of each borehole, cone penetration tests (`cpt`) and the
//! parameters of piles by layer (`pile_params`), and the name the report gives a
//! borehole (`label`). `geology.read` writes such a file from the PDF of the report.
//!
//! A borehole is placed in the project by its `x_mm`, `y_mm` when the file gives them;
//! else its latitude and longitude go through UTM: in the zone of the project origin
//! (`site.utm_origin`, the frame of a plot from a map), or around one borehole the user
//! placed (`place`, the frame of a sketch: offsets on the UTM grid turned by the angle
//! between grid north and the Y axis of the project).

use std::collections::BTreeSet;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sikkatu_geom::utm::{forward, forward_in};
use sikkatu_model::input::borehole_issues;
use sikkatu_model::{
    BhId, BhLayer, Borehole, Code, Cpt, GeoLayer, GeoReport, Geology, Hemisphere, Issue, Mm,
    Origin, PileParam, PileTable, Project, Real, Recommendation, Sample, SchemaVersion,
    ShallowTable, Site, SCHEMA_VERSION,
};

/// The format of the file.
pub const FORMAT: &str = "sikkatu-geology/3";
/// The format before PR 3.9: read as it is.
pub const FORMAT_2: &str = "sikkatu-geology/2";

/// The file `inputs/geology.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GeologyFile {
    /// `sikkatu-geology/3` (or `/2`).
    pub schema: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub report: Option<GeoReport>,
    pub boreholes: Vec<BoreholeIn>,
    #[serde(default)]
    pub piles: Vec<PileTable>,
    #[serde(default)]
    pub shallow: Vec<ShallowTable>,
    #[serde(default)]
    pub recommendations: Vec<Recommendation>,
    /// `/3`: the layers or soil elements of the report.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub layers: Vec<GeoLayer>,
    /// `/3`: cone penetration tests.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cpt: Vec<Cpt>,
    /// `/3`: the parameters of piles by layer.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pile_params: Vec<PileParam>,
}

/// A borehole of the file: like one of the model, its place in the project optional.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BoreholeIn {
    pub id: BhId,
    /// `/3`: the name the report gives it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lat: Option<Real>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lon: Option<Real>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x_mm: Option<Mm>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y_mm: Option<Mm>,
    pub ground_z_mm: Mm,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gwt_depth_mm: Option<Mm>,
    pub end_mm: Mm,
    pub samples: Vec<Sample>,
    /// `/3`: the layers of the report in it, top down.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub layers: Vec<BhLayer>,
}

/// Where the user puts one borehole in the project (`geology.import {place}`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Place {
    pub borehole: BhId,
    pub x_mm: Mm,
    pub y_mm: Mm,
}

/// Why a file is not taken: the reason code of the call and a detail.
#[derive(Clone, Debug, PartialEq)]
pub struct GeologyError {
    pub reason: &'static str,
    pub detail: String,
}

impl GeologyError {
    fn new(reason: &'static str, detail: impl Into<String>) -> GeologyError {
        GeologyError {
            reason,
            detail: detail.into(),
        }
    }
}

/// Reads the file: JSON of the format, every id once, every table on a borehole of the
/// file.
pub fn read(text: &str) -> Result<GeologyFile, GeologyError> {
    let f: GeologyFile = serde_json::from_str(text).map_err(|e| {
        GeologyError::new(
            "geology-file-invalid",
            e.to_string().chars().take(200).collect::<String>(),
        )
    })?;
    if f.schema != FORMAT && f.schema != FORMAT_2 {
        return Err(GeologyError::new(
            "geology-file-invalid",
            format!("schema {}", f.schema),
        ));
    }
    if f.schema == FORMAT_2 {
        let newer = [
            (!f.layers.is_empty(), "layers"),
            (!f.cpt.is_empty(), "cpt"),
            (!f.pile_params.is_empty(), "pile_params"),
            (
                f.boreholes.iter().any(|b| !b.layers.is_empty()),
                "boreholes/layers",
            ),
            (
                f.boreholes.iter().any(|b| b.label.is_some()),
                "boreholes/label",
            ),
        ];
        if let Some((_, field)) = newer.iter().find(|(has, _)| *has) {
            return Err(GeologyError::new(
                "geology-file-invalid",
                format!("{field} is of {FORMAT}, the file says {FORMAT_2}"),
            ));
        }
    }
    let mut layers = BTreeSet::new();
    for l in &f.layers {
        if !layers.insert(l.id.as_str()) {
            return Err(GeologyError::new(
                "geology-file-invalid",
                format!("layer {} twice", l.id),
            ));
        }
    }
    let named = f
        .boreholes
        .iter()
        .flat_map(|b| b.layers.iter().map(|l| l.layer.as_str()))
        .chain(f.pile_params.iter().map(|x| x.layer.as_str()));
    for id in named {
        if !layers.contains(id) {
            return Err(GeologyError::new(
                "geology-file-invalid",
                format!("no layer {id}"),
            ));
        }
    }
    let mut seen = BTreeSet::new();
    for b in &f.boreholes {
        if !seen.insert(b.id.as_str().to_string()) {
            return Err(GeologyError::new(
                "geology-file-invalid",
                format!("{} twice", b.id.as_str()),
            ));
        }
    }
    let tables = f
        .piles
        .iter()
        .map(|t| &t.borehole)
        .chain(f.shallow.iter().map(|t| &t.borehole));
    for b in tables {
        if !seen.contains(b.as_str()) {
            return Err(GeologyError::new(
                "geology-file-invalid",
                format!("no borehole {}", b.as_str()),
            ));
        }
    }
    Ok(f)
}

/// The findings of a file: `geology-missing` when it has neither a borehole nor a cone
/// penetration test, then those of each log (`geology-depth-order`,
/// `geology-gwt-missing`, `geology-n-suspect`).
pub fn check(f: &GeologyFile) -> Vec<Issue> {
    if f.boreholes.is_empty() && f.cpt.is_empty() {
        return vec![Issue::new(Code::GeologyMissing, Vec::new(), &[])];
    }
    f.boreholes
        .iter()
        .flat_map(|b| borehole_issues(b.id.as_str(), b.gwt_depth_mm, &b.samples))
        .collect()
}

/// How the boreholes were placed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PlacedBy {
    File,
    UtmOrigin,
    Place,
}

fn mm(m: f64) -> i64 {
    (m * 1000.0).round() as i64
}

/// The place of every borehole in the project, in the order of the file.
pub fn place(
    f: &GeologyFile,
    site: &Site,
    at: Option<&Place>,
) -> Result<(Vec<(Mm, Mm)>, PlacedBy), GeologyError> {
    let anchor = match at {
        Some(pl) => {
            let b = f
                .boreholes
                .iter()
                .find(|b| b.id == pl.borehole)
                .ok_or_else(|| GeologyError::new("geology-place-unknown", pl.borehole.as_str()))?;
            let (Some(lat), Some(lon)) = (b.lat, b.lon) else {
                return Err(GeologyError::new(
                    "geology-place-no-coordinates",
                    pl.borehole.as_str(),
                ));
            };
            let u = forward(lat.0, lon.0);
            let north = site.north_angle_deg.as_ref().map_or(0.0, |a| a.value.0);
            // Grid north is `convergence` clockwise from true north, which is `north`
            // counter-clockwise from +Y: the grid turns by `north - convergence`.
            let turn = (north - u.convergence_deg).to_radians();
            Some((pl, u, libm::sin(turn), libm::cos(turn)))
        }
        None => None,
    };
    let origin = site.utm_origin.as_ref().map(|o| &o.value);
    let mut out = Vec::new();
    let mut by = PlacedBy::File;
    for b in &f.boreholes {
        if let (Some(x), Some(y)) = (b.x_mm, b.y_mm) {
            out.push((x, y));
            continue;
        }
        let ll = b.lat.zip(b.lon);
        match (ll, &anchor, origin) {
            (Some((lat, lon)), Some((pl, u0, s, c)), _) => {
                let u = forward_in(lat.0, lon.0, u0.zone, u0.south);
                let (de, dn) = (u.east_m - u0.east_m, u.north_m - u0.north_m);
                let x = pl.x_mm.0 + mm(de * c - dn * s);
                let y = pl.y_mm.0 + mm(de * s + dn * c);
                out.push((Mm(x), Mm(y)));
                by = PlacedBy::Place;
            }
            (Some((lat, lon)), None, Some(o)) => {
                let u = forward_in(lat.0, lon.0, o.zone, o.hemisphere == Hemisphere::S);
                let at = o.in_project(u.east_m, u.north_m);
                out.push((at.0, at.1));
                by = PlacedBy::UtmOrigin;
            }
            _ => return Err(GeologyError::new("geology-no-position", b.id.as_str())),
        }
    }
    // A borehole far from the plot is a mistake in its coordinates (a digit of the
    // latitude), not a borehole of this house (PR 3.10).
    for (b, (x, y)) in f.boreholes.iter().zip(&out) {
        let d = libm::hypot(x.0 as f64, y.0 as f64);
        if d > FAR_MM {
            let km = format!("{} {:.1}", b.id.as_str(), d / 1e6);
            return Err(GeologyError::new("geology-borehole-far", km));
        }
    }
    Ok((out, by))
}

/// Puts the boreholes of `f` on the side of the meridian and of the equator the plot is on, when
/// its place is known and they are near it there and far from it as they are printed: a report
/// of Mexico prints `99° 03' 11"` and leaves it to its reader that this is west (PR 6.9).
pub fn on_its_side(f: &mut GeologyFile, site: &Site) {
    let Some(o) = site.utm_origin.as_ref().map(|o| &o.value) else {
        return;
    };
    let near = |lat: f64, lon: f64| {
        let u = forward_in(lat, lon, o.zone, o.hemisphere == Hemisphere::S);
        let at = o.in_project(u.east_m, u.north_m);
        libm::hypot(at.0 .0 as f64, at.1 .0 as f64) <= FAR_MM
    };
    for b in &mut f.boreholes {
        let Some((lat, lon)) = b.lat.zip(b.lon).filter(|(a, o)| !near(a.0, o.0)) else {
            continue;
        };
        let sides = [(1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)];
        let own = sides.map(|(a, o)| (a * lat.0, o * lon.0));
        if let Some((lat, lon)) = own.into_iter().find(|(a, o)| near(*a, *o)) {
            (b.lat, b.lon) = (Some(Real(lat)), Some(Real(lon)));
        }
    }
}

/// Puts the boreholes whose coordinates are known where they are in a frame that has just
/// come from a map (PR 4.8): how many went, and how many stay, their coordinates unknown.
pub fn place_again(p: &mut Project) -> (usize, usize) {
    let Some(o) = p.site.utm_origin.as_ref().map(|o| o.value.clone()) else {
        return (0, p.geology.boreholes.len());
    };
    let mut left = 0;
    for b in &mut p.geology.boreholes {
        let (Some(lat), Some(lon)) = (b.lat, b.lon) else {
            left += 1;
            continue;
        };
        let u = forward_in(lat.0, lon.0, o.zone, o.hemisphere == Hemisphere::S);
        let at = o.in_project(u.east_m, u.north_m);
        (b.x_mm, b.y_mm) = (at.0, at.1);
    }
    (p.geology.boreholes.len() - left, left)
}

/// How far from the origin of the project (a corner of the plot) a borehole
/// may lie, mm.
pub const FAR_MM: f64 = 2_000_000.0;

/// The block `geology` of the file placed at `at`: it replaces the block of the model
/// (a new report replaces the old one); the boreholes carry the journal line `op`.
pub fn import(p: &mut Project, f: &GeologyFile, at: &[(Mm, Mm)], op: u64) {
    let boreholes: Vec<Borehole> = f
        .boreholes
        .iter()
        .zip(at)
        .map(|(b, (x, y))| Borehole {
            id: b.id.clone(),
            label: b.label.clone(),
            lat: b.lat,
            lon: b.lon,
            x_mm: *x,
            y_mm: *y,
            ground_z_mm: b.ground_z_mm,
            gwt_depth_mm: b.gwt_depth_mm,
            end_mm: b.end_mm,
            samples: b.samples.clone(),
            layers: b.layers.clone(),
            origin: Some(Origin::new(op, "geology.import")),
        })
        .collect();
    let top = boreholes
        .iter()
        .filter_map(|b| sikkatu_model::split_id(b.id.as_str()).map(|(_, n)| n))
        .max()
        .unwrap_or(0);
    let counter = p.meta.next_id.entry("bh".to_string()).or_insert(1);
    *counter = (*counter).max(top + 1);
    p.geology = Geology {
        report: f.report.clone(),
        boreholes,
        piles: f.piles.clone(),
        shallow: f.shallow.clone(),
        recommendations: f.recommendations.clone(),
        layers: f.layers.clone(),
        cpt: f.cpt.clone(),
        pile_params: f.pile_params.clone(),
    };
    // The block is written in the schema of this program: a project of an older minor
    // version takes it.
    let now = SchemaVersion::parse(SCHEMA_VERSION).expect("valid version");
    if p.meta.schema_version.numbers() < now.numbers() {
        p.meta.schema_version = now;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sikkatu_model::{Fact, Source, Timestamp, Title, UtmOrigin, Uuid};
    use std::fs;
    use std::path::PathBuf;

    fn dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tests/geology")
    }

    fn file(name: &str) -> GeologyFile {
        let text = fs::read_to_string(dir().join(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
        read(&text).unwrap_or_else(|e| panic!("{name}: {e:?}"))
    }

    fn codes(f: &GeologyFile) -> Vec<String> {
        let mut c: Vec<String> = check(f)
            .iter()
            .map(|i| i.code.as_str().to_string())
            .collect();
        c.sort();
        c.dedup();
        c
    }

    fn project() -> Project {
        Project::new(
            Uuid::parse("00000000-0000-4000-8000-000000000001").unwrap(),
            Title::parse("t").unwrap(),
            Timestamp::parse("2026-01-01T00:00:00Z").unwrap(),
        )
    }

    #[test]
    fn geology_samples_give_their_codes() {
        let cases = [
            ("g01.json", vec![]),
            ("g02.json", vec!["geology-depth-order"]),
            ("g03.json", vec!["geology-gwt-missing"]),
            ("g04.json", vec!["geology-n-suspect"]),
            ("g05.json", vec!["geology-missing"]),
        ];
        for (name, want) in cases {
            assert_eq!(codes(&file(name)), want, "{name}");
        }
    }

    #[test]
    fn geology_th01_reads_with_one_suspect_sample() {
        let f = file("th01/geology.json");
        let found = check(&f);
        assert_eq!(found.len(), 1, "{found:?}");
        let i = &found[0];
        assert_eq!(i.code, Code::GeologyNSuspect);
        assert_eq!(i.ids, ["bh-3"]);
        let data = i.data.as_ref().unwrap();
        assert_eq!(data["from_mm"], 6000);
        assert_eq!(data["n"], 57);
        assert_eq!(data["il"], 0.61);
        assert_eq!(f.boreholes.len(), 4);
        assert_eq!(f.piles.len(), 8);
        assert_eq!(f.shallow.len(), 16);
    }

    #[test]
    fn geology_th01_is_placed_around_a_borehole_and_by_utm() {
        let f = file("th01/geology.json");
        let mut site = Site::default();
        // Without a place and without an origin a borehole of lat and lon has no place.
        assert_eq!(
            place(&f, &site, None).unwrap_err().reason,
            "geology-no-position"
        );
        let at = Place {
            borehole: BhId::new(1),
            x_mm: Mm(10_000),
            y_mm: Mm(20_000),
        };
        let (xy, by) = place(&f, &site, Some(&at)).unwrap();
        assert_eq!(by, PlacedBy::Place);
        assert_eq!(xy[0], (Mm(10_000), Mm(20_000)));
        // BH-4 is about 106 m south and 38 m west of BH-1.
        let (dx, dy) = (xy[3].0 .0 - 10_000, xy[3].1 .0 - 20_000);
        assert!((-40_000..-35_000).contains(&dx), "{dx}");
        assert!((-108_000..-104_000).contains(&dy), "{dy}");
        // With the project origin in UTM the offsets are those of the grid, not turned
        // by the convergence (-0.14 degrees here): over the 112 m from BH-1 to BH-4 the
        // two differ by about 0.28 m.
        let u1 = forward(8.607165, 98.045912);
        site.utm_origin = Some(Fact::new(
            UtmOrigin {
                zone: 47,
                hemisphere: Hemisphere::N,
                east_mm: mm(u1.east_m) - 10_000,
                north_mm: mm(u1.north_m) - 20_000,
                grid_angle_deg: Default::default(),
            },
            Source::Default {
                rule: "test".into(),
            },
        ));
        let (xy2, by2) = place(&f, &site, None).unwrap();
        assert_eq!(by2, PlacedBy::UtmOrigin);
        assert_eq!(xy2[0], (Mm(10_000), Mm(20_000)));
        let d = ((xy2[3].0 .0 - xy[3].0 .0).abs()).max((xy2[3].1 .0 - xy[3].1 .0).abs());
        assert!((200..350).contains(&d), "{d}");
        // PR 6.9: a report that leaves the sides of the world out is of the side the plot is on.
        let mut plain = f.clone();
        for b in &mut plain.boreholes[1..] {
            b.lon = b.lon.map(|v| Real(-v.0));
        }
        plain.boreholes[2].lat = plain.boreholes[2].lat.map(|v| Real(-v.0));
        on_its_side(&mut plain, &site);
        assert_eq!(plain, f);
        // One that is far on every side stays as it is printed.
        plain.boreholes[0].lat = Some(Real(-20.0));
        let far = plain.clone();
        on_its_side(&mut plain, &site);
        assert_eq!(plain, far);
        // A placed block is a valid model.
        let mut p = project();
        import(&mut p, &f, &xy, 1);
        assert_eq!(p.meta.next_id["bh"], 5);
        assert!(
            sikkatu_model::validate(&p).is_empty(),
            "{:?}",
            sikkatu_model::validate(&p)
        );
        // PR 3.10: one digit of a latitude wrong (0.1 degree, some 11 km) is refused by
        // name.
        let mut typo = f.clone();
        let lat = typo.boreholes[3].lat.unwrap().0;
        typo.boreholes[3].lat = Some(Real(lat + 0.1));
        let e = place(&typo, &site, Some(&at)).unwrap_err();
        assert_eq!(e.reason, "geology-borehole-far");
        assert!(
            e.detail.starts_with(typo.boreholes[3].id.as_str()),
            "{}",
            e.detail
        );
        assert!(e.detail.ends_with(" 11.0"), "{}", e.detail);
    }

    #[test]
    fn geology_files_that_do_not_read() {
        assert_eq!(read("{").unwrap_err().reason, "geology-file-invalid");
        let other = r#"{"schema": "sikkatu-geology/1", "boreholes": []}"#;
        assert_eq!(read(other).unwrap_err().reason, "geology-file-invalid");
        let twice = r#"{"schema": "sikkatu-geology/2", "boreholes": [
            {"id": "bh-1", "ground_z_mm": 0, "end_mm": 1, "samples": []},
            {"id": "bh-1", "ground_z_mm": 0, "end_mm": 1, "samples": []}]}"#;
        assert_eq!(read(twice).unwrap_err().reason, "geology-file-invalid");
        // PR 3.9: the fields of /3 in a file of /2, a layer twice, a layer nobody has.
        let layer = r#"{"id": "1", "name": "clay", "values": [], "src": {"page": 3}}"#;
        let bh = |layers: &str| {
            format!(
                r#"{{"id": "bh-1", "ground_z_mm": 0, "end_mm": 6000, "samples": [],
                "layers": [{layers}]}}"#
            )
        };
        let in_1 = r#"{"layer": "1", "top_mm": 0, "bottom_mm": 2000, "src": {"page": 4}}"#;
        let in_2 = r#"{"layer": "2", "top_mm": 2000, "bottom_mm": 6000, "src": {"page": 4}}"#;
        let file = |schema: &str, layers: &str, bh: &str| {
            format!(r#"{{"schema": "{schema}", "layers": [{layers}], "boreholes": [{bh}]}}"#)
        };
        let good = file(FORMAT, layer, &bh(in_1));
        assert_eq!(read(&good).unwrap().boreholes[0].layers.len(), 1);
        let cases = [
            (file(FORMAT_2, layer, &bh("")), "layers is of"),
            (file(FORMAT_2, "", &bh(in_1)), "boreholes/layers is of"),
            (
                file(FORMAT, &format!("{layer}, {layer}"), &bh("")),
                "layer 1 twice",
            ),
            (
                file(FORMAT, layer, &bh(&format!("{in_1}, {in_2}"))),
                "no layer 2",
            ),
        ];
        for (text, detail) in cases {
            let e = read(&text).unwrap_err();
            assert_eq!(e.reason, "geology-file-invalid");
            assert!(e.detail.starts_with(detail), "{}", e.detail);
        }
    }
}
