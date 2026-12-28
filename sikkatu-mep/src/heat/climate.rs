// SPDX-License-Identifier: AGPL-3.0-or-later
//! The hottest days of a place, from the file of the weather station nearest to it.
//!
//! Climate.OneBuilding.Org keeps such a file for some seventeen thousand stations of the world:
//! a zip with the days of design of every month (`.ddy`) and with a year by the hour (`.epw`).
//! Of the first come the hot days, where the air is as warm as in two hours of a hundred, and
//! the damp ones, where its wet bulb is; both are reckoned, for in a damp country the second
//! can ask for more. Of the other one come the ground and the mean of the year.
//!
//! The list of the stations has a place on the map and an address for each: [`nearest`] finds
//! the ones near a plot. The files themselves are fetched by whoever has the internet; nothing
//! of them is kept in the program.

use std::io::{Cursor, Read};

use serde::{Deserialize, Serialize};

use super::sky::{Place, Tau};

/// What the file of a project is called, within its folder.
pub const FILE: &str = "inputs/local/climate.json";

/// Two kinds of hottest days.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DayKind {
    /// The air is as warm as it gets, its damp is what goes with that.
    Hot,
    /// The air is as damp as it gets, its warmth is what goes with that.
    Humid,
}

/// A day of design.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DesignDay {
    pub month: u32,
    pub kind: DayKind,
    /// The most the air has, °C, and how much less in the night, K.
    pub t_max_c: f64,
    pub range_k: f64,
    /// The wet bulb when it is warmest, °C.
    pub wet_c: f64,
    pub pressure_pa: f64,
    pub wind_m_s: f64,
    /// How deep the clear sky is for the beam of the sun and for its light.
    pub taub: f64,
    pub taud: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Station {
    pub name: String,
    pub country: String,
    pub wmo: String,
    pub lat_deg: f64,
    pub lon_deg: f64,
    pub height_m: f64,
    /// The hours of its clock before Greenwich.
    pub zone_h: f64,
}

/// Where the numbers are from: all of them stand in one file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct From {
    pub doc: String,
    /// The name of the file.
    pub edition: String,
    /// What the days of design were made of, as the file says it.
    pub clause: String,
    pub sha256: String,
}

/// The climate of a place, `inputs/local/climate.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Climate {
    pub station: Station,
    pub source: From,
    pub tau: Tau,
    /// So many hours of a hundred of the month are hotter, or damper.
    pub percent: f64,
    pub days: Vec<DesignDay>,
    /// The ground some two metres deep by the months, °C.
    pub ground_c: Option<[f64; 12]>,
    /// The mean of the year, °C.
    pub mean_c: f64,
}

/// What is wrong with a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Wrong {
    /// Neither a zip with the two files in it nor one of them.
    NotOne,
    /// The days of design of the months are not all there.
    NoDays,
    /// A number is not one, or one no place has.
    BadNumber,
}

impl Climate {
    pub fn place(&self) -> Place {
        Place {
            lat_deg: self.station.lat_deg,
            lon_deg: self.station.lon_deg,
            zone_h: self.station.zone_h,
        }
    }

    /// The ground under the house in a month, °C: as the file tells it, or the mean of the year.
    pub fn ground(&self, month: u32) -> f64 {
        let at = (month.clamp(1, 12) - 1) as usize;
        self.ground_c.map_or(self.mean_c, |g| g[at])
    }

    /// Reads the text of a project's file; its days are held to what a place can have.
    pub fn read(text: &str) -> Result<Climate, Wrong> {
        let c: Climate = serde_json::from_str(text).map_err(|_| Wrong::BadNumber)?;
        c.sound().then_some(c).ok_or(Wrong::BadNumber)
    }

    fn sound(&self) -> bool {
        let within = |v: f64, lo: f64, hi: f64| (lo..=hi).contains(&v);
        let day = |d: &DesignDay| {
            within(f64::from(d.month), 1.0, 12.0)
                && within(d.t_max_c, -30.0, 60.0)
                && within(d.range_k, 0.0, 35.0)
                && within(d.wet_c, -30.0, d.t_max_c)
                && within(d.pressure_pa, 50_000.0, 110_000.0)
                && within(d.wind_m_s, 0.0, 40.0)
                && within(d.taub, 0.05, 2.0)
                && within(d.taud, 0.5, 4.0)
        };
        within(self.station.lat_deg, -90.0, 90.0)
            && within(self.station.lon_deg, -180.0, 180.0)
            && within(self.station.zone_h, -14.0, 14.0)
            && within(self.mean_c, -40.0, 45.0)
            && !self.days.is_empty()
            && self.days.iter().all(day)
    }

