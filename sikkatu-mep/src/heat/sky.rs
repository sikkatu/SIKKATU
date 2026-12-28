// SPDX-License-Identifier: AGPL-3.0-or-later
//! Where the sun stands over a place at an hour of a month, and what a clear sky gives there.
//!
//! The beam and the light of the sky come from the two depths of the air the weather stations
//! tell for every month (`taub` and `taud` of the design days, the clear sky of ASHRAE as
//! EnergyPlus reckons it). The light of the sky is not the same all over it: a part comes from
//! round the sun and a part from the horizon (Perez and others, 1990). What a sky without
//! clouds sends down as warmth goes by the damp of the air (Clark and Allen, 1978).

const DEG: f64 = core::f64::consts::PI / 180.0;

/// The day of a month the design days are reckoned on.
pub const DAY: u32 = 21;

/// Stefan and Boltzmann, W/(m² K⁴).
pub const SIGMA: f64 = 5.6697e-8;
pub const KELVIN: f64 = 273.15;

/// The place of a house and the clock its hours are told by.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub lat_deg: f64,
    pub lon_deg: f64,
    /// Hours before Greenwich.
    pub zone_h: f64,
}

/// The declination of the sun, radians, and by how many hours the sun is ahead of the clock on
/// the meridian of the zone, at noon of the day of design of `month`: the low precision formulas
/// of the Astronomical Almanac for 2026.
fn season(month: u32) -> (f64, f64) {
    const BEFORE: [u32; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
    let of_year = BEFORE[(month.clamp(1, 12) - 1) as usize] + DAY - 1;
    // Days from the noon of 1 January 2000.
    let n = 9497.0 + f64::from(of_year);
    let g = (357.528 + 0.985_600_3 * n) * DEG;
    let mean = 280.460 + 0.985_647_4 * n;
    let long = (mean + 1.915 * libm::sin(g) + 0.020 * libm::sin(2.0 * g)) * DEG;
    let tilt = (23.439 - 0.000_000_4 * n) * DEG;
    let decl = libm::asin(libm::sin(tilt) * libm::sin(long));
    let right = libm::atan2(libm::cos(tilt) * libm::sin(long), libm::cos(long));
    // Both are angles of a full turn: the difference is a few degrees.
    let ahead = mean - right / DEG;
    let ahead = ahead - 360.0 * libm::round(ahead / 360.0);
    (decl, ahead / 15.0)
}

/// The direction to the sun at `clock` hours of the day of design of `month`: east, north, up.
pub fn sun(place: &Place, month: u32, clock: f64) -> [f64; 3] {
    let (decl, ahead) = season(month);
    let solar = clock + ahead + place.lon_deg / 15.0 - place.zone_h;
    let hour = (solar - 12.0) * 15.0 * DEG;
    let lat = place.lat_deg * DEG;
    let (sl, cl) = (libm::sin(lat), libm::cos(lat));
    let (sd, cd) = (libm::sin(decl), libm::cos(decl));
    let (sh, ch) = (libm::sin(hour), libm::cos(hour));
    [-cd * sh, sd * cl - cd * sl * ch, sd * sl + cd * cl * ch]
}

/// What the sun gives outside the air on that day, W/m².
fn above(month: u32) -> f64 {
    const BEFORE: [u32; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
    let of_year = BEFORE[(month.clamp(1, 12) - 1) as usize] + DAY;
    let turn = 360.0 * (f64::from(of_year) - 3.0) / 365.0 * DEG;
    1367.0 * (1.0 + 0.033 * libm::cos(turn))
}

/// Which of the two sets of numbers goes with the depths of a station: they were found anew for
/// the conditions of 2013 and later.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Tau {
    #[serde(rename = "2009")]
    Of2009,
    #[serde(rename = "2017")]
    Of2017,
}

/// The clear sky at one time.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sky {
    /// The beam on a face square to it, W/m².
    pub beam: f64,
    /// The light of the sky on the level, W/m².
    pub diffuse: f64,
    /// The share of that light that comes from round the sun, over what falls on the level.
    ring: f64,
    /// The brighter horizon, by the light on the level.
    band: f64,
}

/// The air mass the sun goes through at a height whose sine is `up`.
fn air_mass(up: f64) -> f64 {
    let height = libm::asin(up.clamp(0.0, 1.0)) / DEG;
    1.0 / (up + 0.50572 * libm::pow(6.07995 + height, -1.6364))
}

