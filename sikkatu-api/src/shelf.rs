// SPDX-License-Identifier: AGPL-3.0-or-later
//! The jobs that outlive their server (PR 6.8). A client of MCP that was given the name of a
//! job instead of a reply may ask for it from another server than the one that makes the
//! call: many clients start a server of their own, stop it when it has been quiet for a
//! while, and start the next one with the next question. So such a job is written down:
//! `<projects>/.jobs/JOB.json` says the same as `GET /jobs/JOB`.
//!
//! The server that makes the call holds a lock on the file until the end is written over it.
//! A file that says `running` and is not locked is of a call that was broken off with its
//! server.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde_json::Value;

/// Where the jobs are, inside the directory of projects. No project has such a name: one that
/// begins with a dot is refused.
const JOBS: &str = ".jobs";

/// How long a job waits for a client that comes back for it.
pub const KEPT_FOR: Duration = Duration::from_secs(24 * 60 * 60);

/// The file of the job `name`; none for a name no server gives.
fn path_of(projects: &Path, name: &str) -> Option<PathBuf> {
    let plain = (1..=64).contains(&name.len())
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    plain.then(|| projects.join(JOBS).join(format!("{name}.json")))
}

/// A job written down as at work, for as long as its server holds this.
pub struct AtWork {
    path: PathBuf,
    _lock: File,
}

/// Writes down the job `name`; `said` is what there is to say of it while it is at work.
pub fn begin(projects: &Path, name: &str, said: &str) -> io::Result<AtWork> {
    let path = path_of(projects, name).ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(projects.join(JOBS))?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)?;
    file.lock()?;
    file.write_all(said.as_bytes())?;
    Ok(AtWork { path, _lock: file })
}

impl AtWork {
    /// Writes the end of the job, `said`. Whoever reads finds the one or the other whole.
    pub fn end(self, said: &str) -> io::Result<()> {
        let new = self.path.with_extension("tmp");
        fs::write(&new, said)?;
        fs::rename(&new, &self.path)
    }
}

/// What another server wrote down of a job, as JSON.
#[derive(Debug, PartialEq, Eq)]
pub enum Kept {
    Running(String),
    Done(String),
}

/// What is known of the job `name`; none when it was never written down, is not kept any
/// more, or was broken off.
pub fn look(projects: &Path, name: &str) -> Option<Kept> {
    let path = path_of(projects, name)?;
    // A job that ends between the opening of its file and the look at the lock seems broken
    // off; a second look finds its end.
    read(&path).or_else(|| read(&path))
}

fn read(path: &Path) -> Option<Kept> {
    let mut file = File::open(path).ok()?;
    let at_work = matches!(file.try_lock_shared(), Err(TryLockError::WouldBlock));
    let mut said = String::new();
    file.read_to_string(&mut said).ok()?;
    let v: Value = serde_json::from_str(&said).ok()?;
    if v["state"] == "done" {
        Some(Kept::Done(said))
    } else {
        at_work.then_some(Kept::Running(said))
    }
}

/// Removes the jobs nobody has come back for at the time `now`.
pub fn sweep(projects: &Path, now: SystemTime) {
    for e in fs::read_dir(projects.join(JOBS))
        .into_iter()
        .flatten()
        .flatten()
    {
        let old = e
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|t| now.duration_since(t).is_ok_and(|age| age > KEPT_FOR));
        if old {
            let _ = fs::remove_file(e.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_job_is_found_by_the_next_server() {
        let d = tempfile::tempdir().unwrap();
        let of = |name: &str| look(d.path(), name);
        assert_eq!(of("j-1"), None);
        let running = r#"{"job":"j-1","state":"running"}"#;
        let done = r#"{"job":"j-1","state":"done"}"#;
        let job = begin(d.path(), "j-1", running).unwrap();
        assert_eq!(of("j-1"), Some(Kept::Running(running.into())));
        // A name is of one job.
        assert!(begin(d.path(), "j-1", running).is_err());
        job.end(done).unwrap();
        assert_eq!(of("j-1"), Some(Kept::Done(done.into())));

        // One whose server was killed stays at `running`, and nobody makes it.
        drop(begin(d.path(), "j-2", running).unwrap());
        assert_eq!(of("j-2"), None);
        for odd in ["", ".", "../j-1", "j-1/", "j_1", &"j".repeat(65)] {
            assert_eq!(of(odd), None, "{odd}");
            assert!(begin(d.path(), odd, running).is_err(), "{odd}");
        }

        let day = SystemTime::now() + KEPT_FOR;
        sweep(d.path(), day - Duration::from_secs(60));
        assert!(of("j-1").is_some());
        sweep(d.path(), day + Duration::from_secs(60));
        assert_eq!(of("j-1"), None);
        sweep(&d.path().join("nowhere"), day);
    }
}
