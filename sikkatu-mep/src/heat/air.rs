// SPDX-License-Identifier: AGPL-3.0-or-later
//! Damp air: how much water it holds, where the water settles, what it weighs and what it takes
//! to cool it (Hyland and Wexler, 1983, for water; the rest is the mixture of two gases).

use super::sky::KELVIN;

/// The pressure of the vapour over water at a temperature, Pa.
pub fn full_pa(t_c: f64) -> f64 {
    let t = t_c + KELVIN;
    let by = -5.800_220_6e3 / t
        + 1.391_499_3
        + t * (-4.864_023_9e-2 + t * (4.176_476_8e-5 - t * 1.445_209_3e-8))
        + 6.545_967_3 * libm::log(t);
    libm::exp(by)
}

/// The most water air at a temperature holds, kg to a kg of dry air.
pub fn full(t_c: f64, pressure_pa: f64) -> f64 {
    let v = full_pa(t_c);
    0.621_945 * v / (pressure_pa - v)
}

/// The water in air of `t_c` whose wet bulb shows `wet_c`.
pub fn by_wet_bulb(t_c: f64, wet_c: f64, pressure_pa: f64) -> f64 {
    let most = full(wet_c, pressure_pa);
    let w = ((2501.0 - 2.326 * wet_c) * most - 1.006 * (t_c - wet_c))
        / (2501.0 + 1.86 * t_c - 4.186 * wet_c);
    w.max(1e-5)
}

/// The water in air of `t_c` with a relative humidity of `pct` per cent.
pub fn by_humidity(t_c: f64, pct: f64, pressure_pa: f64) -> f64 {
    let v = full_pa(t_c) * pct / 100.0;
    0.621_945 * v / (pressure_pa - v)
}

/// The relative humidity of air of `t_c` with this water in it, per cent, 100 at most.
pub fn humidity_pct(t_c: f64, w: f64, pressure_pa: f64) -> f64 {
    let v = pressure_pa * w / (0.621_945 + w);
    (100.0 * v / full_pa(t_c)).min(100.0)
}

/// Where the water begins to settle, °C.
pub fn dew_c(w: f64, pressure_pa: f64) -> f64 {
    let v = pressure_pa * w / (0.621_945 + w);
    let (mut lo, mut hi) = (-60.0, 80.0);
    for _ in 0..60 {
        let t = (lo + hi) / 2.0;
        if full_pa(t) < v {
            lo = t;
        } else {
            hi = t;
        }
    }
    (lo + hi) / 2.0
}

/// What a cubic metre weighs, the dry air of it, kg.
pub fn dry_kg_m3(t_c: f64, w: f64, pressure_pa: f64) -> f64 {
    pressure_pa / (287.042 * (t_c + KELVIN) * (1.0 + 1.607_858 * w))
}

/// What a kilogramme of dry air with its water takes to warm by a degree, J.
pub fn warms_j(w: f64) -> f64 {
    1006.0 + 1860.0 * w
}

/// What it takes to turn a kilogramme of the water in a room of `t_c` out of the air, J.
pub fn settles_j(t_c: f64) -> f64 {
    2_501_000.0 + 1860.0 * t_c
}

/// The pressure of the air so high over the sea, Pa.
pub fn at_height_pa(m: f64) -> f64 {
    101_325.0 * libm::pow(1.0 - 2.255_77e-5 * m, 5.2559)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn damp_air_is_what_the_tables_say() {
        let p = 101_325.0;
        // Steam tables: 2.339 kPa at 20 degrees, 7.384 at 40.
        assert!((full_pa(20.0) - 2339.0).abs() < 2.0 && (full_pa(40.0) - 7384.0).abs() < 5.0);
        // 24 degrees and half full: 9.3 g of water, dew at 12.9.
        let w = by_humidity(24.0, 50.0, p);
        assert!(
            (w - 0.0093).abs() < 1e-4 && (dew_c(w, p) - 12.95).abs() < 0.1,
            "{w}"
        );
        assert!((humidity_pct(24.0, w, p) - 50.0).abs() < 1e-6);
        // A wet bulb as warm as the air: it is full.
        assert!((by_wet_bulb(27.0, 27.0, p) - full(27.0, p)).abs() < 1e-12);
        // 35 degrees with a wet bulb of 27: 19.3 g and 53 per cent.
        let w = by_wet_bulb(35.0, 27.0, p);
        assert!((w - 0.0193).abs() < 2e-4, "{w}");
        assert!((humidity_pct(35.0, w, p) - 54.0).abs() < 1.5);
        assert!((dry_kg_m3(20.0, 0.0, p) - 1.204).abs() < 0.001);
        assert!((at_height_pa(1500.0) - 84_556.0).abs() < 30.0);
    }
}
