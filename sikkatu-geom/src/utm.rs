// SPDX-License-Identifier: AGPL-3.0-or-later
//! Latitude and longitude (WGS84) to UTM metres and back: the Krüger series of the
//! transverse Mercator projection to the fourth order in `n` (Karney 2011, "Transverse
//! Mercator with an accuracy of a few nanometers", equations 9, 35, 36 and 11 to 21), which
//! is far below a millimetre inside a zone. Every transcendental function is `libm`'s, so the same
//! input gives the same bits on every machine.

/// The semi-major axis of WGS84, metres.
const A: f64 = 6_378_137.0;
/// The flattening of WGS84.
const F: f64 = 1.0 / 298.257_223_563;
/// The scale on the central meridian.
const K0: f64 = 0.9996;
/// The false easting, metres.
const E0: f64 = 500_000.0;
/// The false northing of the southern hemisphere, metres.
const N0_SOUTH: f64 = 10_000_000.0;

/// A point in UTM: the zone, the hemisphere, metres east and north, and the meridian
/// convergence (the bearing of grid north, clockwise from true north, degrees).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Utm {
    pub zone: u8,
    pub south: bool,
    pub east_m: f64,
    pub north_m: f64,
    pub convergence_deg: f64,
}

/// The zone of a longitude: `floor((lon + 180) / 6) + 1`, 1 to 60.
pub fn zone_of(lon_deg: f64) -> u8 {
    let z = ((lon_deg + 180.0) / 6.0).floor() as i64 + 1;
    z.clamp(1, 60) as u8
}

/// The central meridian of a zone, degrees.
pub fn central_meridian(zone: u8) -> f64 {
    f64::from(zone) * 6.0 - 183.0
}

/// The code of a zone of UTM on WGS84 in the register of coordinate systems (EPSG):
/// 32601–32660 north of the equator, 32701–32760 south of it.
pub fn epsg(zone: u8, south: bool) -> u32 {
    (if south { 32_700 } else { 32_600 }) + u32::from(zone)
}

/// UTM of a point in its own zone; the hemisphere by the sign of the latitude.
pub fn forward(lat_deg: f64, lon_deg: f64) -> Utm {
    forward_in(lat_deg, lon_deg, zone_of(lon_deg), lat_deg < 0.0)
}

/// UTM of a point in a given zone and hemisphere (a neighbour zone extends a little
/// past its edge, as a plot on the border of two zones needs).
pub fn forward_in(lat_deg: f64, lon_deg: f64, zone: u8, south: bool) -> Utm {
    let n = F / (2.0 - F);
    let n2 = n * n;
    let n3 = n2 * n;
    let n4 = n3 * n;
    let big_a = A / (1.0 + n) * (1.0 + n2 / 4.0 + n4 / 64.0);
    let alpha = [
        n / 2.0 - 2.0 * n2 / 3.0 + 5.0 * n3 / 16.0 + 41.0 * n4 / 180.0,
        13.0 * n2 / 48.0 - 3.0 * n3 / 5.0 + 557.0 * n4 / 1440.0,
        61.0 * n3 / 240.0 - 103.0 * n4 / 140.0,
        49561.0 * n4 / 161_280.0,
    ];
    // The first eccentricity.
    let e = (F * (2.0 - F)).sqrt();
    let phi = lat_deg.to_radians();
    let lam = (lon_deg - central_meridian(zone)).to_radians();
    let s = libm::sin(phi);
    // The tangent of the conformal latitude.
    let t = libm::sinh(libm::atanh(s) - e * libm::atanh(e * s));
    let cl = libm::cos(lam);
    let xi_p = libm::atan2(t, cl);
    let eta_p = libm::atanh(libm::sin(lam) / (1.0 + t * t).sqrt());
    let mut xi = xi_p;
    let mut eta = eta_p;
    let mut sigma = 1.0;
    let mut tau = 0.0;
    for (j, a) in alpha.iter().enumerate() {
        let k = 2.0 * (j as f64 + 1.0);
        let (s2, c2) = (libm::sin(k * xi_p), libm::cos(k * xi_p));
        let (sh, ch) = (libm::sinh(k * eta_p), libm::cosh(k * eta_p));
        xi += a * s2 * ch;
        eta += a * c2 * sh;
        sigma += k * a * c2 * ch;
        tau += k * a * s2 * sh;
    }
    let tl = libm::tan(lam);
    let q = (1.0 + t * t).sqrt();
    let gamma = libm::atan2(tau * q + sigma * t * tl, sigma * q - tau * t * tl);
    Utm {
        zone,
        south,
        east_m: E0 + K0 * big_a * eta,
        north_m: if south { N0_SOUTH } else { 0.0 } + K0 * big_a * xi,
        convergence_deg: gamma.to_degrees(),
    }
}

