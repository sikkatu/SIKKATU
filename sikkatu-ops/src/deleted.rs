// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the user deletes on a screen (PR 6.9). `project.delete` removes a project for good, so
//! it asks for a phrase in the terminal (PR 2.3). A tablet has no terminal, and a finger slips.
//! So a house deleted there goes into a folder of its own beside the projects ([`DELETED`]),
//! where no operation sees it, and can be had back until the next one is deleted: only then it
//! goes for good.
//!
//! As with `project.delete`, a directory that holds anything that is not the project's stays
//! where it is: the files of the user are not removed. No agent comes here: this is no
//! operation, and the servers open it to the page the user looks at alone.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use serde::Serialize;
use sikkatu_model::from_json_str;

use crate::call::{CallCode, CallError};
use crate::dispatch::project_dir;
use crate::lock::{is_project, lock_project, LockMode};
use crate::ops::{foreign_files, project_entries};

/// Where the house is that was deleted last. No project can have such a name.
const DELETED: &str = ".deleted";

/// A house that can be had back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Deleted {
    /// The name of its directory.
    pub name: String,
    pub title: String,
}

fn internal(e: std::io::Error) -> CallError {
    CallError::new(CallCode::Internal, &[("reason", e.to_string())])
}

/// Removes the directory `dir`, when it is there.
fn remove(dir: &Path) -> Result<(), CallError> {
    match fs::remove_dir_all(dir) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(internal(e)),
        _ => Ok(()),
    }
}

/// Deletes the project `name` of the directory `projects`. The one deleted before it goes for
/// good, once this one is in its place.
pub fn delete(projects: &Path, name: &str) -> Result<(), CallError> {
    let root = project_dir(projects, name)?;
    // While this is held no call works at the project, and none begins.
    let _held = lock_project(&root, LockMode::Exclusive)?;
    let (_, foreign) = project_entries(&root)?;
    if !foreign.is_empty() {
        return Err(foreign_files("project.delete", foreign));
    }
    let place = projects.join(DELETED);
    fs::create_dir_all(&place).map_err(internal)?;
    let to = place.join(name);
    // One of the same name may have been deleted before.
    let aside = place.join(DELETED);
    remove(&aside)?;
    if to.exists() {
        fs::rename(&to, &aside).map_err(internal)?;
    }
    fs::rename(&root, &to).map_err(internal)?;
    for other in fs::read_dir(&place).map_err(internal)?.flatten() {
        if other.file_name().to_str() != Some(name) {
            remove(&other.path())?;
        }
    }
    Ok(())
}

/// The project of the directory `projects` that was deleted last.
pub fn deleted(projects: &Path) -> Option<Deleted> {
    let of = |e: fs::DirEntry| {
        let name = e.file_name().into_string().ok()?;
        project_dir(projects, &name).ok()?;
        let root = e.path();
        let title = || {
            let text = fs::read_to_string(root.join("project.json")).ok()?;
            Some(from_json_str(&text).ok()?.meta.title.as_str().to_string())
        };
        let title = title().filter(|t| !t.is_empty());
        let title = title.unwrap_or_else(|| name.clone());
        is_project(&root).then_some(Deleted { name, title })
    };
    fs::read_dir(projects.join(DELETED))
        .ok()?
        .flatten()
        .find_map(of)
}

