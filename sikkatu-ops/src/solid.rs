// SPDX-License-Identifier: AGPL-3.0-or-later
//! The house in three dimensions for a screen beside the conversation (PR 6.10): a program
//! that carries the core of SikkatuCAD (feature `cad-lib`) draws it from where the user looks,
//! quickly enough to be turned by a finger, and tells what he touches.
//!
//! What is drawn is what SikkatuCAD is given ([`crate::exchange::parcel`]): the same files, so
//! the same picture; only what the analysis has not looked at is said beside it and not over it
//! ([`crate::screen::house`]). They lie in a directory of this process, not in the project:
//! whoever only looks changes nothing. They are made anew when the project has changed, and the
//! core reads them once.
//!
//! The same core puts the sheets of a project on paper ([`Solids::print`], PR 6.9): one, or all of
//! them in one file.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use serde_json::{json, Value};
use sikkatu_docs::pdf::{for_print, joined};
use sikkatu_ifc::guid;
use sikkatu_model::loads_file::{MODEL_LOADS, VERSION};
use sikkatu_model::results_file::MODEL_RESULTS;
use sikkatu_model::units::poly;
use sikkatu_model::{sha256_hex, Level, Project, Side, Space, Xy};
use sikkatu_verify::cad::{ask, draw, let_go, print, Drawn, LIB_BUILT};
use sikkatu_verify::plan::roof_name;

use crate::call::CallError;
use crate::exchange::{covering, ids_seen, parcel, parsed, seen_as, together, Look, Parcel};
use crate::lang::{of_project, Scope};
use crate::ops::op_failed;
use crate::plan::as_if_applied;
use crate::rafters::roof_of;
use crate::runs::internal;
use crate::screen::{candidates, model_of, stamp};
use crate::sheets::{file_of, Sheets};

/// The operation that a refusal names: the one that has the same looks.
const OP: &str = "out.publish";
/// The files of so many houses are kept.
const HOUSES: usize = 3;
/// How far over the floor a storey is cut, to look into its rooms, metres.
const CUT: f64 = 1.4;
/// How the directory of a program is called that draws houses.
const OURS: &str = "sikkatu-house-";
/// How near a finger comes to what it means, pixels.
const NEAR: u32 = 12;

/// What a picture is asked to be of.
#[derive(Clone, Debug)]
pub struct Asked {
    /// A variant of the plan, by its run and its id: the house it would be. None is the house as
    /// it stands.
    pub variant: Option<(String, String)>,
    pub look: Look,
    /// The storey to look into, by its id; none is the house from outside.
    pub storey: Option<String>,
    /// Elements to stand out, by their ids.
    pub ids: Vec<String>,
    /// From where: `{eye, target, fov}` in metres of the model. None is from the side of the
    /// entrance.
    pub camera: Option<Value>,
    /// Pixels.
    pub size: (u32, u32),
    /// Without letters and numbers on it, as it is while it turns.
    pub plain: bool,
}

/// Whether this program can draw them.
pub fn can() -> bool {
    LIB_BUILT
}

/// The houses that are looked at.
pub struct Solids {
    /// Of this process alone; it goes with it.
    dir: PathBuf,
    kept: Mutex<Vec<Kept>>,
}

struct Kept {
    root: PathBuf,
    variant: Option<(String, String)>,
    stamp: String,
    model: Project,
    /// The storeys from the lowest up, as those who ask call them: the variants of a run have
    /// numbers of their own.
    storeys: Vec<String>,
    parcel: Parcel,
    /// The model of the house among its other files.
    file: PathBuf,
}

impl Default for Solids {
    fn default() -> Solids {
        // A name nobody can have taken before: others may write there too.
        let more = crate::random_uuid().map(|u| u.as_str().to_string());
        let name = format!("{OURS}{}-{}", std::process::id(), more.unwrap_or_default());
        Solids {
            dir: std::env::temp_dir().join(name),
            kept: Mutex::new(Vec::new()),
        }
    }
}

impl Drop for Solids {
    fn drop(&mut self) {
        self.clear();
    }
}

