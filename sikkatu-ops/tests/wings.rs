// SPDX-License-Identifier: AGPL-3.0-or-later
//! `roof.run` over houses of two wings of any proportions, under the roofs the generator itself
//! puts over them (PR 5.7): a wing wider than it is long, one that goes out by little more than a
//! metre, both all but as wide as each other, a gentler band along the eaves where nobody has said
//! how wide. What there is a frame for the check finds nothing wrong in; else it is said why not.

use std::path::Path;

use serde_json::{json, Value};
use sikkatu_model::{
    from_json_str, Deg, EdgeWish, Fact, GrdId, GridAxis, GridDir, Level, LvlId, Mm, Project, Real,
    RoofWish, RoofWishKind, RoomKind, Snow, Source, Space, SpcId, WalId, Wall, WtpId, Xy,
};
use sikkatu_ops::{dispatch, Actor, Call, Channel, Env, Store};
use sikkatu_plan::roof::place_outline;
use sikkatu_struct::{derive, place_of};

/// A house of one storey along `ring`, its columns on the lines `on` or no farther apart than 5 m,
/// under a roof of `deg` degrees by the generator, with a gentler band or without, and so much
/// snow, kPa.
struct House {
    ring: Vec<(i64, i64)>,
    on: Option<[Vec<i64>; 2]>,
    kind: RoofWishKind,
    deg: f64,
    band: bool,
    snow: f64,
}

/// An L whose wings are `a` and `b` wide and go `out` beyond each other along x and along y.
fn ell([a, b]: [i64; 2], out: [i64; 2], kind: RoofWishKind, deg: f64) -> House {
    let (w, d) = (b + out[0], a + out[1]);
    House {
        ring: vec![(0, 0), (w, 0), (w, a), (b, a), (b, d), (0, d)],
        on: None,
        kind,
        deg,
        band: false,
        snow: 1.0,
    }
}

impl House {
    fn under(self, snow: f64) -> House {
        House { snow, ..self }
    }

    fn with_a_band(self) -> House {
        House { band: true, ..self }
    }

    /// The same with its right side on the left, or upside down, or both.
    fn turned(self, right: bool, over: bool) -> House {
        let most = |of: fn(&(i64, i64)) -> i64| self.ring.iter().map(of).max().unwrap();
        let (w, d) = (most(|q| q.0), most(|q| q.1));
        let x = |v: i64| if right { w - v } else { v };
        let y = |v: i64| if over { d - v } else { v };
        let mut ring: Vec<_> = self.ring.iter().map(|q| (x(q.0), y(q.1))).collect();
        if right != over {
            ring.reverse();
        }
        House { ring, ..self }
    }

    fn on(self, xs: &[i64], ys: &[i64]) -> House {
        House {
            on: Some([xs.to_vec(), ys.to_vec()]),
            ..self
        }
    }

