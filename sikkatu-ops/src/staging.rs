// SPDX-License-Identifier: AGPL-3.0-or-later
//! Files a client sends to the server before the call that uses them (PR 6.7).
//!
//! An agent beside the server cannot put a file into a project: its bytes come by
//! `POST /blobs` and wait in `<projects>/.staging/<sha256>`, outside every project. The
//! operation that names the blob brings it into `inputs/blobs/` of its project before the
//! call is journaled ([`adopt`]), so a line still names bytes the project itself holds,
//! and a file no call has asked for never gets into one. The same file may go into
//! several projects; [`sweep`] removes it a day later.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

use sikkatu_model::{sha256_hex, Sha256Hex};

use crate::call::CallError;
use crate::inputs::{blob_path, put_blob, too_big, PDF_MAX};

/// Where the files wait, inside the directory of projects. No project has such a name:
/// one that begins with a dot is refused (`project_dir`).
pub const STAGING: &str = ".staging";

/// The largest file a client may send, bytes: the largest an operation takes (a report in
/// PDF).
pub const STAGED_MAX: u64 = PDF_MAX;

/// How long a file waits for its operation.
pub const STAGED_FOR: Duration = Duration::from_secs(24 * 60 * 60);

fn staged_path(projects: &Path, sha: &Sha256Hex) -> PathBuf {
    projects.join(STAGING).join(sha.as_str())
}

/// Keeps `bytes` for the operation that will name them; the name is their hash.
pub fn put(projects: &Path, bytes: &[u8]) -> io::Result<Sha256Hex> {
    static N: AtomicU64 = AtomicU64::new(0);
    let sha = sha256_hex(bytes);
    let dir = projects.join(STAGING);
    fs::create_dir_all(&dir)?;
    // A whole file only: a reader never sees half of one, nor do two that send the same.
    // Sent again, it waits its day anew.
    let n = N.fetch_add(1, Ordering::Relaxed);
    let tmp = dir.join(format!("{}.{}-{n}.tmp", sha.as_str(), std::process::id()));
    fs::write(&tmp, bytes)
        .and_then(|()| fs::rename(&tmp, staged_path(projects, &sha)))
        .inspect_err(|_| {
            let _ = fs::remove_file(&tmp);
        })?;
    Ok(sha)
}

/// Removes the files that waited longer than [`STAGED_FOR`] at the time `now`, and what a
/// killed server left half-written.
pub fn sweep(projects: &Path, now: SystemTime) {
    for e in fs::read_dir(projects.join(STAGING))
        .into_iter()
        .flatten()
        .flatten()
    {
        let old = e
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|t| now.duration_since(t).is_ok_and(|age| age > STAGED_FOR));
        if old {
            let _ = fs::remove_file(e.path());
        }
    }
}

/// The bytes that wait under the name `sha` beside the project `root`; none when there are
/// none, or when they are not what the name says.
pub(crate) fn waiting(root: &Path, sha: &Sha256Hex) -> Option<Vec<u8>> {
    let bytes = fs::read(staged_path(root.parent()?, sha)).ok()?;
    (sha256_hex(&bytes) == *sha).then_some(bytes)
}

/// Brings the blob `sha` into the project `root` for `op`, which takes no file longer than
/// `max`, when it waits beside the project and the project has none yet. A blob that is
/// nowhere is found out by the operation (`blob-missing`).
pub(crate) fn adopt(op: &str, root: &Path, sha: &Sha256Hex, max: u64) -> Result<(), CallError> {
    if blob_path(root, sha).exists() {
        return Ok(());
    }
    match waiting(root, sha) {
        Some(bytes) if bytes.len() as u64 > max => Err(too_big(op, sha.as_str(), max)),
        Some(bytes) => put_blob(root, &bytes).map(|_| ()),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_waits_a_day_beside_the_projects() {
        let d = tempfile::tempdir().unwrap();
        let (projects, root) = (d.path(), d.path().join("p"));
        let sha = put(projects, b"a sketch").unwrap();
        assert_eq!(sha, sha256_hex(b"a sketch"));
        assert_eq!(put(projects, b"a sketch").unwrap(), sha);
        let names = || {
            let mut v: Vec<String> = fs::read_dir(projects.join(STAGING))
                .unwrap()
                .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
                .collect();
            v.sort();
            v
        };
        assert_eq!(names(), [sha.as_str()]);
        assert_eq!(waiting(&root, &sha).unwrap(), b"a sketch");

        let e = adopt("sketch.read", &root, &sha, 7).unwrap_err();
        assert_eq!(e.data["reason"], "file-too-big");
        assert!(!root.exists());
        adopt("sketch.read", &root, &sha, 8).unwrap();
        assert_eq!(fs::read(blob_path(&root, &sha)).unwrap(), b"a sketch");
        // What is not there is left to the operation to say.
        let other = sha256_hex(b"another");
        adopt("sketch.read", &root, &other, 8).unwrap();
        assert!(!blob_path(&root, &other).exists());
        // Bytes that are not what their name says are nobody's file.
        fs::write(staged_path(projects, &other), b"not it").unwrap();
        assert_eq!(waiting(&root, &other), None);

        let day = SystemTime::now() + STAGED_FOR;
        sweep(projects, day - Duration::from_secs(60));
        assert_eq!(names().len(), 2);
        sweep(projects, day + Duration::from_secs(60));
        assert_eq!(names(), [""; 0]);
        // The project keeps its own.
        assert!(blob_path(&root, &sha).exists());
        sweep(&projects.join("nowhere"), day);
    }
}