/// Lets go of what programs have left there that ended without a word.
fn sweep_left() {
    let left = |name: &str| -> Option<bool> {
        let pid = name.strip_prefix(OURS)?.split('-').next()?;
        Some(
            !Path::new("/proc")
                .join(pid.parse::<u32>().ok()?.to_string())
                .exists(),
        )
    };
    let all = fs::read_dir(std::env::temp_dir()).into_iter().flatten();
    for e in all.flatten() {
        if e.file_name().to_str().and_then(left) == Some(true) {
            let _ = fs::remove_dir_all(e.path());
        }
    }
}

impl Solids {
    /// Lets go of all of it.
    pub fn clear(&self) {
        self.kept.lock().unwrap_or_else(|e| e.into_inner()).clear();
        if fs::remove_dir_all(&self.dir).is_ok() {
            let_go();
        }
    }

    /// The picture `asked` of the project `root`.
    pub fn draw(&self, root: &Path, asked: &Asked) -> Result<Drawn, CallError> {
        let kept = self.kept(root, &asked.variant)?;
        let house = kept.last().expect("it was put there");
        let _lang = Scope::enter(of_project(&house.model));
        let request = house.request(asked)?;
        draw(&house.file, request).map_err(internal)
    }

    /// What is at the pixel `at` of the picture `asked`: the element with what lies on it and
    /// what the analysis says of it, or the room whose floor it is; null when nothing is there.
    pub fn touched(&self, root: &Path, asked: &Asked, at: (u32, u32)) -> Result<Value, CallError> {
        let kept = self.kept(root, &asked.variant)?;
        let house = kept.last().expect("it was put there");
        let mut request = house.request(asked)?;
        request["op"] = "pick".into();
        request["at"] = json!([at.0, at.1]);
        request["tolerance"] = NEAR.into();
        let hit = ask(&house.file, request).map_err(internal)?["hit"].take();
        let on_floor = matches!(hit["class"].as_str(), None | Some("IfcSlab"));
        if let Some(room) = house.room_at(asked, at).filter(|_| on_floor) {
            return Ok(json!({"id": room.id, "room": room.name, "area_m2": room.net_area_m2}));
        }
        let Some(guid) = hit["guid"].as_str() else {
            return Ok(Value::Null);
        };
        let id = ids_seen(&house.model, house.parcel.roof.as_ref()).remove(guid);
        let mut roofs = house.model.arch.roofs.iter();
        if let Some(r) = roofs.find(|r| id.as_deref() == Some(r.id.as_str())) {
            return Ok(json!({"id": id, "class": "IfcRoof", "said": roof_name(r)}));
        }
        let mut out = json!({"id": id, "class": hit["class"]});
        // Neither knows of a wall or a door what it does of the frame: then it is not told.
        let mut told = |request: Value, names: &[&str]| {
            let of = ask(&house.file, request).unwrap_or_default();
            for name in names.iter().filter(|n| !of[**n].is_null()) {
                out[*name] = of[*name].clone();
            }
        };
        let cases = together(&house.model);
        told(
            json!({"op": "loads", "of": guid, "cases": cases}),
            &["axes", "kn", "allow_kn", "gives"],
        );
        told(json!({"op": "results", "of": guid}), &["checks"]);
        Ok(out)
    }