    fn project(&self) -> Project {
        let path = "../tests/fixtures/house-a/project.json";
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
        let mut p = from_json_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        (p.structure, p.arch) = Default::default();
        p.lib.sections.clear();
        p.brief.program.clear();
        for of in ["lvl", "grd", "wal", "spc", "rof"] {
            p.meta.next_id.insert(of.into(), 100);
        }
        let said = || Source::File {
            file: "inputs/brief.json".into(),
            pointer: "/roof".into(),
        };
        // A plot of as many sides as before, far from the eaves.
        let plot = [(-20, -20), (40, -20), (40, 40), (-20, 40)];
        let plot = plot.map(|q| Xy::new(q.0 * 1_000, q.1 * 1_000));
        p.site.boundary = Some(Fact::new(plot.to_vec(), said()));
        let mut wish = RoofWish::of(self.kind);
        wish.slope_deg = Some(Deg(self.deg));
        wish.edge = self.band.then(EdgeWish::default);
        p.brief.roof = Some(Fact::new(wish, said()));
        let snow = Snow {
            ground_kpa: Real(self.snow),
            region: None,
        };
        p.site.snow = Some(Fact::new(snow, said()));
        const HIGH: Mm = Mm(3_000);
        p.levels = vec![Level {
            id: LvlId::new(1),
            name: "1".into(),
            elevation_mm: Mm(0),
            height_mm: HIGH,
            origin: None,
        }];
        // Along every wall, and between two of them no farther than 5 m.
        let lines = |of: fn(&(i64, i64)) -> i64| {
            let mut at: Vec<i64> = self.ring.iter().map(of).collect();
            at.sort_unstable();
            at.dedup();
            let last = at[at.len() - 1];
            let part = |w: &[i64]| {
                let (a, n) = (w[0], (w[1] - w[0] + 4_999) / 5_000);
                let step = (w[1] - a) / n;
                (0..n).map(move |i| a + i * step).collect::<Vec<_>>()
            };
            let mut out: Vec<i64> = at.windows(2).flat_map(part).collect();
            out.push(last);
            out
        };
        let evenly = || [lines(|q| q.0), lines(|q| q.1)];
        let [xs, ys] = self.on.clone().unwrap_or_else(evenly);
        p.grid.clear();
        let (w, d) = (xs[xs.len() - 1], ys[ys.len() - 1]);
        for (dir, at, to) in [(GridDir::X, xs, d), (GridDir::Y, ys, w)] {
            for (i, pos) in at.into_iter().enumerate() {
                p.grid.push(GridAxis {
                    id: GrdId::new(p.grid.len() as u64 + 1),
                    label: format!("{dir:?}{i}"),
                    dir,
                    pos_mm: Mm(pos),
                    from_mm: Mm(0),
                    to_mm: Mm(to),
                    origin: None,
                });
            }
        }
        let contour: Vec<Xy> = self.ring.iter().map(|q| Xy::new(q.0, q.1)).collect();
        for (i, a) in contour.iter().enumerate() {
            p.arch.walls.push(Wall {
                id: WalId::new(i as u64 + 1),
                level: LvlId::new(1),
                a: *a,
                b: contour[(i + 1) % contour.len()],
                wall_type: WtpId::new(1),
                height_mm: HIGH,
                height_b_mm: None,
                bends: Vec::new(),
                external: true,
                load_bearing: false,
                origin: None,
            });
        }
        p.arch.spaces.push(Space {
            id: SpcId::new(1),
            level: LvlId::new(1),
            kind: RoomKind::Living,
            name: "room".into(),
            contour: contour.clone(),
            net_area_m2: Real(1.0),
            open_sides: Default::default(),
            open_sky: None,
            origin: None,
        });
        p.arch.roofs = vec![place_outline(&p, &contour).unwrap().roof];
        p.meta.next_id.insert("rof".into(), 101);
        derive(&p, place_of(&p).country, 1).unwrap().0
    }

    /// What `roof.run` answers for rafters of `material`, or the reason why there are none.
    fn run(&self, material: Value) -> Result<Value, String> {
        self.run_in(tempfile::tempdir().unwrap().path(), material)
    }

    fn run_in(&self, dir: &Path, material: Value) -> Result<Value, String> {
        Store::create(dir, &self.project()).unwrap();
        let mut c = Call::new("roof.run");
        c.args = json!({"material": material, "wind_kpa": 0.38});
        c.project = Some(dir.display().to_string());
        c.reason = Some("test".into());
        let r = dispatch(&c, &Env::new(Actor::User, Channel::Cli));
        let why = |e: &sikkatu_ops::CallError| e.data["reason"].as_str().unwrap_or("").to_string();
        r.result
            .ok_or_else(|| r.error.as_ref().map_or(String::new(), why))
    }