/// The clear sky of `month` with the sun at a height whose sine is `up`; nothing at night.
pub fn clear(month: u32, taub: f64, taud: f64, set: Tau, up: f64) -> Sky {
    if up <= 0.0 {
        return Sky::default();
    }
    let both = taub * taud;
    let (ab, ad) = match set {
        Tau::Of2009 => (
            1.219 - 0.043 * taub - 0.151 * taud - 0.204 * both,
            0.202 + 0.852 * taub - 0.007 * taud - 0.357 * both,
        ),
        Tau::Of2017 => (
            1.454 - 0.406 * taub - 0.268 * taud + 0.021 * both,
            0.507 + 0.205 * taub - 0.080 * taud - 0.190 * both,
        ),
    };
    let (e0, m) = (above(month), air_mass(up));
    let beam = e0 * libm::exp(-taub * libm::pow(m, ab));
    let diffuse = e0 * libm::exp(-taud * libm::pow(m, ad));
    let (ring, band) = brighter(beam, diffuse, up, m);
    Sky {
        beam,
        diffuse,
        ring,
        band,
    }
}

/// How much brighter the sky is round the sun and at the horizon.
fn brighter(beam: f64, diffuse: f64, up: f64, mass: f64) -> (f64, f64) {
    /// The clearness up to which a row holds, and its six numbers.
    const ROWS: [(f64, [f64; 6]); 8] = [
        (
            1.065,
            [
                -0.0083117, 0.5877285, -0.0620636, -0.0596012, 0.0721249, -0.0220216,
            ],
        ),
        (
            1.23,
            [
                0.1299457, 0.6825954, -0.1513752, -0.0189325, 0.0659650, -0.0288748,
            ],
        ),
        (
            1.5,
            [
                0.3296958, 0.4868735, -0.2210958, 0.0554140, -0.0639588, -0.0260542,
            ],
        ),
        (
            1.95,
            [
                0.5682053, 0.1874525, -0.2951290, 0.1088631, -0.1519229, -0.0139754,
            ],
        ),
        (
            2.8,
            [
                0.8730280, -0.3920403, -0.3616149, 0.2255647, -0.4620442, 0.0012448,
            ],
        ),
        (
            4.5,
            [
                1.1326077, -1.2367284, -0.4118494, 0.2877813, -0.8230357, 0.0558651,
            ],
        ),
        (
            6.2,
            [
                1.0601591, -1.5999137, -0.3589221, 0.2642124, -1.1272340, 0.1310694,
            ],
        ),
        (
            f64::INFINITY,
            [
                0.6777470, -0.3272588, -0.2504286, 0.1561313, -1.3765031, 0.2506212,
            ],
        ),
    ];
    if diffuse <= 0.0 {
        return (0.0, 0.0);
    }
    let z = libm::acos(up.clamp(-1.0, 1.0));
    let k = 1.041 * z * z * z;
    let clear = ((diffuse + beam) / diffuse + k) / (1.0 + k);
    let bright = diffuse * mass / 1353.0;
    let row = ROWS.iter().find(|r| clear <= r.0).unwrap_or(&ROWS[7]).1;
    let of = |a: f64, b: f64, c: f64| a + b * bright + c * z;
    (
        of(row[0], row[1], row[2]).max(0.0),
        of(row[3], row[4], row[5]),
    )
}

/// How a face looks at the sky, and what stands before it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Facing {
    /// The normal out of it: east, north, up.
    pub out: [f64; 3],
    /// How much of the light of the whole sky gets past what stands before it.
    pub dome: f64,
    /// The same of the horizon.
    pub horizon: f64,
}

/// The light on a face, W/m².
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Light {
    /// Straight from the sun and from round it, where nothing stands in the way.
    pub beam: f64,
    /// From the rest of the sky and from the ground, past what stands in the way.
    pub diffuse: f64,
    /// The cosine of the angle at which the beam comes, from square to the face.
    pub slant: f64,
}

/// What falls on a face from a clear sky with the sun at `sun`, the ground giving back the share
/// `ground` of what falls on it.
pub fn light(sky: &Sky, sun: [f64; 3], f: &Facing, ground: f64) -> Light {
    if sun[2] <= 0.0 {
        return Light::default();
    }
    let slant = (0..3).map(|i| sun[i] * f.out[i]).sum::<f64>().max(0.0);
    let up = f.out[2].clamp(-1.0, 1.0);
    let sees = (1.0 + up) / 2.0;
    let edge = (1.0 - up * up).max(0.0).sqrt();
    let round_sun = sky.diffuse * sky.ring * slant / sun[2].max(0.087);
    let dome = sky.diffuse * (1.0 - sky.ring) * sees * f.dome;
    let band = sky.diffuse * sky.band * edge * f.horizon;
    let level = sky.beam * sun[2] + sky.diffuse;
    Light {
        beam: sky.beam * slant + round_sun,
        diffuse: (dome + band).max(0.0) + ground * level * (1.0 - sees),
        slant,
    }
}

