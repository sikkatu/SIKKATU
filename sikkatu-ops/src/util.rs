// SPDX-License-Identifier: AGPL-3.0-or-later
//! Small helpers: the UTC clock of a call, crash points for tests, durable file writes
//! (temporary file, `sync_all`, rename, `sync_all` of the directory) and lines added to a
//! file of JSON lines.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use sikkatu_model::Timestamp;

/// The time of a call: UTC, whole seconds. Operations have no clock of their own; the
/// journal line keeps this time, so replay gives the same `model_hash`.
pub fn utc_now() -> Timestamp {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    timestamp_from_unix(secs)
}

/// `2026-01-01T00:00:00Z` for seconds since 1970 (proleptic Gregorian calendar).
pub fn timestamp_from_unix(secs: u64) -> Timestamp {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    // Civil date from days since 1970-01-01 (H. Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    let text = format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem / 60 % 60,
        rem % 60
    );
    Timestamp::parse(&text).expect("a formatted UTC time")
}

/// The crash point named by `SIKKATU_FAILPOINT`, read at every check: a test sets it
/// for the child process it means to crash. Only a build with `debug_assertions` (the
/// tests, a debug build) reads it: a released binary cannot be cut short by the
/// environment.
pub fn failpoint(name: &str) -> bool {
    cfg!(debug_assertions) && std::env::var("SIKKATU_FAILPOINT").as_deref() == Ok(name)
}

/// Ends the process at once, as a power cut would: no destructors, no flushing.
pub fn crash() -> ! {
    std::process::abort()
}

/// Writes `bytes` to `path` so that a crash leaves either the old file or the new one:
/// a temporary file beside it, `sync_all`, rename over `path`, `sync_all` of the
/// directory.
pub fn write_durable(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "no file name"))?;
    let tmp = dir.join(format!("{}.tmp", name.to_string_lossy()));
    {
        let mut f = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    fs::rename(&tmp, path)?;
    sync_dir(dir)
}

/// Appends `line` to a file of JSON lines, made when it is not there. A crash can cut the
/// last line in the middle: the new one then begins on a line of its own, so that only the
/// cut one is lost.
pub fn append_line(path: &Path, line: &str) -> io::Result<File> {
    let mut f = OpenOptions::new()
        .create(true)
        .read(true)
        .append(true)
        .open(path)?;
    let mut text = String::with_capacity(line.len() + 2);
    if f.seek(SeekFrom::End(0))? > 0 {
        f.seek(SeekFrom::End(-1))?;
        let mut last = [0u8];
        f.read_exact(&mut last)?;
        if last != *b"\n" {
            text.push('\n');
        }
    }
    text.push_str(line);
    text.push('\n');
    f.write_all(text.as_bytes())?;
    Ok(f)
}

/// `sync_all` of a directory, so a rename in it reaches the disk.
pub fn sync_dir(dir: &Path) -> io::Result<()> {
    File::open(dir)?.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unix_seconds_to_utc() {
        assert_eq!(timestamp_from_unix(0).as_str(), "1970-01-01T00:00:00Z");
        assert_eq!(
            timestamp_from_unix(951_782_400).as_str(),
            "2000-02-29T00:00:00Z"
        );
        assert_eq!(
            timestamp_from_unix(1_798_761_599).as_str(),
            "2026-12-31T23:59:59Z"
        );
        assert_eq!(
            timestamp_from_unix(1_767_225_600).as_str(),
            "2026-01-01T00:00:00Z"
        );
        let now = utc_now();
        assert!(now.as_str() > "2026-01-01T00:00:00Z");
    }

    #[test]
    fn a_line_goes_after_a_cut_one() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.jsonl");
        append_line(&p, "one").unwrap();
        append_line(&p, "two").unwrap();
        assert_eq!(fs::read(&p).unwrap(), b"one\ntwo\n");
        fs::write(&p, b"one\ntw").unwrap();
        append_line(&p, "three").unwrap();
        assert_eq!(fs::read(&p).unwrap(), b"one\ntw\nthree\n");
    }

    #[test]
    fn durable_write_replaces_the_file() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("project.json");
        write_durable(&p, b"one").unwrap();
        write_durable(&p, b"two").unwrap();
        assert_eq!(fs::read(&p).unwrap(), b"two");
        assert!(!d.path().join("project.json.tmp").exists());
    }
}
