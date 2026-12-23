// SPDX-License-Identifier: AGPL-3.0-or-later
//! The project lock: the file `.lock` in the project directory, shared for a reading
//! call and exclusive for any other, taken with `try_lock` every 50 ms for up to 10 s,
//! then `project-busy`. The system releases the lock when the process ends, so a stale
//! lock cannot exist. A file system without file locks (the shared storage of Android)
//! is refused with `bad-request`: projects live in the Linux home directory of Operit.

use std::fs::{File, OpenOptions, TryLockError};
use std::io;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::call::{CallCode, CallError};

/// How long a call waits for the project lock.
pub const LOCK_WAIT: Duration = Duration::from_secs(10);

/// The pause between two attempts.
pub const LOCK_POLL: Duration = Duration::from_millis(50);

/// Shared for reading, exclusive for changing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LockMode {
    Shared,
    Exclusive,
}

/// A held lock; dropping it releases it.
#[derive(Debug)]
pub struct Held {
    pub(crate) file: File,
    pub mode: LockMode,
}

#[cfg(test)]
thread_local! {
    /// A test sets an error kind here to stand for what the file system answers.
    pub(crate) static FAKE_LOCK_ERROR: std::cell::Cell<Option<io::ErrorKind>> =
        const { std::cell::Cell::new(None) };
}

/// One attempt: `Ok(true)` taken, `Ok(false)` held by another process.
fn try_once(file: &File, mode: LockMode) -> io::Result<bool> {
    #[cfg(test)]
    if let Some(kind) = FAKE_LOCK_ERROR.with(|c| c.get()) {
        return Err(io::Error::from(kind));
    }
    let r = match mode {
        LockMode::Shared => file.try_lock_shared(),
        LockMode::Exclusive => file.try_lock(),
    };
    match r {
        Ok(()) => Ok(true),
        Err(TryLockError::WouldBlock) => Ok(false),
        Err(TryLockError::Error(e)) => Err(e),
    }
}

fn unsupported(e: &io::Error) -> bool {
    e.kind() == io::ErrorKind::Unsupported || e.raw_os_error() == Some(libc_enosys())
}

/// `ENOSYS` on Linux; the shared storage of Android answers `flock` with it.
const fn libc_enosys() -> i32 {
    38
}

fn lock_error(e: io::Error) -> CallError {
    if unsupported(&e) {
        CallError::with_reason(CallCode::BadRequest, "lock-unsupported", &[])
    } else {
        CallError::new(CallCode::Internal, &[("reason", e.to_string())])
    }
}

/// Takes `file` in `mode`, waiting up to `wait`.
pub fn lock_file(file: File, mode: LockMode, wait: Duration) -> Result<Held, CallError> {
    let start = Instant::now();
    loop {
        match try_once(&file, mode) {
            Ok(true) => return Ok(Held { file, mode }),
            Ok(false) if start.elapsed() < wait => thread::sleep(LOCK_POLL),
            Ok(false) => {
                let s = wait.as_secs().max(1);
                return Err(CallError::new(
                    CallCode::ProjectBusy,
                    &[("wait_s", s.to_string()), ("retry_after_s", s.to_string())],
                )
                .data("retry_after_s", Value::from(s)));
            }
            Err(e) => return Err(lock_error(e)),
        }
    }
}

/// Whether `dir` holds a project: its `project.json`, or a journal with lines in it.
/// An empty `ops.jsonl` alone is what a reading call left in a directory that was no
/// project before PR 3.10.
pub fn is_project(dir: &Path) -> bool {
    dir.join("project.json").exists()
        || std::fs::metadata(dir.join("ops.jsonl")).is_ok_and(|m| m.len() > 0)
}

/// Takes the project lock `.lock` of `dir`; `project-not-found` when `dir` holds no
/// project ([`is_project`]): a call on a directory that is not a project leaves
/// nothing in it.
pub fn lock_project(dir: &Path, mode: LockMode) -> Result<Held, CallError> {
    if !is_project(dir) {
        return Err(CallError::new(
            CallCode::ProjectNotFound,
            &[("project", dir.display().to_string())],
        ));
    }
    lock_dir(dir, mode)
}