    /// The climate in the file of a station: a zip as it is fetched, or its `.ddy` alone.
    pub fn of_file(name: &str, bytes: &[u8], sha256: &str) -> Result<Climate, Wrong> {
        let (ddy, epw) = texts(bytes)?;
        let tables = objects(&ddy);
        let of = |o: &&Vec<String>, kind: &str| o[0].eq_ignore_ascii_case(kind);
        let place = tables
            .iter()
            .find(|o| of(o, "Site:Location"))
            .ok_or(Wrong::NotOne)?;
        let mut days = Vec::new();
        let mut tau = Tau::Of2009;
        for o in tables.iter().filter(|o| of(o, "SizingPeriod:DesignDay")) {
            if let Some((d, set)) = design_day(o)? {
                tau = set;
                days.push(d);
            }
        }
        days.sort_by_key(|d| (d.month, d.kind));
        let whole = (1..=12).all(|m| {
            let of = |k: DayKind| days.iter().filter(|d| d.month == m && d.kind == k).count();
            of(DayKind::Hot) == 1 && of(DayKind::Humid) == 1
        });
        if !whole {
            return Err(Wrong::NoDays);
        }
        let head = epw.as_deref().map(Head::of).transpose()?;
        let mean = |k: DayKind| {
            let of = days.iter().filter(|d| d.kind == k);
            of.map(|d| d.t_max_c - d.range_k / 2.0).sum::<f64>() / 12.0
        };
        let c = Climate {
            station: match &head {
                Some(h) => h.station.clone(),
                None => Station {
                    name: place.get(1).cloned().unwrap_or_default(),
                    country: String::new(),
                    wmo: String::new(),
                    lat_deg: number(place, 2)?,
                    lon_deg: number(place, 3)?,
                    zone_h: number(place, 4)?,
                    height_m: number(place, 5)?,
                },
            },
            source: From {
                doc: "Climate.OneBuilding.Org, TMYx".into(),
                edition: name.into(),
                clause: head
                    .as_ref()
                    .map_or_else(|| "SizingPeriod:DesignDay".into(), |h| h.of.clone()),
                sha256: sha256.into(),
            },
            tau,
            percent: PERCENT,
            ground_c: head.as_ref().and_then(|h| h.ground_c),
            mean_c: head.map_or_else(|| mean(DayKind::Hot), |h| h.mean_c),
            days,
        };
        c.sound().then_some(c).ok_or(Wrong::BadNumber)
    }
}

/// Which of the days of the file are taken: hotter in so many hours of a hundred.
const PERCENT: f64 = 2.0;

/// The most the two texts may be: a year by the hour is under two megabytes.
const TEXT_MAX: u64 = 20 * 1024 * 1024;

/// The text of the days and that of the year in a zip; a text by itself is the days.
fn texts(bytes: &[u8]) -> Result<(String, Option<String>), Wrong> {
    let plain = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    if !bytes.starts_with(b"PK") {
        let text = plain(bytes);
        return match text.contains("SizingPeriod:DesignDay") {
            true => Ok((text, None)),
            false => Err(Wrong::NotOne),
        };
    }
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| Wrong::NotOne)?;
    let mut read = |ending: &str| -> Option<String> {
        let names = zip.file_names().filter_map(Result::ok);
        let mut names = names.map(|n| n.to_string());
        let name = names.find(|n| n.to_lowercase().ends_with(ending))?;
        drop(names);
        let mut out = Vec::new();
        let file = zip.by_name(&name).ok()?;
        file.take(TEXT_MAX).read_to_end(&mut out).ok()?;
        Some(plain(&out))
    };
    let ddy = read(".ddy").ok_or(Wrong::NotOne)?;
    Ok((ddy, read(".epw")))
}

/// The objects of a text of EnergyPlus: words between commas up to a semicolon, a `!` begins a
/// remark.
fn objects(text: &str) -> Vec<Vec<String>> {
    let lines = text.lines().map(|l| l.split('!').next().unwrap_or(""));
    let bare: String = lines.flat_map(|l| [l, "\n"]).collect();
    bare.split(';')
        .map(|o| o.split(',').map(|w| w.trim().to_string()).collect())
        .filter(|o: &Vec<String>| !o[0].is_empty())
        .collect()
}