    /// The sheet of the project `root` with the number `number` as a PDF, or all of them in one;
    /// none when there is no such sheet.
    pub fn print(&self, root: &Path, number: Option<&str>) -> Result<Option<Vec<u8>>, CallError> {
        let model = model_of(root)?;
        let _lang = Scope::enter(of_project(&model));
        let sheets = Sheets::of(root, &model, roof_of(root, &model).as_ref());
        let Some(sheets) = sheets.filter(|s| number.is_none_or(|n| s.numbered(n).is_some())) else {
            return Ok(None);
        };
        if !sheets.prints {
            return Err(op_failed(OP, "print-no-letters", &[]));
        }
        let wanted = |of: &str| number.is_none_or(|n| n == of);
        // Whoever draws a house meanwhile clears the directory of what is not his.
        let _alone = self.kept.lock().unwrap_or_else(|e| e.into_inner());
        self.make().map_err(internal)?;
        let [from, to] = ["sheet.dxf", "sheet.pdf"].map(|name| self.dir.join(name));
        let mut pages = Vec::new();
        for s in sheets.all.iter().filter(|s| wanted(&s.head.number)) {
            let sheet = fs::read_to_string(file_of(root, &s.path)).map_err(internal)?;
            fs::write(&from, for_print(&sheet)).map_err(internal)?;
            let title = format!("{} {}", s.head.number, s.head.title);
            let (paper, scale) = s.paper;
            print(&from, &to, &title, paper, scale).map_err(internal)?;
            pages.push(fs::read(&to).map_err(internal)?);
        }
        if number.is_some() {
            return Ok(pages.pop());
        }
        joined(&pages, model.meta.title.as_str())
            .map(Some)
            .map_err(internal)
    }

    /// The house of the project `root` as it stands, or would be as `variant`, is the last of
    /// those kept.
    fn kept(
        &self,
        root: &Path,
        variant: &Option<(String, String)>,
    ) -> Result<MutexGuard<'_, Vec<Kept>>, CallError> {
        let mut kept = self.kept.lock().unwrap_or_else(|e| e.into_inner());
        let now = stamp(root);
        let same = |k: &Kept| k.root == root && k.variant == *variant;
        if let Some(i) = kept.iter().position(same) {
            let before = kept.remove(i);
            if before.stamp == now {
                kept.push(before);
                return Ok(kept);
            }
        }
        let mut model = model_of(root)?;
        let _lang = Scope::enter(of_project(&model));
        let mut storeys = in_order(&model.levels);
        if let Some((run, candidate)) = variant {
            storeys = storeys_of(root, run, candidate);
            as_if_applied(&mut model, root, run, candidate)?;
        }
        let parcel = parcel(OP, &model, root)?;
        let all: String = parcel
            .files()
            .iter()
            .map(|(name, bytes)| format!("{name} {}\n", sha256_hex(bytes).as_str()))
            .collect();
        // What changes no file changes no picture either: the core has the model open.
        let dir = self.dir.join(&sha256_hex(all.as_bytes()).as_str()[..16]);
        if !dir.is_dir() {
            self.put(&dir, &parcel).map_err(internal)?;
        }
        kept.push(Kept {
            root: root.to_path_buf(),
            variant: variant.clone(),
            stamp: now,
            storeys,
            model,
            parcel,
            file: dir.join(Look::House.file()),
        });
        let cut = kept.len().saturating_sub(HOUSES);
        kept.drain(..cut);
        self.sweep(&kept);
        Ok(kept)
    }

    /// Makes the directory of this process when it is not there.
    fn make(&self) -> io::Result<()> {
        if self.dir.is_dir() {
            return Ok(());
        }
        sweep_left();
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new().mode(0o700).create(&self.dir)
    }

    /// Writes the files of `parcel` into `dir`, which is there only when it is whole.
    fn put(&self, dir: &Path, parcel: &Parcel) -> io::Result<()> {
        self.make()?;
        let tmp = self.dir.join("tmp");
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir(&tmp)?;
        for (name, bytes) in parcel.files() {
            match name.as_str() {
                MODEL_LOADS | MODEL_RESULTS => {
                    let mut file = parsed(bytes);
                    // The core here knows the first version only. The second one says that not
                    // all the cases are there together, and the core is told so with every
                    // question.
                    file["version"] = VERSION.into();
                    if name == MODEL_RESULTS {
                        file["notes"] = json!([]);
                    }
                    fs::write(tmp.join(name), file.to_string())?;
                }
                _ => fs::write(tmp.join(name), bytes)?,
            }
        }
        fs::rename(tmp, dir)
    }

    /// Lets go of the houses that are looked at no more: their files, and what the core has of
    /// them. It reads those that stay once more.
    fn sweep(&self, kept: &[Kept]) {
        let all = fs::read_dir(&self.dir).into_iter().flatten().flatten();
        let mut gone = all
            .map(|e| e.path())
            .filter(|p| !kept.iter().any(|k| k.file.starts_with(p)))
            .peekable();
        if gone.peek().is_some() {
            gone.for_each(|p| drop(fs::remove_dir_all(p)));
            let_go();
        }
    }
}

