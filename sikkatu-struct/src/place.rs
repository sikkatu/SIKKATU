// SPDX-License-Identifier: AGPL-3.0-or-later
//! Where the house stands: whose concrete, steel and piles it is built of
//! (`data/countries/`).
//!
//! The first of these that speaks: the country the user named
//! (`design_settings.country`); the coordinates of a borehole or of the plot; tables of
//! piles in tons in the site investigation report, which laboratories of Thailand print;
//! the language of the project. Else, or for a country without data, the square piles of
//! GOST 19804: their sizes are common, and the answer says that a local catalogue is
//! wanted.

use serde::Serialize;
use sikkatu_model::{Hemisphere, Lang, Project, Snow};
use sikkatu_norms::country::{countries, country, Country};

/// The catalogue where the country has none of its own.
const COMMON: &str = "ru";

/// What said where the house stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FoundBy {
    Asked,
    Coordinates,
    Report,
    Language,
    Nothing,
}

/// The country of a project.
#[derive(Clone, Debug)]
pub struct Place {
    /// Two lower case letters; the files of the project with its materials bear them.
    pub code: Option<String>,
    pub by: FoundBy,
    pub country: &'static Country,
    /// The country has data of its own.
    pub known: bool,
}

/// The rough latitude and longitude of the plot from its UTM metres: a third of a degree
/// and half a zone do not matter for a country.
fn of_plot(p: &Project) -> Option<(f64, f64)> {
    let o = &p.site.utm_origin.as_ref()?.value;
    let north = o.north_mm as f64 / 1000.0;
    let north = match o.hemisphere {
        Hemisphere::N => north,
        Hemisphere::S => north - 10_000_000.0,
    };
    let middle = f64::from(o.zone) * 6.0 - 183.0;
    let east = (o.east_mm as f64 / 1000.0 - 500_000.0) / 111_000.0;
    Some((north / 110_900.0, middle + east))
}

/// The country of the project `p`.
pub fn place_of(p: &Project) -> Place {
    let found = |code: &str, by: FoundBy| Place {
        code: Some(code.to_string()),
        by,
        known: country(code).is_some(),
        country: country(code).unwrap_or_else(common),
    };
    if let Some(c) = &p.design_settings.country {
        return found(c, FoundBy::Asked);
    }
    let hole = p
        .geology
        .boreholes
        .iter()
        .find_map(|b| Some((b.lat?.0, b.lon?.0)));
    if let Some((lat, lon)) = hole.or_else(|| of_plot(p)) {
        if let Some(c) = countries().iter().find(|c| c.holds(lat, lon)) {
            return found(&c.code, FoundBy::Coordinates);
        }
        // Somewhere the data do not cover: the language says nothing against it.
        return Place {
            code: None,
            by: FoundBy::Coordinates,
            known: false,
            country: common(),
        };
    }
    if !p.geology.piles.is_empty() {
        return found("th", FoundBy::Report);
    }
    match p.brief.lang {
        Some(Lang::Ru) => found("ru", FoundBy::Language),
        Some(Lang::Th) => found("th", FoundBy::Language),
        Some(Lang::ZhCn) => found("cn", FoundBy::Language),
        Some(Lang::EsMx) => found("mx", FoundBy::Language),
        _ => Place {
            code: None,
            by: FoundBy::Nothing,
            known: false,
            country: common(),
        },
    }
}

/// What is known of the snow of a place (PR 4.3).
#[derive(Clone, Debug, PartialEq)]
pub enum SnowHere {
    /// The user said it (`site.snow`).
    Said(Snow),
    /// None falls in the country.
    None,
    /// Nobody has said it, and the country does not either.
    Unknown,
}

impl SnowHere {
    /// The weight of snow on the ground, kPa.
    pub fn ground_kpa(&self) -> Option<f64> {
        match self {
            SnowHere::Said(s) => Some(s.ground_kpa.0),
            SnowHere::None => Some(0.0),
            SnowHere::Unknown => None,
        }
    }
}

/// The snow a house of the project `p` has to bear: what the user has said, else that none
/// falls in its country, by whatever the country is known ([`place_of`]); where it is only
/// guessed by the language, the answer of `struct.derive` asks whether it is right.
pub fn snow_of(p: &Project) -> SnowHere {
    if let Some(s) = &p.site.snow {
        return SnowHere::Said(s.value.clone());
    }
    let place = place_of(p);
    match place.known && place.country.snow_free {
        true => SnowHere::None,
        false => SnowHere::Unknown,
    }
}

fn common() -> &'static Country {
    country(COMMON).expect("data/countries has the common catalogue")
}

#[cfg(test)]
mod tests {
    use super::*;
    use sikkatu_model::{Fact, Source, UtmOrigin};

    #[test]
    fn a_house_is_built_of_what_its_country_sells() {
        let text = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../tests/fixtures/house-a/project.json"
        ))
        .unwrap();
        let mut p = sikkatu_model::from_json_str(&text).unwrap();
        let of = |p: &Project| {
            let x = place_of(p);
            (x.code.clone(), x.by, x.country.code.clone(), x.known)
        };
        let th = |by| (Some("th".to_string()), by, "th".to_string(), true);
        // The plot has UTM metres in Thailand; the language is Russian.
        p.brief.lang = Some(Lang::Ru);
        assert_eq!(of(&p), th(FoundBy::Coordinates));
        // Moscow.
        let at = |zone, east_m: i64, north_m: i64| {
            let source = Source::Assumption {
                reason: "test".into(),
            };
            Some(Fact::new(
                UtmOrigin {
                    zone,
                    hemisphere: Hemisphere::N,
                    east_mm: east_m * 1000,
                    north_mm: north_m * 1000,
                    grid_angle_deg: Default::default(),
                },
                source,
            ))
        };
        let holes = std::mem::take(&mut p.geology.boreholes);
        p.site.utm_origin = at(37, 413_000, 6_180_000);
        assert_eq!(of(&p).2, "ru");
        assert_eq!(of(&p).1, FoundBy::Coordinates);
        // Mexico City has no data: the common piles, and the code only when asked for.
        p.site.utm_origin = at(14, 486_000, 2_148_000);
        assert_eq!(of(&p), (None, FoundBy::Coordinates, "ru".into(), false));
        p.design_settings.country = Some("mx".into());
        let mx = (
            Some("mx".to_string()),
            FoundBy::Asked,
            "ru".to_string(),
            false,
        );
        assert_eq!(of(&p), mx);
        p.design_settings.country = None;
        // No place: the tables of the report, then the language.
        p.site.utm_origin = None;
        p.geology.boreholes = holes;
        for b in &mut p.geology.boreholes {
            (b.lat, b.lon) = (None, None);
        }
        assert_eq!(of(&p), th(FoundBy::Report));
        p.geology.piles.clear();
        assert_eq!(of(&p).1, FoundBy::Language);
        p.brief.lang = Some(Lang::En);
        assert_eq!(of(&p), (None, FoundBy::Nothing, "ru".into(), false));
    }
}