fn number(o: &[String], at: usize) -> Result<f64, Wrong> {
    let v = o
        .get(at)
        .and_then(|w| w.trim_end_matches('.').parse::<f64>().ok());
    v.filter(|v| v.is_finite()).ok_or(Wrong::BadNumber)
}

/// A day of the two kinds that are wanted; none for another one.
fn design_day(o: &[String]) -> Result<Option<(DesignDay, Tau)>, Wrong> {
    // Its name may have commas: what follows it is counted from the kind of the day.
    let kind = o
        .iter()
        .position(|w| w.eq_ignore_ascii_case("SummerDesignDay"));
    let Some(at) = kind.filter(|at| *at >= 4) else {
        return Ok(None);
    };
    let name = o[1..at - 2].join(",");
    let words: Vec<&str> = name.split_whitespace().collect();
    // "Dubai Intl AP January 2% Condns DB=>MCWB"
    let [.., share, _, by] = words[..] else {
        return Ok(None);
    };
    let kind = match (share, by) {
        ("2%", "DB=>MCWB") => DayKind::Hot,
        ("2%", "WB=>MCDB") => DayKind::Humid,
        _ => return Ok(None),
    };
    if !o
        .get(at + 5)
        .is_some_and(|w| w.eq_ignore_ascii_case("Wetbulb"))
    {
        return Err(Wrong::NoDays);
    }
    let of = |i: usize| number(o, at + i);
    let day = DesignDay {
        month: number(o, at - 2)? as u32,
        kind,
        t_max_c: of(1)?,
        range_k: of(2)?,
        wet_c: of(6)?,
        pressure_pa: of(11)?,
        wind_m_s: of(12)?,
        taub: of(20)?,
        taud: of(21)?,
    };
    let set = match o.get(at + 17).map(|w| w.to_lowercase()).as_deref() {
        Some("ashraetau2017") => Tau::Of2017,
        Some("ashraetau") => Tau::Of2009,
        _ => return Err(Wrong::NoDays),
    };
    Ok(Some((day, set)))
}

/// What a year by the hour says at its head, and the mean of it.
struct Head {
    station: Station,
    of: String,
    ground_c: Option<[f64; 12]>,
    mean_c: f64,
}

impl Head {
    fn of(text: &str) -> Result<Head, Wrong> {
        let row = |key: &str| -> Option<Vec<String>> {
            let l = text.lines().take(10).find(|l| l.starts_with(key))?;
            Some(l.split(',').map(|w| w.trim().to_string()).collect())
        };
        let l = row("LOCATION,").ok_or(Wrong::NotOne)?;
        let station = Station {
            name: l.get(1).cloned().unwrap_or_default(),
            country: l.get(3).cloned().unwrap_or_default(),
            wmo: l.get(5).cloned().unwrap_or_default(),
            lat_deg: number(&l, 6)?,
            lon_deg: number(&l, 7)?,
            zone_h: number(&l, 8)?,
            height_m: number(&l, 9)?,
        };
        let of = row("DESIGN CONDITIONS,").and_then(|d| d.get(2).cloned());
        let ground_c = row("GROUND TEMPERATURES,").and_then(|g| {
            // A depth and what the ground is, four words, then the twelve months.
            let depths = (2..g.len()).step_by(16).filter(|at| at + 16 <= g.len());
            let near = |at: &usize| number(&g, *at).map_or(f64::INFINITY, |d| (d - 2.0).abs());
            let at = depths.min_by(|a, b| near(a).total_cmp(&near(b)))?;
            let months: Vec<f64> = (0..12).map_while(|m| number(&g, at + 4 + m).ok()).collect();
            <[f64; 12]>::try_from(months).ok()
        });
        let (mut sum, mut hours) = (0.0, 0u32);
        for l in text.lines().skip(8) {
            let t = l
                .split(',')
                .nth(6)
                .and_then(|w| w.trim().parse::<f64>().ok());
            if let Some(t) = t.filter(|t| (-90.0..70.0).contains(t)) {
                sum += t;
                hours += 1;
            }
        }
        if hours < 8000 {
            return Err(Wrong::BadNumber);
        }
        Ok(Head {
            station,
            of: of.unwrap_or_else(|| "SizingPeriod:DesignDay".into()),
            ground_c,
            mean_c: (sum / f64::from(hours) * 100.0).round() / 100.0,
        })
    }
}

