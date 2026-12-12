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

/// Takes the project lock `.lock` of `dir`; `project-not-found` when there is no
/// such directory.
pub fn lock_project(dir: &Path, mode: LockMode) -> Result<Held, CallError> {
    if !dir.is_dir() {
        return Err(CallError::new(
            CallCode::ProjectNotFound,
            &[("project", dir.display().to_string())],
        ));
    }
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

    #[test]
    fn shared_locks_share_and_exclusive_waits() {
        let d = tempfile::tempdir().unwrap();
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
        let d = tempfile::tempdir().unwrap();
        FAKE_LOCK_ERROR.with(|c| c.set(Some(io::ErrorKind::Unsupported)));
        let e = lock_project(d.path(), LockMode::Shared).unwrap_err();
        FAKE_LOCK_ERROR.with(|c| c.set(None));
        assert_eq!(e.code, CallCode::BadRequest);
        assert_eq!(e.data["reason"], "lock-unsupported");
        assert!(unsupported(&io::Error::from_raw_os_error(38)));
    }
}