    /// What of the sheets with its rafters one cannot read.
    fn unread(&self, material: Value) -> Vec<String> {
        let dir = tempfile::tempdir().unwrap();
        if let Err(why) = self.run_in(dir.path(), material) {
            return vec![why];
        }
        let run = std::fs::read_dir(dir.path().join("runs")).unwrap().next();
        let sheets = std::fs::read_dir(run.unwrap().unwrap().path()).unwrap();
        let sheets = sheets.map(|f| f.unwrap().path());
        let sheets: Vec<_> = sheets
            .filter(|f| f.extension().is_some_and(|e| e == "dxf"))
            .collect();
        assert!(sheets.len() > 10, "{}", sheets.len());
        let faults = |f: std::path::PathBuf| {
            let name = f.file_name().unwrap().to_string_lossy().to_string();
            let own = sikkatu_docs::legible::faults(&std::fs::read(&f).unwrap());
            own.into_iter().map(move |v| format!("{name}: {v}"))
        };
        sheets.into_iter().flat_map(faults).collect()
    }
}

use RoofWishKind::{Gable, Hip};

/// Those that had something wrong with them once, and what each of them is.
#[test]
fn nothing_is_wrong_with_what_is_worked_out() {
    let all = [
        // A valley far down a slope, with few short rafters.
        ell([8_700, 4_700], [1_900, 3_500], Gable, 36.0).under(0.0),
        // Wings that go out by less than half of their width: a ridge as short as a hand.
        ell([7_500, 8_800], [3_500, 1_400], Gable, 29.0).under(1.5),
        ell([7_600, 6_800], [2_900, 1_200], Gable, 24.0),
        ell([8_800, 8_400], [2_100, 2_500], Hip, 24.0),
        ell([5_000, 8_200], [2_800, 2_200], Hip, 26.0),
        // A part as long as it is wide, whose four slopes end in one point.
        ell([5_800, 8_200], [1_200, 2_400], Hip, 39.0),
        // Narrow ends of slopes with no rafter on them.
        ell([6_100, 4_700], [1_600, 1_400], Hip, 31.0)
            .under(0.0)
            .with_a_band(),
        // A band of its own width.
        ell([6_600, 5_500], [2_300, 2_400], Gable, 34.0)
            .under(0.0)
            .with_a_band(),
        ell([4_600, 5_400], [2_900, 4_100], Gable, 24.0)
            .under(0.0)
            .with_a_band(),
        ell([5_500, 5_000], [5_500, 5_200], Gable, 34.0).with_a_band(),
        // A post of a purlin over the end of a beam that lies on the walls.
        ell([7_500, 8_900], [2_000, 4_100], Hip, 33.0)
            .turned(false, true)
            .on(&[0, 4_600, 8_900, 10_900], &[0, 4_100, 8_400, 11_600]),
        // A purlin right by the plates at the top of the valley.
        ell([8_600, 8_000], [3_400, 2_600], Hip, 27.0)
            .under(1.5)
            .on(&[0, 3_400, 8_000, 11_400], &[0, 3_900, 8_600, 11_200]),
        // The rafter by the foot of the valley and the next one, that begins above the bend.
        ell([6_500, 4_500], [4_100, 2_800], Hip, 38.0)
            .under(0.0)
            .with_a_band()
            .on(&[0, 4_500, 8_600], &[0, 2_600, 6_500, 9_300]),
        // One beam near both ends of a short ridge.
        ell([4_600, 8_200], [4_700, 2_500], Hip, 18.0)
            .under(1.5)
            .on(&[0, 4_000, 8_200, 12_900], &[0, 4_600, 7_100]),
    ];
    let (mut of_timber, mut wrong) = (0, Vec::new());
    for (i, h) in all.iter().enumerate() {
        for material in ["steel", "timber"] {
            match h.run(json!(material)) {
                Ok(a) => {
                    if a["issues"] != json!([]) {
                        wrong.push(format!("{i} of {material}: {}", a["issues"]));
                    }
                    assert_eq!(a["summary"]["valleys"]["count"], 1, "{i} of {material}");
                    of_timber += u32::from(material == "timber");
                }
                Err(why) => {
                    assert_eq!((material, &*why), ("timber", "roof-too-weak"), "{i}");
                }
            }
        }
    }
    assert_eq!(wrong, Vec::<String>::new());
    assert!(of_timber >= 6, "{of_timber}");
}