impl Kept {
    /// What the core is asked for to show `asked`.
    fn request(&self, asked: &Asked) -> Result<Value, CallError> {
        let no = |why| op_failed(OP, "publish-no-look", &[("why", why)]);
        self.parcel.has(asked.look).map_err(no)?;
        let level = self.level(asked);
        let level_guid = level.map(|l| guid(self.model.meta.uuid.as_str(), &[l.id.as_str()]));
        let mut request = json!({
            "size": [asked.size.0, asked.size.1],
            "camera": asked.camera.clone().unwrap_or_else(|| self.camera(asked.look, level)),
        });
        let roof = self.parcel.roof.as_ref();
        let fields = asked.look.fields(&self.model, roof, level_guid.as_deref());
        match (asked.look, level) {
            // Nobody would see the rafters under the covering, and nothing else counts here. What
            // the colours say is told beside the picture: the core tells it in English.
            (Look::Roof, _) => {
                let unseen = "! IfcPile, ! IfcSpace";
                let off = covering(&self.model);
                request["filter"] = json!({"selector": unseen, "hide_guids": off});
                request["legend"] = false.into();
            }
            _ if !fields.is_empty() => {}
            // The piles are under the ground: from outside nobody sees them. What stands in a
            // storey is what is over its floor.
            (_, None) => request["filter"] = json!({"selector": "! IfcPile"}),
            (_, Some(l)) => {
                let at = l.elevation_mm.0 as f64 / 1000.0 + CUT;
                let above = "! IfcPile, ! IfcFooting, ! IfcSpace";
                request["filter"] = json!({"storey": l.name, "selector": above});
                request["section"] = json!({"axis": "z", "at": at});
            }
        }
        request.as_object_mut().expect("it is one").extend(fields);
        let seen = |id: &String| seen_as(&self.model, roof, id);
        let ids: Vec<String> = asked.ids.iter().flat_map(seen).collect();
        if !ids.is_empty() {
            // None of the colours that say how much of the strength a rafter uses.
            let color = if asked.look == Look::Roof {
                "#12A886"
            } else {
                "#FFA94D"
            };
            request["highlight"] = json!([{"guids": ids, "color": color}]);
        }
        if asked.plain {
            request["labels"] = false.into();
            request["legend"] = false.into();
        }
        Ok(request)
    }

    /// The storey `asked` looks into.
    fn level(&self, asked: &Asked) -> Option<&Level> {
        let at = self
            .storeys
            .iter()
            .position(|s| Some(s) == asked.storey.as_ref())?;
        let id = in_order(&self.model.levels).into_iter().nth(at)?;
        self.model.levels.iter().find(|l| l.id.as_str() == id)
    }

    /// The room whose floor is seen at the pixel `at` of a storey that is looked into.
    fn room_at(&self, asked: &Asked, at: (u32, u32)) -> Option<&Space> {
        let level = self.level(asked).filter(|_| asked.look == Look::House)?;
        let floor = level.elevation_mm.0 as f64 / 1000.0;
        let (x, y) = seen_at(asked.camera.as_ref()?, asked.size, at, floor)?;
        let p = Xy::new((x * 1000.0) as i64, (y * 1000.0) as i64).pt();
        let mut rooms = self.model.arch.spaces.iter();
        rooms.find(|s| s.level == level.id && poly(&s.contour).contains(p))
    }

    /// From where a house is looked at first: from the side of the entrance, a little to the
    /// side and from above; on its rafters from higher up, and into a storey from higher still.
    fn camera(&self, look: Look, level: Option<&Level>) -> Value {
        let side = match sikkatu_plan::footprint::entry_side(&self.model) {
            Side::N => 0,
            Side::E => 90,
            Side::S => 180,
            Side::W => 270,
        };
        let elevation = match (look, level) {
            (Look::Roof, _) => 38,
            (_, Some(_)) => 55,
            (_, None) => 24,
        };
        json!({"azimuth": side + 35, "elevation": elevation, "fov": 27})
    }
}