// ---------------------------------------------------------------- the lists of stations

/// A station of a list.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Near {
    pub name: String,
    /// How far it is, km.
    pub km: f64,
    /// Where its file is.
    pub url: String,
    /// How high it stands, m.
    pub height_m: f64,
}

/// How far two places are, km.
pub fn apart_km(a: [f64; 2], b: [f64; 2]) -> f64 {
    let rad = |v: f64| v.to_radians();
    let (dp, dl) = (rad(b[0] - a[0]) / 2.0, rad(b[1] - a[1]) / 2.0);
    let h = libm::sin(dp) * libm::sin(dp)
        + libm::cos(rad(a[0])) * libm::cos(rad(b[0])) * libm::sin(dl) * libm::sin(dl);
    2.0 * 6371.0 * libm::asin(h.sqrt().min(1.0))
}

#[derive(Deserialize)]
struct List {
    file: String,
    #[serde(default)]
    country: Option<String>,
    lat: [f64; 2],
    lon: [f64; 2],
}

/// `data/mep/climate.json`: the lists and how far a station may be.
#[derive(Deserialize)]
pub struct Lists {
    site: String,
    /// One nearer than this is near enough: no other list is asked for, km.
    pub near_km: f64,
    /// Beyond this the climate may be another one, km.
    pub far_km: f64,
    lists: Vec<List>,
}

/// Where the lists of stations are.
pub fn lists() -> &'static Lists {
    static L: std::sync::OnceLock<Lists> = std::sync::OnceLock::new();
    L.get_or_init(|| {
        serde_json::from_str(include_str!("../../../data/mep/climate.json"))
            .expect("data/mep/climate.json")
    })
}

impl Lists {
    /// The lists a plot may have its station in, the likeliest first: their addresses. That of
    /// its own country comes before all.
    pub fn of(&self, at: [f64; 2], country: Option<&str>) -> Vec<String> {
        let holds = |l: &&List| {
            let within = |v: f64, r: [f64; 2]| (r[0]..=r[1]).contains(&v);
            within(at[0], l.lat) && within(at[1], l.lon)
        };
        let own = |l: &&List| l.country.is_some() && l.country.as_deref() == country;
        let here: Vec<&List> = self.lists.iter().filter(holds).collect();
        let first = here.iter().copied().filter(own);
        let rest = here.iter().copied().filter(|l| l.country.is_none());
        let mut out: Vec<String> = Vec::new();
        for l in first.chain(rest) {
            let url = format!("{}{}", self.site, l.file);
            if !out.contains(&url) {
                out.push(url);
            }
        }
        out
    }
}