/// The latitude and longitude, degrees, of a point given in metres of a zone.
pub fn inverse(zone: u8, south: bool, east_m: f64, north_m: f64) -> (f64, f64) {
    let n = F / (2.0 - F);
    let n2 = n * n;
    let n3 = n2 * n;
    let n4 = n3 * n;
    let big_a = A / (1.0 + n) * (1.0 + n2 / 4.0 + n4 / 64.0);
    let beta = [
        n / 2.0 - 2.0 * n2 / 3.0 + 37.0 * n3 / 96.0 - n4 / 360.0,
        n2 / 48.0 + n3 / 15.0 - 437.0 * n4 / 1440.0,
        17.0 * n3 / 480.0 - 37.0 * n4 / 840.0,
        4397.0 * n4 / 161_280.0,
    ];
    let e2 = F * (2.0 - F);
    let e = e2.sqrt();
    let xi = (north_m - if south { N0_SOUTH } else { 0.0 }) / (K0 * big_a);
    let eta = (east_m - E0) / (K0 * big_a);
    let (mut xi_p, mut eta_p) = (xi, eta);
    for (j, b) in beta.iter().enumerate() {
        let k = 2.0 * (j as f64 + 1.0);
        xi_p -= b * libm::sin(k * xi) * libm::cosh(k * eta);
        eta_p -= b * libm::cos(k * xi) * libm::sinh(k * eta);
    }
    let (sh, c) = (libm::sinh(eta_p), libm::cos(xi_p));
    let lam = libm::atan2(sh, c);
    // The tangent of the conformal latitude, and by Newton's method that of the latitude.
    let want = libm::sin(xi_p) / (sh * sh + c * c).sqrt();
    let mut t = want;
    for _ in 0..6 {
        let sec = (1.0 + t * t).sqrt();
        let sigma = libm::sinh(e * libm::atanh(e * t / sec));
        let now = t * (1.0 + sigma * sigma).sqrt() - sigma * sec;
        let step = (want - now) / (1.0 + now * now).sqrt() * (1.0 + (1.0 - e2) * t * t)
            / ((1.0 - e2) * sec);
        t += step;
    }
    (
        libm::atan(t).to_degrees(),
        central_meridian(zone) + lam.to_degrees(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zones_and_meridians() {
        assert_eq!(zone_of(98.4), 47);
        assert_eq!(zone_of(-180.0), 1);
        assert_eq!(zone_of(179.99), 60);
        assert_eq!(zone_of(180.0), 60);
        assert_eq!(central_meridian(47), 99.0);
        assert_eq!(central_meridian(31), 3.0);
    }

    #[test]
    fn the_central_meridian_is_the_false_easting_and_the_scaled_arc() {
        // On the meridian: east is 500 000 m, north is k0 times the meridian arc; the
        // arc of WGS84 from the equator to 45 degrees is 4 984 944.378 m.
        let u = forward(45.0, 9.0);
        assert_eq!(u.zone, 32);
        assert!((u.east_m - 500_000.0).abs() < 1e-6, "{u:?}");
        assert!((u.north_m - 0.9996 * 4_984_944.378).abs() < 0.002, "{u:?}");
        assert!(u.convergence_deg.abs() < 1e-9);
        let eq = forward(0.0, 99.0);
        assert!(eq.east_m == 500_000.0 && eq.north_m == 0.0, "{eq:?}");
    }

    #[test]
    fn the_codes_of_the_zones() {
        assert_eq!((epsg(47, false), epsg(47, true)), (32_647, 32_747));
        assert_eq!((epsg(1, false), epsg(60, true)), (32_601, 32_760));
    }

    #[test]
    fn mirror_points_mirror() {
        let a = forward(8.6, 98.0);
        let b = forward(8.6, 100.0);
        assert!((a.east_m + b.east_m - 1_000_000.0).abs() < 1e-6);
        assert!((a.north_m - b.north_m).abs() < 1e-6);
        assert!((a.convergence_deg + b.convergence_deg).abs() < 1e-9);
        let s = forward(-8.6, 98.0);
        assert!(s.south && (s.north_m + a.north_m - 10_000_000.0).abs() < 1e-6);
    }

    /// Points of zone 47 against the series of Snyder (USGS Professional Paper 1395,
    /// equations 8-9 to 8-11), an independent formula of the projection good to a
    /// millimetre this close to the central meridian, computed in double precision.
    #[test]
    fn agrees_with_the_snyder_series_within_a_millimetre() {
        let cases = [
            // lat, lon, east, north
            (8.607165, 98.045912, 395_017.034_2, 951_552.714_2),
            (8.606206, 98.045570, 394_979.134_6, 951_446.771_7),
            (13.75, 100.5, 662_176.290_5, 1_520_582.494_4),
            (18.79, 98.98, 497_892.375_6, 2_077_591.796_3),
        ];
        for (lat, lon, e, n) in cases {
            let u = forward(lat, lon);
            assert_eq!(u.zone, 47);
            assert!(
                (u.east_m - e).abs() < 0.001 && (u.north_m - n).abs() < 0.001,
                "{lat} {lon}: {u:?}"
            );
        }
    }

    #[test]
    fn convergence_is_tangent_of_longitude_times_sine_of_latitude_to_first_order() {
        // gamma ~ (lon - lon0) sin(lat) near the meridian; east of it grid north is
        // clockwise from true north.
        let u = forward(8.6, 98.05);
        let approx = (98.05_f64 - 99.0) * libm::sin(8.6_f64.to_radians());
        assert!((u.convergence_deg - approx).abs() < 2e-4, "{u:?} {approx}");
        assert!(forward(8.6, 99.5).convergence_deg > 0.0);
    }

    /// Points of five zones by PROJ 9.8.1, another program: the metres, the convergence, and
    /// the way back. The last is the CN Tower, whose metres are in every textbook.
    #[test]
    fn agrees_with_proj_there_and_back() {
        let cases = [
            (
                13.7308,
                100.5418,
                47,
                666_710.143_8,
                1_518_486.954_4,
                0.366_047_2,
            ),
            (
                55.7312,
                37.6032,
                37,
                412_284.139_2,
                6_177_047.198_0,
                -1.154_395_5,
            ),
            (
                -33.8968,
                151.2331,
                56,
                336_623.690_9,
                6_247_881.361_7,
                0.985_616_2,
            ),
            (
                19.4206,
                -99.1862,
                14,
                480_452.207_9,
                2_147_377.538_4,
                -0.061_911_7,
            ),
            (
                43.64256,
                -79.38714,
                17,
                630_084.235_3,
                4_833_437.806_7,
                1.113_282_7,
            ),
        ];
        for (lat, lon, zone, e, n, convergence) in cases {
            let u = forward(lat, lon);
            assert_eq!((u.zone, u.south), (zone, lat < 0.0));
            assert!(
                (u.east_m - e).abs() < 1e-3 && (u.north_m - n).abs() < 1e-3,
                "{u:?}"
            );
            assert!((u.convergence_deg - convergence).abs() < 1e-6, "{u:?}");
            let (back_lat, back_lon) = inverse(u.zone, u.south, u.east_m, u.north_m);
            let off = (back_lat - lat).abs().max((back_lon - lon).abs());
            assert!(off < 1e-11, "{lat} {lon}: {off:e}");
        }
        let (lat, lon) = inverse(31, false, 500_000.0, 0.0);
        assert_eq!((lat, lon), (0.0, 3.0));
    }
}