/// How warm a clear sky looks, °C, when the air is `t_c` and its damp settles at `dew_c`.
pub fn sky_c(t_c: f64, dew_c: f64) -> f64 {
    let gives = 0.787 + 0.764 * libm::log((dew_c + KELVIN) / 273.0);
    libm::sqrt(libm::sqrt(gives)) * (t_c + KELVIN) - KELVIN
}

#[cfg(test)]
mod tests {
    use super::*;

    const PHUKET: Place = Place {
        lat_deg: 8.1,
        lon_deg: 98.3,
        zone_h: 7.0,
    };

    #[test]
    fn the_sun_goes_round() {
        // In April the sun of Phuket is north of the zenith at noon, and noon is late: the clock
        // is that of a meridian farther east.
        let day =
            |month: u32| (0..1440).map(move |m: i32| (m, sun(&PHUKET, month, f64::from(m) / 60.0)));
        let top = |month: u32| day(month).max_by(|a, b| a.1[2].total_cmp(&b.1[2])).unwrap();
        let (m, s) = top(4);
        assert!(s[1] > 0.0 && s[2] > 0.99, "{s:?}");
        assert!((m - 745).abs() < 3, "{m}");
        // In December it stands in the south, 58 degrees high.
        let (_, s) = top(12);
        assert!(s[1] < 0.0 && (libm::asin(s[2]) / DEG - 58.5).abs() < 0.2);
        // It rises in the east and goes down in the west.
        assert!(sun(&PHUKET, 9, 7.0)[0] > 0.9 && sun(&PHUKET, 9, 18.0)[0] < -0.9);
        for (_, s) in day(6) {
            let size = s.iter().map(|v| v * v).sum::<f64>();
            assert!((size - 1.0).abs() < 1e-12);
        }
    }

    /// The ways of the sun by the clock, minutes: what the almanac gives for the days of design.
    #[test]
    fn the_sun_is_ahead_of_the_clock_and_behind() {
        let of_almanac = [
            -11.2, -13.7, -7.2, 1.3, 3.4, -1.8, -6.5, -3.1, 6.9, 15.3, 14.1, 2.0,
        ];
        for (month, minutes) in (1..).zip(of_almanac) {
            let (_, ahead) = season(month);
            assert!(
                (ahead * 60.0 - minutes).abs() < 0.4,
                "{month}: {}",
                ahead * 60.0
            );
        }
    }

    #[test]
    fn a_clear_sky_gives_what_it_does() {
        let up = libm::sin(60.0 * DEG);
        let s = clear(4, 0.5, 2.0, Tau::Of2009, up);
        assert!(
            (600.0..900.0).contains(&s.beam) && (100.0..250.0).contains(&s.diffuse),
            "{s:?}"
        );
        assert_eq!(clear(4, 0.5, 2.0, Tau::Of2009, -0.1), Sky::default());
        // The sky is brightest round the sun: a face turned to it gets more than its share.
        let to = [libm::cos(60.0 * DEG), 0.0, up];
        let level = Facing {
            out: [0.0, 0.0, 1.0],
            dome: 1.0,
            horizon: 1.0,
        };
        let l = light(&s, to, &level, 0.2);
        let whole = s.beam * up + s.diffuse;
        assert!((l.beam + l.diffuse - whole).abs() < 1e-9, "{l:?} {whole}");
        let turned = Facing { out: to, ..level };
        assert!(light(&s, to, &turned, 0.0).beam > s.beam);
        let shut = Facing {
            dome: 0.0,
            horizon: 0.0,
            ..level
        };
        assert_eq!(light(&s, to, &shut, 0.0).diffuse, 0.0);
    }

    #[test]
    fn a_damp_sky_is_warmer() {
        // The example of the reference of EnergyPlus: 20 degrees with a dew point of 10.
        assert!(
            (sky_c(20.0, 10.0) - 5.4).abs() < 0.2,
            "{}",
            sky_c(20.0, 10.0)
        );
        assert!(sky_c(32.0, 25.0) > sky_c(32.0, 10.0));
    }
}