/// Takes the lock `.lock` of the directory `dir` of a project being made.
pub fn lock_new_project(dir: &Path) -> Result<Held, CallError> {
    if !dir.is_dir() {
        return Err(CallError::new(
            CallCode::ProjectNotFound,
            &[("project", dir.display().to_string())],
        ));
    }
    lock_dir(dir, LockMode::Exclusive)
}

/// Whether projects may live in `dir`: a file can be made there and locked (PR 6.7). A server
/// asks before it takes calls, so that a directory of projects on the shared storage of
/// Android is refused at once and not with the first call.
pub fn locks_work(dir: &Path) -> Result<(), CallError> {
    let path = dir.join(format!(".lock-{}", std::process::id()));
    let failed = |e: io::Error| {
        let params = [
            ("path", dir.display().to_string()),
            ("detail", e.to_string()),
        ];
        CallError::with_reason(CallCode::BadRequest, "cannot-write", &params)
    };
    let held = File::create(&path)
        .map_err(failed)
        .and_then(|f| lock_file(f, LockMode::Exclusive, Duration::ZERO));
    let _ = std::fs::remove_file(&path);
    held.map(|_| ())
}

fn lock_dir(dir: &Path, mode: LockMode) -> Result<Held, CallError> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join(".lock"))
        .map_err(|e| CallError::new(CallCode::Internal, &[("reason", e.to_string())]))?;
    lock_file(file, mode, LOCK_WAIT)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A directory with a `project.json` in it.
    fn project_dir() -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("project.json"), b"{}").unwrap();
        d
    }

    #[test]
    fn shared_locks_share_and_exclusive_waits() {
        let d = project_dir();
        let a = lock_project(d.path(), LockMode::Shared).unwrap();
        let b = lock_project(d.path(), LockMode::Shared).unwrap();
        let f = OpenOptions::new()
            .read(true)
            .write(true)
            .open(d.path().join(".lock"))
            .unwrap();
        let e = lock_file(f, LockMode::Exclusive, Duration::from_millis(120)).unwrap_err();
        assert_eq!(e.code, CallCode::ProjectBusy);
        assert_eq!(e.data["retry_after_s"], 1);
        drop((a, b));
        lock_project(d.path(), LockMode::Exclusive).unwrap();
    }

    #[test]
    fn unsupported_file_system_is_a_bad_request() {
        let d = project_dir();
        FAKE_LOCK_ERROR.with(|c| c.set(Some(io::ErrorKind::Unsupported)));
        let e = lock_project(d.path(), LockMode::Shared).unwrap_err();
        let all = locks_work(d.path()).unwrap_err();
        FAKE_LOCK_ERROR.with(|c| c.set(None));
        assert_eq!(all, e);
        assert_eq!(e.code, CallCode::BadRequest);
        assert_eq!(e.data["reason"], "lock-unsupported");
        locks_work(d.path()).unwrap();
        let e = locks_work(&d.path().join("none")).unwrap_err();
        assert_eq!(e.data["reason"], "cannot-write");
        let left = std::fs::read_dir(d.path()).unwrap();
        assert_eq!(left.count(), 2, "project.json and .lock, nothing more");
        assert!(unsupported(&io::Error::from_raw_os_error(38)));
    }

    /// PR 3.10: a directory that is no project is left as it was: no `.lock` is made
    /// in it, and an empty `ops.jsonl` alone does not make it a project.
    #[test]
    fn a_directory_without_a_project_is_not_locked() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("note.txt"), b"mine").unwrap();
        let e = lock_project(d.path(), LockMode::Shared).unwrap_err();
        assert_eq!(e.code, CallCode::ProjectNotFound);
        std::fs::write(d.path().join("ops.jsonl"), b"").unwrap();
        let e = lock_project(d.path(), LockMode::Exclusive).unwrap_err();
        assert_eq!(e.code, CallCode::ProjectNotFound);
        let mut names: Vec<String> = std::fs::read_dir(d.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
            .collect();
        names.sort();
        assert_eq!(names, ["note.txt", "ops.jsonl"]);
        assert!(!is_project(d.path()));
        lock_new_project(d.path()).unwrap();
    }
}