/// Those whose sheets could not be read once, and what was wrong there.
#[test]
fn their_sheets_can_be_read() {
    let all = [
        // A joint told beyond the frame of the sheet: it has no other place clear of all lines.
        (
            "timber",
            ell([5_500, 6_100], [1_300, 4_300], Gable, 28.0)
                .turned(true, true)
                .on(&[0, 1_300, 4_300, 7_400], &[0, 4_300, 6_500, 9_800]),
        ),
        // The size of the eaves in a section by a rafter that ends askew at the valley.
        (
            "steel",
            ell([7_400, 5_200], [5_000, 4_100], Hip, 20.0)
                .under(2.1)
                .turned(false, true)
                .on(
                    &[0, 3_200, 5_200, 8_300, 10_200],
                    &[0, 4_100, 8_100, 11_500],
                ),
        ),
        // A beam under a post beside the place where a rafter bends.
        (
            "timber",
            ell([8_700, 5_100], [5_900, 5_200], Hip, 18.0)
                .under(0.0)
                .with_a_band()
                .on(
                    &[0, 2_000, 5_100, 7_500, 11_000],
                    &[0, 4_000, 8_700, 11_000, 13_900],
                ),
        ),
        // A section across one ridge right along the beam of the other.
        (
            "steel",
            ell([6_300, 6_600], [5_900, 1_700], Gable, 31.0)
                .under(0.0)
                .with_a_band()
                .turned(true, false)
                .on(&[0, 3_100, 5_900, 9_400, 12_500], &[0, 2_600, 6_300, 8_000]),
        ),
        // A rafter whose shoe is on its far side.
        (
            "steel",
            ell([8_800, 7_400], [5_300, 1_700], Hip, 24.0)
                .under(2.1)
                .with_a_band()
                .turned(false, true)
                .on(
                    &[0, 4_000, 7_400, 10_000, 12_700],
                    &[0, 1_700, 5_900, 10_500],
                ),
        ),
    ];
    let unread = |(material, h): &(&str, House)| h.unread(json!(material));
    let all: Vec<Vec<String>> = all.iter().map(unread).collect();
    assert_eq!(all, vec![Vec::<String>::new(); 5]);
}

/// Two ridges side by side have no room for what joins them: of timber the plates, of steel, with
/// still less between them, the ridges themselves.
#[test]
fn wings_all_but_alike() {
    let of = |more: i64| ell([6_800, 6_800 + more], [4_700, 3_800], Gable, 18.0);
    assert_eq!(
        of(100).run(json!("timber")).unwrap_err(),
        "roof-wings-alike"
    );
    assert_eq!(of(100).run(json!("steel")).unwrap_err(), "roof-wings-alike");
    let steel = of(150).run(json!("steel")).unwrap();
    assert_eq!(steel["issues"], json!([]));
    for more in [0, 200] {
        let timber = of(more).run(json!("timber")).unwrap();
        assert_eq!(timber["issues"], json!([]), "{more}");
    }
}

/// Over more wings than two there are no rafters yet: a T, a U.
#[test]
fn more_wings_have_none_yet() {
    let t = [
        (0, 0),
        (12_000, 0),
        (12_000, 6_000),
        (8_500, 6_000),
        (8_500, 10_000),
        (3_500, 10_000),
        (3_500, 6_000),
        (0, 6_000),
    ];
    let u = [
        (0, 0),
        (15_000, 0),
        (15_000, 11_000),
        (10_000, 11_000),
        (10_000, 6_000),
        (5_000, 6_000),
        (5_000, 11_000),
        (0, 11_000),
    ];
    for ring in [t, u] {
        let h = House {
            ring: ring.to_vec(),
            ..ell([5_000; 2], [4_000; 2], Hip, 25.0)
        };
        assert_eq!(h.run(json!("steel")).unwrap_err(), "roof-shape", "{ring:?}");
    }
}
