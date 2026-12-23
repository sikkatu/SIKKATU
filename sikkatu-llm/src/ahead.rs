// SPDX-License-Identifier: AGPL-3.0-or-later
//! Answers asked ahead of an operation, held on the disk until it is over (PR 4.7).
//!
//! An operation asks a live model before it takes its project (PR 3.11), and its answers go
//! into `llm.jsonl` only when it takes them, with its journal line. A report of the ground
//! can take an hour of such answers, and until then they would be in memory alone: a
//! program killed meanwhile would lose them, paid for as they are. So each is written to
//! [`LLM_AHEAD`] as it comes, under a lock held until the operation is over. Then the file
//! is emptied, but only once all it holds is in `llm.jsonl`: what the operation did not
//! take goes there without a line. What a killed program left the next live client takes
//! in the same way. The limit of the project counts such an answer, and the same request
//! is served from it.

use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use crate::client::{keep_records, LLM_JSONL};
use crate::record::Record;
use crate::spend::{records_in, records_of};

/// The file of a project that holds answers asked ahead while their operation runs; empty
/// otherwise.
pub const LLM_AHEAD: &str = ".llm-ahead.jsonl";

/// Holds the answers asked ahead of one operation, from the first to the end of the
/// operation.
#[derive(Debug)]
pub struct Held {
    file: File,
    root: PathBuf,
}

impl Held {
    /// Starts to hold answers for the project `root`; none while another program holds its
    /// own there, or when nothing can be written: they are in memory alone then.
    pub(crate) fn start(root: &Path) -> Option<Held> {
        let file = locked(root, true)?;
        take_from(&file, root);
        Some(Held {
            file,
            root: root.to_path_buf(),
        })
    }

    pub(crate) fn add(&mut self, record: &Record) {
        let line = serde_json::to_string(record).expect("a record serialises");
        let _ = self
            .file
            .write_all(format!("{line}\n").as_bytes())
            .and_then(|()| self.file.sync_data());
    }
}

/// The operation is over, however it ended.
impl Drop for Held {
    fn drop(&mut self) {
        take_from(&self.file, &self.root);
    }
}

/// Takes what a killed program left in [`LLM_AHEAD`] of the project `root` into its
/// `llm.jsonl`; nothing while the program that wrote it still runs.
pub(crate) fn take_in(root: &Path) {
    if let Some(f) = locked(root, false) {
        take_from(&f, root);
    }
}

/// The file with its lock, or none when it is not there or another program has the lock.
fn locked(root: &Path, create: bool) -> Option<File> {
    let f = OpenOptions::new()
        .read(true)
        .append(true)
        .create(create)
        .open(root.join(LLM_AHEAD))
        .ok()?;
    f.try_lock().ok()?;
    Some(f)
}

/// Moves the answers of the file `f` holds locked into `llm.jsonl`, but for those that are
/// there already (the operation took them), and empties `f`. An answer that cannot be read
/// or written now stays where it is, for the next client.
fn take_from(mut f: &File, root: &Path) {
    let mut bytes = Vec::new();
    let read = f
        .seek(SeekFrom::Start(0))
        .and_then(|_| f.read_to_end(&mut bytes));
    if read.is_err() || bytes.is_empty() {
        return;
    }
    let mut left = records_of(&String::from_utf8_lossy(&bytes));
    let known = records_in(root, LLM_JSONL);
    left.retain(|r| !known.iter().any(|k| k.same_answer(r)));
    if keep_records(root, &left) {
        let _ = f.set_len(0);
    }
}