/// The ids of `levels` from the lowest up.
fn in_order(levels: &[Level]) -> Vec<String> {
    let mut all: Vec<&Level> = levels.iter().collect();
    all.sort_by_key(|l| l.elevation_mm.0);
    all.iter().map(|l| l.id.to_string()).collect()
}

/// The same of the variant `candidate` of `run`, by its own numbers.
fn storeys_of(root: &Path, run: &str, candidate: &str) -> Vec<String> {
    let file = candidates(root, run).unwrap_or_default();
    let all = file["candidates"].as_array().into_iter().flatten();
    let one = all.clone().find(|c| c["id"] == candidate);
    let levels = one.map(|c| serde_json::from_value::<Vec<Level>>(c["levels"].clone()));
    in_order(&levels.and_then(Result::ok).unwrap_or_default())
}

/// Where the pixel `at` of a picture of the size `size`, seen from `camera`, lies on the floor
/// at the height `floor`, metres; none when it looks past it.
fn seen_at(camera: &Value, size: (u32, u32), at: (u32, u32), floor: f64) -> Option<(f64, f64)> {
    let point = |name: &str| -> Option<[f64; 3]> {
        let of = |i: usize| camera[name][i].as_f64();
        Some([of(0)?, of(1)?, of(2)?])
    };
    let (eye, target) = (point("eye")?, point("target")?);
    let cross = |a: [f64; 3], b: [f64; 3]| {
        let of = |i: usize, j: usize| a[i] * b[j] - a[j] * b[i];
        [of(1, 2), of(2, 0), of(0, 1)]
    };
    let unit = |a: [f64; 3]| {
        let long = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
        a.map(|n| n / long)
    };
    let ahead = unit([0, 1, 2].map(|i| target[i] - eye[i]));
    let right = unit(cross(ahead, [0.0, 0.0, 1.0]));
    let up = cross(right, ahead);
    let half = libm::tan(camera["fov"].as_f64()?.to_radians() / 2.0);
    let (w, h) = (f64::from(size.0), f64::from(size.1));
    // From the middle of the picture, its half height being one.
    let x = ((f64::from(at.0) + 0.5) * 2.0 - w) / h * half;
    let y = (h - (f64::from(at.1) + 0.5) * 2.0) / h * half;
    let ray = [0, 1, 2].map(|i| ahead[i] + right[i] * x + up[i] * y);
    let far = (floor - eye[2]) / ray[2];
    let there = (eye[0] + ray[0] * far, eye[1] + ray[1] * far);
    (far > 0.0 && far.is_finite()).then_some(there)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pixel_is_a_place_on_the_floor() {
        // From the south and from above, at a point that stands in the middle of the picture.
        let camera = json!({"eye": [5.0, -6.0, 13.0], "target": [5.0, 4.0, 3.0], "fov": 40.0});
        let of = |at, floor| seen_at(&camera, (800, 600), at, floor);
        let near = |a: Option<(f64, f64)>, b: (f64, f64)| {
            let a = a.unwrap();
            assert!(
                (a.0 - b.0).abs() < 0.05 && (a.1 - b.1).abs() < 0.05,
                "{a:?} {b:?}"
            );
        };
        near(of((400, 300), 3.0), (5.0, 4.0));
        near(of((400, 300), 1.0), (5.0, 6.0));
        // What is to the right lies in the east, and what is higher farther in the north.
        let (x, y) = of((600, 200), 3.0).unwrap();
        assert!(x > 6.0 && y > 5.0, "{x} {y}");
        // Over the eye there is no floor, and beside a camera without a place there is nothing.
        assert_eq!(of((400, 300), 20.0), None);
        assert_eq!(seen_at(&json!({"azimuth": 5}), (8, 6), (4, 3), 0.0), None);
    }
}