/// Brings the project `name` back that was deleted last, and says what it is called now:
/// another one may have taken its name since.
pub fn bring_back(projects: &Path, name: &str) -> Result<String, CallError> {
    let from = project_dir(&projects.join(DELETED), name)?;
    if !is_project(&from) {
        let project = [("project", name.to_string())];
        return Err(CallError::new(CallCode::ProjectNotFound, &project));
    }
    let more = (2..).map(|n| format!("{name}-{n}"));
    let free = std::iter::once(name.to_string())
        .chain(more)
        .find(|n| !projects.join(n).exists())
        .expect("names do not end");
    fs::rename(&from, projects.join(&free)).map_err(internal)?;
    Ok(free)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::utc_now;
    use sikkatu_model::{Project, Title, Uuid};

    /// A directory of projects, each with its name in capitals as its title.
    fn houses(names: &[&str]) -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        for name in names {
            make(d.path(), name, &name.to_uppercase());
        }
        d
    }

    fn make(projects: &Path, name: &str, title: &str) {
        let uuid = Uuid::parse("00000000-0000-4000-8000-000000000069").unwrap();
        let p = Project::new(uuid, Title::parse(title).unwrap(), utc_now());
        crate::Store::create(&projects.join(name), &p).unwrap();
    }

    fn names(projects: &Path) -> Vec<String> {
        let all = crate::status::list_projects(projects).unwrap();
        let all = all["projects"].as_array().unwrap().iter();
        all.map(|p| p["name"].as_str().unwrap().to_string())
            .collect()
    }

    fn one(name: &str, title: &str) -> Option<Deleted> {
        let [name, title] = [name, title].map(String::from);
        Some(Deleted { name, title })
    }

    #[test]
    fn a_deleted_house_can_be_had_back_until_the_next_one_goes() {
        let d = houses(&["a", "b", "c"]);
        let p = d.path();
        assert_eq!(deleted(p), None);
        let text = fs::read(p.join("a/project.json")).unwrap();
        delete(p, "a").unwrap();
        assert_eq!(
            (names(p), deleted(p)),
            (vec!["b".into(), "c".into()], one("a", "A"))
        );
        assert_eq!(bring_back(p, "a").unwrap(), "a");
        assert_eq!(fs::read(p.join("a/project.json")).unwrap(), text);
        assert_eq!((names(p).len(), deleted(p)), (3, None));

        // Of two only the last is there, and none of the other is left.
        delete(p, "a").unwrap();
        delete(p, "b").unwrap();
        assert_eq!((names(p), deleted(p)), (vec!["c".into()], one("b", "B")));
        assert_eq!(fs::read_dir(p.join(DELETED)).unwrap().count(), 1);
        let gone = bring_back(p, "a").unwrap_err();
        assert_eq!(gone.code, CallCode::ProjectNotFound);
    }

    #[test]
    fn a_new_house_may_take_the_name_of_a_deleted_one() {
        let d = houses(&["a", "a-2"]);
        let p = d.path();
        delete(p, "a").unwrap();
        make(p, "a", "NEW");
        assert_eq!(deleted(p), one("a", "A"));
        assert_eq!(bring_back(p, "a").unwrap(), "a-3");
        assert_eq!(names(p), ["a", "a-2", "a-3"]);
        // Two of one name, one after the other: the last is what is there.
        delete(p, "a").unwrap();
        make(p, "a", "NEWER");
        delete(p, "a").unwrap();
        assert_eq!(deleted(p), one("a", "NEWER"));
        assert_eq!(fs::read_dir(p.join(DELETED)).unwrap().count(), 1);
    }

    /// What does not read as a model can be deleted as well, and nothing goes that is not a
    /// project or holds files of somebody else.
    #[test]
    fn only_projects_are_deleted() {
        let d = houses(&["a", "b"]);
        let p = d.path();
        fs::write(p.join("a/project.json"), "{").unwrap();
        fs::write(p.join("b/photo.jpg"), "").unwrap();
        fs::create_dir(p.join("empty")).unwrap();
        delete(p, "a").unwrap();
        assert_eq!(deleted(p), one("a", "a"));
        let e = delete(p, "b").unwrap_err();
        assert_eq!(e.code, CallCode::OpFailed);
        assert_eq!(e.data["entries"], serde_json::json!(["photo.jpg"]));
        for (name, code) in [
            ("none", CallCode::ProjectNotFound),
            ("empty", CallCode::ProjectNotFound),
            ("a", CallCode::ProjectNotFound),
            ("..", CallCode::BadRequest),
            (DELETED, CallCode::BadRequest),
            ("", CallCode::BadRequest),
        ] {
            assert_eq!(delete(p, name).unwrap_err().code, code, "{name}");
            if name != "a" {
                assert_eq!(bring_back(p, name).unwrap_err().code, code, "{name}");
            }
        }
        // The refusals have changed nothing.
        assert_eq!((names(p), deleted(p)), (vec!["b".into()], one("a", "a")));
        assert!(p.join("b/photo.jpg").exists() && p.join("empty").exists());
    }
}