/// The stations of a list (KML) nearest to a place, `most` of them. One whose days of design come
/// from the single year of its file and not from long records is passed over.
pub fn nearest(kml: &str, at: [f64; 2], most: usize) -> Vec<Near> {
    let mut all: Vec<Near> = kml
        .split("<Placemark")
        .skip(1)
        .filter_map(|one| {
            let within = |a: &str, b: &str| {
                let from = one.find(a)? + a.len();
                let end = one[from..].find(b)? + from;
                Some(one[from..end].trim())
            };
            if one.contains("Design conditions from weather file") {
                return None;
            }
            let mut c = within("<coordinates>", "</coordinates>")?.split(',');
            let mut next = || c.next()?.trim().parse::<f64>().ok();
            let (lon, lat) = (next()?, next()?);
            let height_m = next().unwrap_or_default();
            let start = one.find("https://climate.onebuilding.org/")?;
            let end = one[start..].find(".zip")? + start + ".zip".len();
            let url = &one[start..end];
            // An address and nothing else.
            let plain = |c: char| c.is_ascii_alphanumeric() || "/:._-+%()'~".contains(c);
            url.chars().all(plain).then(|| Near {
                name: within("<name>", "</name>").unwrap_or_default().to_string(),
                km: apart_km(at, [lat, lon]),
                url: url.to_string(),
                height_m,
            })
        })
        .collect();
    all.sort_by(|a, b| a.km.total_cmp(&b.km).then_with(|| a.url.cmp(&b.url)));
    all.dedup_by(|b, a| a.url == b.url);
    all.truncate(most);
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    /// A file in the form of a station, with numbers of no place there is.
    fn ddy(solar: &str) -> String {
        let mut t = String::from(
            " ! made up\n Site:Location,\n  Nowhere AP, !- Location Name\n 8.5, !- Latitude\n 98.5,\n 7.00,\n 12.0; !- Elevation\n",
        );
        for m in 1..=12 {
            for (share, by, t_max, wet) in [
                (".4%", "DB=>MCWB", 36.0, 26.0),
                ("2%", "DB=>MCWB", 34.0 + f64::from(m) / 10.0, 25.0),
                ("2%", "WB=>MCDB", 31.0, 27.5),
                ("5%", "DB=>MCWB", 33.0, 25.0),
            ] {
                t += &format!(
                    " SizingPeriod:DesignDay,\n  Nowhere, AP January {share} Condns {by}, !- Name\n {m}, 21, SummerDesignDay,!- Day Type\n {t_max}, 8.0, DefaultMultipliers, , Wetbulb, {wet}, , , , , 101200., 3.5, 270, No, No, No, {solar}, , , 0.480, 2.100;\n",
                );
            }
        }
        t
    }

    fn epw() -> String {
        let mut t = String::from(
            "LOCATION,Nowhere AP,SRG,THA,Custom-123450,123450,8.50000,98.50000,7.0,12.0\n",
        );
        t += "DESIGN CONDITIONS,1,2025 Conditions of Nowhere,,Heating,1\nTYPICAL/EXTREME PERIODS,0\n";
        t += "GROUND TEMPERATURES,3,.5,,,,27,27,28,29,29,29,28,28,28,28,27,27,2,,,,27.5,27.6,27.7,27.8,27.9,28,28,28,28,28,27.9,27.8,4,,,,28,28,28,28,28,28,28,28,28,28,28,28\n";
        t += "HOLIDAYS/DAYLIGHT SAVINGS,No,0,0,0\nCOMMENTS 1,x\nCOMMENTS 2,y\nDATA PERIODS,1,1,Data,Sunday,1/1,12/31\n";
        for h in 0..8760 {
            let warm = if h % 24 < 12 { 26.0 } else { 30.0 };
            t += &format!("1994,1,1,{},60,?9,{warm},24.0,80\n", h % 24 + 1);
        }
        t
    }

    fn zipped(files: &[(&str, &str)]) -> Vec<u8> {
        let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, text) in files {
            let how = zip::write::SimpleFileOptions::default();
            z.start_file(*name, how).unwrap();
            z.write_all(text.as_bytes()).unwrap();
        }
        z.finish().unwrap().into_inner()
    }

    #[test]
    fn the_file_of_a_station_gives_its_days() {
        let bytes = zipped(&[
            ("THA_Nowhere.epw", &epw()),
            ("THA_Nowhere.ddy", &ddy("ASHRAETau2017")),
        ]);
        let c = Climate::of_file("THA_Nowhere.zip", &bytes, "00").unwrap();
        assert_eq!(
            (c.station.name.as_str(), c.station.wmo.as_str()),
            ("Nowhere AP", "123450")
        );
        assert_eq!(
            (c.station.lat_deg, c.station.zone_h, c.station.height_m),
            (8.5, 7.0, 12.0)
        );
        assert_eq!((c.days.len(), c.tau, c.mean_c), (24, Tau::Of2017, 28.0));
        assert_eq!(c.source.clause, "2025 Conditions of Nowhere");
        let april = &c.days[6];
        assert_eq!(
            (april.month, april.kind, april.t_max_c),
            (4, DayKind::Hot, 34.4)
        );
        assert_eq!(
            (april.range_k, april.wet_c, april.wind_m_s),
            (8.0, 25.0, 3.5)
        );
        assert_eq!(
            (april.taub, april.taud, april.pressure_pa),
            (0.48, 2.1, 101_200.0)
        );
        assert_eq!((c.days[7].kind, c.days[7].wet_c), (DayKind::Humid, 27.5));
        // Two metres deep, and not half a one.
        assert_eq!((c.ground(1), c.ground(6)), (27.5, 28.0));
        // It is written down and read again as it was.
        let text = serde_json::to_string(&c).unwrap();
        assert_eq!(Climate::read(&text).unwrap(), c);
        assert_eq!(
            Climate::read(&text.replace("34.4", "344")),
            Err(Wrong::BadNumber)
        );

        // The days alone, without the year.
        let alone = Climate::of_file("x.ddy", ddy("ASHRAETau").as_bytes(), "00").unwrap();
        assert_eq!((alone.tau, alone.ground_c), (Tau::Of2009, None));
        assert_eq!(
            (alone.station.lat_deg, alone.ground(3)),
            (8.5, alone.mean_c)
        );
    }

    #[test]
    fn another_file_is_told_from_it() {
        let of = |b: &[u8]| Climate::of_file("x", b, "00").unwrap_err();
        assert_eq!(of(b"<html>no such page</html>"), Wrong::NotOne);
        assert_eq!(of(b"PK\x03\x04 broken"), Wrong::NotOne);
        assert_eq!(of(&zipped(&[("a.txt", "x")])), Wrong::NotOne);
        let few: String = ddy("ASHRAETau").split_inclusive(';').take(30).collect();
        assert_eq!(of(few.as_bytes()), Wrong::NoDays);
        assert_eq!(of(ddy("ASHRAEClearSky").as_bytes()), Wrong::NoDays);
        assert_eq!(
            of(ddy("ASHRAETau").replace("34.3", "warm").as_bytes()),
            Wrong::BadNumber
        );
    }

    #[test]
    fn the_nearest_stations_come_first() {
        let mark = |name: &str, url: &str, at: &str, more: &str| {
            format!("<Placemark>\n<name>{name}</name>\n<description><![CDATA[<table>{more}<tr><td>URL {url}</td></tr></table>]]></description>\n<Point><coordinates>{at}</coordinates></Point></Placemark>\n")
        };
        let site = "https://climate.onebuilding.org/WMO_Region_2_Asia/THA_Thailand";
        let kml = [
            "<kml><Document>",
            &mark(
                "Far.AP",
                &format!("{site}/A.zip"),
                "100.90000,13.70000,4.0",
                "",
            ),
            &mark(
                "Phuket.Intl.AP",
                &format!("{site}/B.zip"),
                "98.31000,8.11000,25.0",
                "",
            ),
            &mark(
                "Young",
                &format!("{site}/C.zip"),
                "98.40000,8.20000,5.0",
                "<tr><td>Design conditions from weather file</td></tr>",
            ),
            &mark(
                "Other",
                "https://example.com/D.zip",
                "98.40000,8.20000,5.0",
                "",
            ),
            "</Document></kml>",
        ]
        .concat();
        let near = nearest(&kml, [8.3, 98.4], 5);
        let names: Vec<&str> = near.iter().map(|n| n.name.as_str()).collect();
        assert_eq!(names, ["Phuket.Intl.AP", "Far.AP"]);
        assert!(
            (near[0].km - 23.3).abs() < 0.5 && near[0].url.ends_with("/B.zip"),
            "{near:?}"
        );
        assert_eq!(
            (near[0].height_m, nearest(&kml, [8.3, 98.4], 1).len()),
            (25.0, 1)
        );
        assert!(nearest("<html></html>", [8.3, 98.4], 5).is_empty());
        // The lists: of Asia first for Thailand, of Russia for a plot there, one for every shore.
        let of = |lat: f64, lon: f64, c: Option<&str>| {
            let all = lists().of([lat, lon], c);
            let name = |u: &String| {
                u.rsplit('/')
                    .next()
                    .unwrap()
                    .split("_TMYx")
                    .next()
                    .unwrap()
                    .to_string()
            };
            all.iter().map(name).collect::<Vec<_>>()
        };
        assert_eq!(
            of(8.3, 98.4, Some("th"))[..2],
            ["Region2_Asia", "Region5_Southwest_Pacific"]
        );
        assert_eq!(of(55.75, 37.6, Some("ru"))[0], "Region2_Region6_Russia");
        assert_eq!(of(52.5, 13.4, None)[0], "Region6_Europe");
        assert_eq!(of(21.0, -89.6, Some("mx"))[1], "Region4_NA_CA_Caribbean");
        for (lat, lon) in [
            (-33.9, 151.2),
            (-34.6, -58.4),
            (-1.3, 36.8),
            (49.3, -123.1),
            (31.2, 121.5),
            (-6.2, 106.8),
            (21.3, -157.9),
        ] {
            assert!(!of(lat, lon, None).is_empty(), "{lat} {lon}");
        }
        // From Moscow to Saint Petersburg.
        assert!((apart_km([55.75, 37.62], [59.94, 30.31]) - 634.0).abs() < 3.0);
    }
}
