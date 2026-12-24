// SPDX-License-Identifier: AGPL-3.0-or-later
//! The plot from a map and from its papers (PR 4.8), against the metres PROJ gives
//! (`tests/site`).

use std::num::NonZeroU64;
use std::path::PathBuf;

use serde_json::{json, Value};
use sikkatu_brief::plot::file::{pick, read, Contour, Format, MadeOf};
use sikkatu_brief::plot::paper::{
    check_area, degrees, of_corners, of_sides, zone, Corner, Course, Unit,
};
use sikkatu_brief::plot::{self, about, take_map, take_paper, Take, Taken};
use sikkatu_model::{
    BhId, Borehole, Fact, Hemisphere, Mm, Project, Real, Source, Timestamp, Title, Uuid, Xy,
};

fn sample(name: &str) -> Vec<u8> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tests/site");
    std::fs::read(dir.join(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn expected(name: &str) -> Value {
    serde_json::from_slice(&sample(&format!("{name}.expected.json"))).unwrap()
}

fn empty() -> Project {
    Project::new(
        Uuid::parse("00000000-0000-4000-8000-000000000001").unwrap(),
        Title::parse("plot").unwrap(),
        Timestamp::parse("2026-12-24T00:00:00Z").unwrap(),
    )
}

fn from_file(pointer: &str) -> Source {
    Source::File {
        file: "inputs/plot".into(),
        pointer: pointer.into(),
    }
}

fn words(quote: &str) -> Source {
    Source::User {
        op: NonZeroU64::new(2).unwrap(),
        quote: quote.into(),
    }
}

fn contour(name: &str, which: Option<&str>) -> (Format, Contour) {
    let (format, all) = read(&sample(name)).unwrap_or_else(|e| panic!("{name}: {e:?}"));
    let one = pick(all, which).unwrap_or_else(|e| panic!("{name}: {e:?}"));
    (format, one)
}

fn import(p: &mut Project, c: &Contour, take: Take) -> Taken {
    take_map(p, &c.ring, take, from_file(&c.pointer)).unwrap_or_else(|e| panic!("{e:?}"))
}

fn plot_of(p: &Project) -> &[Xy] {
    &p.site.boundary.as_ref().unwrap().value
}

fn north(p: &Project) -> Option<f64> {
    p.site.north_angle_deg.as_ref().map(|n| n.value.0)
}

/// The corners of the plot of `p` on the grid of its map, metres.
fn on_map(p: &Project) -> Vec<(f64, f64)> {
    let o = &p.site.utm_origin.as_ref().unwrap().value;
    plot_of(p).iter().map(|q| o.on_grid(*q)).collect()
}

fn corners_of(want: &Value) -> Vec<(f64, f64)> {
    let all = want["corners_en_m"].as_array().unwrap().iter();
    all.map(|c| (c[0].as_f64().unwrap(), c[1].as_f64().unwrap()))
        .collect()
}

/// How far the nearest of `all` is from `q`, metres.
fn off(q: (f64, f64), all: &[(f64, f64)]) -> f64 {
    let far = all.iter().map(|a| libm::hypot(a.0 - q.0, a.1 - q.1));
    far.fold(f64::INFINITY, f64::min)
}

/// Each corner is where PROJ puts it, within `most` metres.
fn as_expected(p: &Project, name: &str, most: f64) {
    let want = expected(name);
    let (got, corners) = (on_map(p), corners_of(&want));
    assert_eq!(got.len(), corners.len(), "{name}");
    for c in corners {
        assert!(off(c, &got) < most, "{name}: {} m from {c:?}", off(c, &got));
    }
    let (area, by_geos) = (plot::area_m2(&p.site), want["area_m2"].as_f64().unwrap());
    let share = area / by_geos;
    assert!((share - 1.0).abs() < 2e-3, "{name}: {area} for {by_geos}");
    let o = &p.site.utm_origin.as_ref().unwrap().value;
    let from_grid = north(p).unwrap() - o.grid_angle_deg.0;
    let by_proj = want["true_north_from_grid_deg"].as_f64().unwrap();
    assert!(
        (from_grid - by_proj).abs() < 0.02,
        "{name}: {from_grid} for {by_proj}"
    );
    assert_eq!(about(&p.site)["zone"], want["zone"], "{name}");
}

/// A contour of GeoJSON becomes the plot: its corners where PROJ has them, the axes along its
/// sides, its lower left corner at the origin, north where it is.
#[test]
fn geojson_becomes_the_plot() {
    let mut p = empty();
    let (format, c) = contour("g01.geojson", None);
    assert_eq!((format, c.made_of), (Format::Geojson, MadeOf::Polygon));
    let taken = import(&mut p, &c, Take::Shape);
    assert_eq!(taken.dropped, 1, "a point on a straight side");
    as_expected(&p, "g01", 0.06);
    let b = plot_of(&p);
    let least = |of: fn(&Xy) -> i64| b.iter().map(of).min().unwrap();
    assert_eq!((least(|q| q.0 .0), least(|q| q.1 .0)), (0, 0));
    // Two sides, of 28 and 25 m, follow one direction, and no other has as much: the longer of
    // them runs exactly along an axis. The longest side of all, of 51 m, looks to the west: the
    // park lies turned by some 15 degrees.
    let v = about(&p.site);
    let sides = v["sides"].as_array().unwrap();
    let len = |s: &Value| s["length_m"].as_f64().unwrap();
    let on_axis = |s: &&Value| {
        let i = s["edge"].as_u64().unwrap() as usize;
        let (a, c) = (b[i], b[(i + 1) % b.len()]);
        a.0 == c.0 || a.1 == c.1
    };
    let straight: Vec<f64> = sides.iter().filter(on_axis).map(len).collect();
    assert_eq!(straight, [28.2], "{b:?}");
    let long = sides.iter().max_by(|a, b| len(a).total_cmp(&len(b)));
    assert_eq!(long.unwrap()["faces"], "W");
    let source = &p.site.boundary.as_ref().unwrap().source;
    assert_eq!(source, &from_file("/features/0/geometry"));
}

/// A rectangle measured to a centimetre is a rectangle again; an old member `crs` and a name.
#[test]
fn geojson_of_a_rectangle_is_a_rectangle() {
    let mut p = empty();
    let (_, c) = contour("g02.geojson", Some("plot 7"));
    assert_eq!(c.name, "Plot 7");
    import(&mut p, &c, Take::Shape);
    as_expected(&p, "g02", 0.06);
    let b = plot_of(&p);
    let on = |v: i64, far: i64| v == 0 || v == far;
    let far = (b[0].0 .0.max(b[1].0 .0), b[1].1 .0.max(b[2].1 .0));
    assert!(
        b.iter().all(|q| on(q.0 .0, far.0) && on(q.1 .0, far.1)),
        "{b:?}"
    );
    assert!(
        (far.0 - 25_000).abs() < 30 && (far.1 - 40_000).abs() < 30,
        "{far:?}"
    );
    let deg = north(&p).unwrap();
    assert!((deg - (31.4 - 1.156)).abs() < 0.03, "{deg}");
}

/// KML of Google Earth south of the equator, and a KMZ of two contours, one of them picked.
#[test]
fn kml_and_kmz() {
    let mut p = empty();
    let (format, c) = contour("g03.kml", None);
    assert_eq!(format, Format::Kml);
    assert_eq!(
        (c.name.as_str(), c.pointer.as_str()),
        ("Plot", "/Placemark/1")
    );
    import(&mut p, &c, Take::Shape);
    as_expected(&p, "g03", 0.06);
    let o = &p.site.utm_origin.as_ref().unwrap().value;
    assert_eq!(o.hemisphere, Hemisphere::S);

    let two = || read(&sample("g04.kmz")).unwrap().1;
    let refused = pick(two(), None).unwrap_err();
    assert_eq!(refused.reason, "plot-which");
    let list = &refused.vars.iter().find(|v| v.0 == "list").unwrap().1;
    assert!(
        list.contains("1: Casa, 12") && list.contains("2: Terreno, 48"),
        "{list}"
    );
    for which in ["terreno", "2"] {
        let mut p = empty();
        let (format, c) = contour("g04.kmz", Some(which));
        assert_eq!(format, Format::Kmz);
        import(&mut p, &c, Take::Shape);
        as_expected(&p, "g04", 0.06);
    }
    assert_eq!(pick(two(), Some("3")).unwrap_err().reason, "plot-no-such");
}

/// The reason a text is refused with; nothing is written then.
fn refused(text: &str) -> &'static str {
    let one = read(text.as_bytes()).and_then(|(_, all)| pick(all, None));
    let c = match one {
        Ok(c) => c,
        Err(e) => return e.reason,
    };
    let mut p = empty();
    let e = take_map(&mut p, &c.ring, Take::Shape, from_file("")).unwrap_err();
    assert_eq!(p.site, empty().site);
    e.reason
}

/// What is no plot is refused with its reason, and nothing is written.
#[test]
fn geojson_that_is_no_plot() {
    let text = |name: &str| String::from_utf8(sample(name)).unwrap();
    assert_eq!(refused(&text("bad-multi.geojson")), "plot-which");
    assert_eq!(refused(&text("bad-hole.geojson")), "plot-hole");
    let polygon = |c: &Value| json!({"type": "Polygon", "coordinates": [c]}).to_string();
    let q = |x: f64, y: f64| json!([100.54 + x * 1e-5, 13.73 + y * 1e-5]);
    // A bow tie, a district, two points; metres without a grid and of a grid not known here.
    let bow = json!([q(0.0, 0.0), q(30.0, 30.0), q(30.0, 0.0), q(0.0, 20.0)]);
    assert_eq!(refused(&polygon(&bow)), "plot-crossed");
    let district = json!([q(0.0, 0.0), q(9e3, 0.0), q(9e3, 9e3), q(0.0, 0.0)]);
    assert_eq!(refused(&polygon(&district)), "plot-size");
    let line = json!({"type": "LineString", "coordinates": [q(0.0, 0.0), q(9.0, 0.0)]});
    assert_eq!(refused(&line.to_string()), "plot-no-contour");
    let metres = json!([
        [412_300, 6_178_000],
        [412_330, 6_178_000],
        [412_330, 6_178_040]
    ]);
    assert_eq!(refused(&polygon(&metres)), "plot-not-degrees");
    let of_a_grid = json!({"type": "Polygon", "coordinates": [metres],
        "crs": {"type": "name", "properties": {"name": "urn:ogc:def:crs:EPSG::28407"}}});
    assert_eq!(refused(&of_a_grid.to_string()), "plot-not-degrees");
    for text in ["", "a table", "<gpx></gpx>"] {
        assert_eq!(refused(text), "plot-file-unknown", "{text:?}");
    }
    for text in ["{", "{\"type\": \"Topology\"}", "<kml>", "PK\u{3}\u{4}"] {
        assert_eq!(refused(text), "plot-file-format", "{text:?}");
    }
    // The link Google My Maps gives out instead of the map.
    let link = "<kml><Document><NetworkLink><Link/></NetworkLink></Document></kml>";
    assert_eq!(refused(link), "plot-file-link");
}

/// The same plot in the metres of its zone, in the metres of the maps on the net, with the
/// latitude first, as a line that is not closed and as pins comes out the same.
#[test]
fn geojson_whatever_way_it_is_written() {
    let (_, c) = contour("g01.geojson", None);
    let mut p = empty();
    import(&mut p, &c, Take::Shape);
    let want = plot_of(&p).to_vec();
    let ring = c.ring;
    let web = |&(lon, lat): &(f64, f64)| {
        const R: f64 = 6_378_137.0;
        let y = R * libm::atanh(libm::sin(lat.to_radians()));
        json!([R * lon.to_radians(), y])
    };
    let of_grid = |code: u32, c: Vec<Value>| {
        let name = format!("urn:ogc:def:crs:EPSG::{code}");
        json!({"type": "Feature", "properties": null,
            "geometry": {"type": "Polygon", "coordinates": [c]},
            "crs": {"type": "name", "properties": {"name": name}}})
    };
    let open = &ring[..ring.len() - 1];
    let xy = |q: &(f64, f64)| json!([q.0, q.1]);
    let yx = |q: &(f64, f64)| json!([q.1, q.0]);
    let pin = |q: &(f64, f64)| {
        json!({"type": "Feature", "properties": {},
            "geometry": {"type": "Point", "coordinates": [q.0, q.1, 3.0]}})
    };
    let utm = plot::on_grid(&ring).ring;
    let list = |c: Vec<Value>| Value::Array(c);
    let all = [
        of_grid(32_647, utm.iter().map(xy).collect()),
        of_grid(3857, ring.iter().map(web).collect()),
        json!({"type": "Polygon", "coordinates": [list(ring.iter().map(yx).collect())]}),
        json!({"type": "LineString", "coordinates": list(open.iter().map(xy).collect())}),
        json!({"type": "FeatureCollection", "features": list(open.iter().map(pin).collect())}),
    ];
    for v in all {
        let (_, found) = read(v.to_string().as_bytes()).unwrap();
        let c = pick(found, None).unwrap();
        let mut p = empty();
        import(&mut p, &c, Take::Shape);
        let got = plot_of(&p);
        assert_eq!(got.len(), want.len(), "{v}");
        let same = |a: &Xy, b: &Xy| (a.0 .0 - b.0 .0).abs() < 5 && (a.1 .0 - b.1 .0).abs() < 5;
        for q in got {
            assert!(
                want.iter().any(|w| same(w, q)),
                "{q:?} of {got:?} for {want:?}"
            );
        }
    }
}

/// The shape of the paper and the place of the map: the corners stay as the paper has them,
/// the place and the north come from the contour, whichever comes first.
#[test]
fn the_shape_of_the_paper_and_the_place_of_the_map() {
    // The rectangle of g02 in a grid of its own, whose north is the true one, in a Russian
    // paper: X to the north, the corners clockwise.
    let turn = (31.4f64 - 1.156).to_radians();
    let (s, c) = (libm::sin(turn), libm::cos(turn));
    let corner = |x: f64, y: f64| Corner {
        n: 470_000.0 + y * c - x * s,
        e: 2_190_000.0 + x * c + y * s,
    };
    let paper = [(0.0, 0.0), (0.0, 40.0), (25.0, 40.0), (25.0, 0.0)];
    let paper: Vec<Corner> = paper.iter().map(|q| corner(q.0, q.1)).collect();
    let ring = of_corners(&paper, Unit::M).ring;
    // A hand has traced it a metre off here and there.
    let shaky = [(8.0, 5.0), (-6.0, 9.0), (9.0, -6.0), (5.0, 6.0), (8.0, 5.0)];
    let (_, c) = contour("g02.geojson", None);
    let traced = c.ring.iter().zip(shaky);
    let traced = traced.map(|(q, d)| (q.0 + d.0 * 1e-6, q.1 + d.1 * 1e-6));
    let traced: Vec<(f64, f64)> = traced.collect();
    let as_paper = |p: &Project, what: &str| {
        assert_eq!(about(&p.site)["size_m"], json!([25.0, 40.0]), "{what}");
        for c in corners_of(&expected("g02")) {
            let far = off(c, &on_map(p));
            assert!(far < 1.5, "{what}: {far} m off");
        }
        let deg = north(p).unwrap();
        assert!((deg - 30.24).abs() < 3.0, "{what}: {deg}");
    };
    // The paper first: it has no place on the map, and the contour gives it one.
    let mut p = empty();
    let (taken, t) = take_paper(&mut p, &ring, None, words("the paper")).unwrap();
    assert!(t.clockwise && !taken.place_lost && p.site.utm_origin.is_none());
    assert!((north(&p).unwrap() - 30.24).abs() < 0.02, "{:?}", north(&p));
    let taken = take_map(&mut p, &traced, Take::Place, from_file("/0")).unwrap();
    assert!(taken.shares.unwrap() > 0.9, "{taken:?}");
    as_paper(&p, "the paper, then the map");
    // The map first: the paper corrects its shape and the place stays.
    let mut p = empty();
    take_map(&mut p, &traced, Take::Shape, from_file("/0")).unwrap();
    assert_ne!(about(&p.site)["size_m"], json!([25.0, 40.0]));
    let (taken, _) = take_paper(&mut p, &ring, None, words("the paper")).unwrap();
    assert!(!taken.place_lost);
    as_paper(&p, "the map, then the paper");
    // The paper of another plot: the place on the map is not its own.
    let other = [(0.0, 0.0), (0.0, 12.0), (70.0, 12.0), (70.0, 0.0)];
    let other: Vec<Corner> = other.iter().map(|q| corner(q.0, q.1)).collect();
    let other = of_corners(&other, Unit::M).ring;
    let (taken, _) = take_paper(&mut p, &other, None, words("another paper")).unwrap();
    assert!(taken.place_lost && p.site.utm_origin.is_none());
    // And a contour of another shape does not give a place.
    let e = take_map(&mut p, &traced, Take::Place, from_file("/0")).unwrap_err();
    assert_eq!(e.reason, "plot-other-shape");
    let e = take_map(&mut empty(), &traced, Take::Place, from_file("/0")).unwrap_err();
    assert_eq!(e.reason, "plot-no-shape");
}

fn hole(n: u64, at: Option<(f64, f64)>) -> Borehole {
    Borehole {
        id: BhId::new(n),
        label: None,
        lat: at.map(|a| Real(a.1)),
        lon: at.map(|a| Real(a.0)),
        x_mm: Mm(1),
        y_mm: Mm(2),
        ground_z_mm: Mm(0),
        gwt_depth_mm: None,
        end_mm: Mm(15_000),
        samples: Vec::new(),
        layers: Vec::new(),
        origin: None,
    }
}

/// Boreholes go where their coordinates are once the plot is on the map; a paper in UTM puts
/// it there without a map.
#[test]
fn boreholes_go_with_the_plot() {
    let (_, c) = contour("g01.geojson", None);
    let mut p = empty();
    // One at the first corner of the contour, one nobody knows the coordinates of.
    p.geology.boreholes = vec![hole(1, Some(c.ring[0])), hole(2, None)];
    let taken = import(&mut p, &c, Take::Shape);
    assert_eq!((taken.holes_moved, taken.holes_left), (1, 1));
    let b = &p.geology.boreholes[0];
    let near = |q: &Xy| (q.0 .0 - b.x_mm.0).abs() < 60 && (q.1 .0 - b.y_mm.0).abs() < 60;
    assert!(plot_of(&p).iter().any(near), "{:?} {:?}", b.x_mm, b.y_mm);
    assert_eq!(p.geology.boreholes[1].x_mm, Mm(1));

    // The same plot by the UTM metres of its paper.
    let on_paper = on_map(&p);
    let on_paper = on_paper.iter().map(|q| Corner { e: q.0, n: q.1 });
    let table = of_corners(&on_paper.collect::<Vec<_>>(), Unit::M);
    let mut q = empty();
    q.geology.boreholes = vec![hole(1, Some(c.ring[0]))];
    let zone = Some(zone("47N", &[]).unwrap());
    let (taken, _) = take_paper(&mut q, &table.ring, zone, words("UTM")).unwrap();
    assert_eq!(taken.holes_moved, 1);
    as_expected(&q, "g01", 0.12);
    let (a, b) = (&p.geology.boreholes[0], &q.geology.boreholes[0]);
    assert!((a.x_mm.0 - b.x_mm.0).abs() < 60 && (a.y_mm.0 - b.y_mm.0).abs() < 60);
}

/// The plot said again in other words keeps its place on the map; another plot has none.
#[test]
fn the_place_goes_with_the_plot() {
    let (_, c) = contour("g02.geojson", None);
    let mut p = empty();
    import(&mut p, &c, Take::Shape);
    let was = plot_of(&p).to_vec();
    let (w, d) = (was[2].0 .0.max(was[0].0 .0), was[2].1 .0.max(was[0].1 .0));
    let say = |p: &mut Project, w: i64, d: i64| {
        let rect = [(0, 0), (w, 0), (w, d), (0, d)];
        let rect = rect.iter().map(|q| Xy::new(q.0, q.1)).collect();
        p.site.boundary = Some(Fact::new(rect, words("in words")));
        plot::keep_place(p, Some(&was));
    };
    // The user rounds it: the plot stays where it is.
    let mut q = p.clone();
    say(&mut q, 24_000, 41_000);
    let mid = |r: Vec<(f64, f64)>| {
        let sum = r.iter().fold((0.0, 0.0), |s, q| (s.0 + q.0, s.1 + q.1));
        (sum.0 / r.len() as f64, sum.1 / r.len() as f64)
    };
    let (a, b) = (mid(on_map(&p)), mid(on_map(&q)));
    assert!(libm::hypot(a.0 - b.0, a.1 - b.1) < 0.05, "{a:?} {b:?}");
    assert!((north(&q).unwrap() - north(&p).unwrap()).abs() < 0.02);
    // The same plot: nothing changes.
    let mut q = p.clone();
    say(&mut q, w, d);
    let place = |p: &Project| p.site.utm_origin.as_ref().map(|o| o.value.clone());
    let (a, b) = (place(&p).unwrap(), place(&q).unwrap());
    assert!((a.east_mm - b.east_mm).abs() < 5 && (a.north_mm - b.north_mm).abs() < 5);
    // Another plot: neither its place nor its north are known, unless the user has said
    // where north is.
    let mut q = p.clone();
    say(&mut q, 60_000, 12_000);
    assert!(q.site.utm_origin.is_none() && north(&q).is_none());
    let mut q = p.clone();
    let said = Fact::new(sikkatu_model::Deg(5.0), words("north"));
    q.site.north_angle_deg = Some(said);
    say(&mut q, 60_000, 12_000);
    assert!(q.site.utm_origin.is_none() && north(&q) == Some(5.0));
}

/// Words that give the size of a plot whose contour a file has leave the contour, and say so;
/// a size of another plot takes its place.
#[test]
fn words_leave_a_contour_that_is_known_better() {
    use sikkatu_brief::{apply, parse_fallback, Lang};
    let (_, c) = contour("g02.geojson", None);
    let mut p = empty();
    import(&mut p, &c, Take::Shape);
    let (was, place) = (plot_of(&p).to_vec(), p.site.utm_origin.clone());
    let say = |p: &mut Project, text: &str| {
        let facts = parse_fallback(text);
        assert_eq!(facts.plot.len(), 1, "{text}");
        apply(p, &facts, 5, Lang::En).unwrap()
    };
    let mut q = p.clone();
    let done = say(&mut q, "The plot is 25 by 40 m");
    assert_eq!(plot_of(&q), was);
    assert_eq!(q.site.utm_origin, place);
    let left = &done.not_placed;
    assert!(left.len() == 1 && left[0].starts_with("plot: "), "{left:?}");
    let done = say(&mut q, "The plot is 60 by 12 m");
    assert!(done.not_placed.is_empty(), "{:?}", done.not_placed);
    assert_eq!(plot_of(&q)[2], Xy::new(60_000, 12_000));
    assert!(q.site.utm_origin.is_none());
}

/// Bearings as papers of different countries write them.
#[test]
fn bearings_of_papers() {
    let near = |text: &str, want: f64| {
        let got = degrees(text).unwrap_or_else(|| panic!("{text}"));
        assert!((got - want).abs() < 1e-6, "{text}: {got} for {want}");
    };
    let dms = |d: f64, m: f64, s: f64| d + m / 60.0 + s / 3600.0;
    near("S 25\u{b0}8'56.8\" W", 180.0 + dms(25.0, 8.0, 56.8));
    near("N 45-30-00 E", 45.5);
    near("NW 10\u{b0}", 350.0);
    near("SE 10\u{b0}30'", 169.5);
    near("125.504", 125.504);
    near("205\u{b0}08\u{2032}57\u{2033}", dms(205.0, 8.0, 57.0));
    near("S 65\u{b0}18'2,5\" O", 180.0 + dms(65.0, 18.0, 2.5));
    near("E", 90.0);
    near("s", 180.0);
    // Russian: north and east by their letters; Chinese: from north to the west.
    near("\u{421}\u{412}: 45\u{b0}12'", 45.2);
    near("\u{5317}\u{504f}\u{897f}30\u{b0}15'", 329.75);
    let bad = [
        "",
        "N 45 X",
        "NE",
        "N 95 E",
        "45\u{b0} 61'",
        "370",
        "E 10 N",
        "12 13 14 15",
    ];
    for text in bad {
        assert_eq!(degrees(text), None, "{text:?}");
    }
    let zone = |text: &str| zone(text, &[]);
    assert_eq!(zone("47N").unwrap(), (47, Hemisphere::N));
    assert_eq!(zone("18 s").unwrap(), (18, Hemisphere::S));
    assert_eq!(zone("14Q").unwrap(), (14, Hemisphere::N));
    assert_eq!(zone("19K").unwrap(), (19, Hemisphere::S));
    for text in ["", "N", "61N", "0N", "14O", "14QQ"] {
        assert_eq!(zone(text).unwrap_err().reason, "plot-zone", "{text:?}");
    }
    // `S` is the band 32 to 40 degrees north as well: the south has the ocean there, but for
    // Patagonia.
    let at = |text: &str, north: f64| plot::paper::zone(text, &[(447_000.0, north)]).unwrap().1;
    assert_eq!(at("30S", 4_114_000.0), Hemisphere::N); // Granada
    assert_eq!(at("19S", 4_114_000.0), Hemisphere::S); // Punta Arenas
    assert_eq!(at("23S", 7_390_000.0), Hemisphere::S); // Sao Paulo
}

fn courses(all: &[(&str, f64)]) -> Vec<Course> {
    let one = |c: &(&str, f64)| Course {
        bearing: c.0.into(),
        length: c.1,
    };
    all.iter().map(one).collect()
}

fn guess(e: &plot::PlotError) -> &str {
    let v = e.vars.iter().find(|v| v.0 == "guess");
    v.map_or("", |v| v.1.as_str())
}

/// The sides walked one after another come back; what they miss is shared out. A length
/// misread by a digit is found by the way the end lies from the beginning.
#[test]
fn sides_come_back_to_where_they_began() {
    let mut sides = courses(&[
        ("N 10\u{b0}00' E", 40.0),
        ("S 80\u{b0}00' E", 25.0),
        ("S 10\u{b0}00' W", 40.05),
        ("N 80\u{b0}00' W", 25.0),
    ]);
    let t = of_sides(&sides, Unit::M).unwrap();
    assert!((t.gap_m.unwrap() - 0.05).abs() < 1e-9);
    let mut p = empty();
    let (_, tidy) = take_paper(&mut p, &t.ring, None, words("the deed")).unwrap();
    assert!(tidy.clockwise);
    let v = about(&p.site);
    assert_eq!(v["corners"], 4);
    assert!((v["area_m2"].as_f64().unwrap() - 1000.6).abs() < 0.5, "{v}");
    assert!((north(&p).unwrap() - 10.0).abs() < 0.1, "{:?}", north(&p));
    let listed = v["sides"].as_array().unwrap().iter();
    let faces: Vec<&str> = listed.map(|s| s["faces"].as_str().unwrap()).collect();
    let mut sorted = faces.clone();
    sorted.sort_unstable();
    assert_eq!(sorted, ["E", "N", "S", "W"], "{faces:?}");
    // 25 read as 52.
    sides[1].length = 52.0;
    let e = of_sides(&sides, Unit::M).unwrap_err();
    assert_eq!(e.reason, "plot-open-guess");
    assert!(
        guess(&e).contains("2: 52") && guess(&e).contains("25"),
        "{e:?}"
    );
    // A side is missing altogether.
    let e = of_sides(&sides[..3], Unit::M).unwrap_err();
    assert!(e.reason.starts_with("plot-open"), "{e:?}");
    sides[0].bearing = "to the oak".into();
    let e = of_sides(&sides, Unit::M).unwrap_err();
    assert_eq!(e.reason, "plot-bearing");
    // In feet.
    let feet = courses(&[("N", 100.0), ("E", 50.0), ("S", 100.0), ("W", 50.0)]);
    let ring = of_sides(&feet, Unit::Ft).unwrap().ring;
    let mut p = empty();
    take_paper(&mut p, &ring, None, words("the deed")).unwrap();
    assert_eq!(about(&p.site)["size_m"], json!([15.24, 30.48]));
}

/// The area of the paper finds a digit misread in the table.
#[test]
fn the_area_finds_a_wrong_digit() {
    let right = [
        (471_230.15, 2_190_410.32),
        (471_254.80, 2_190_419.06),
        (471_247.31, 2_190_441.75),
        (471_221.94, 2_190_433.60),
    ];
    let table =
        |all: &[(f64, f64)]| -> Vec<Corner> { all.iter().map(|&(n, e)| Corner { n, e }).collect() };
    let ring = of_corners(&table(&right), Unit::M).ring;
    let mut p = empty();
    take_paper(&mut p, &ring, None, words("the paper")).unwrap();
    let said = plot::area_m2(&p.site).round();
    assert_eq!(check_area(&ring, said, &table(&right), Unit::M), Ok(()));
    // 2190441.75 typed as 2190447.75.
    let mut wrong = right;
    wrong[2].1 = 2_190_447.75;
    let wrong = table(&wrong);
    let ring_of = |t: &[Corner]| of_corners(t, Unit::M).ring;
    let e = check_area(&ring_of(&wrong), said, &wrong, Unit::M).unwrap_err();
    assert_eq!(e.reason, "plot-area-guess");
    let g = guess(&e);
    assert!(g.contains("3, e: 2190447") && g.contains("2190441"), "{g}");
    // Nothing explains the area of another plot.
    let e = check_area(&ring, said * 2.7, &table(&right), Unit::M).unwrap_err();
    assert_eq!(e.reason, "plot-area");
}

/// A shore drawn by hundreds of points gets no more sides than a plan can use, and stays where
/// it is.
#[test]
fn a_shore_gets_fewer_corners() {
    let n = 400;
    let shore = (0..n).map(|i| {
        let a = std::f64::consts::TAU * f64::from(i) / f64::from(n);
        let r = 30.0 + 2.0 * libm::sin(9.0 * a) + 0.3 * libm::sin(131.0 * a);
        (600_000.0 + r * libm::cos(a), 1_500_000.0 + r * libm::sin(a))
    });
    let ring: Vec<(f64, f64)> = shore.collect();
    let mut p = empty();
    let zone = Some((47, Hemisphere::N));
    let (taken, _) = take_paper(&mut p, &ring, zone, words("a shore")).unwrap();
    let corners = plot_of(&p).len();
    assert!(corners <= 60 && taken.dropped + corners == 400, "{corners}");
    let area = plot::area_m2(&p.site);
    assert!((area / 2834.0 - 1.0).abs() < 0.02, "{area}");
}
