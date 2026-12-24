// SPDX-License-Identifier: AGPL-3.0-or-later
//! An outside program run within limits (PR 3.11): `cadtool` of SikkatuCAD, and suanPan for
//! the second calculation of a house (PR 4.5). A program that hangs, eats the memory, fills the
//! disk or floods its output must not take the tablet down with it, and it must not see the keys
//! of the user.
//!
//! * Time: at most [`Limits::time`], and no longer than the caller wants it ([`run_in`]); then
//!   the program and every process it started are stopped (`SIGKILL` to its process group: it
//!   runs in a group of its own).
//! * Memory and files: `ulimit -v` and `ulimit -f` of the shell that starts it, set before
//!   the program runs (a shell, since this workspace has no unsafe code to call
//!   `setrlimit` itself).
//! * Output: at most [`Limits::output`] bytes on each of stdout and stderr; past that the
//!   program is stopped.
//! * Environment: only the variables of [`ENV_KEPT`]; a key in the environment of
//!   Sikkatu (`ANTHROPIC_API_KEY`, a token) does not reach it.
//! * Place: a program that writes files gets a folder of its own ([`run_in`]), and that folder
//!   for its home too, so what it keeps for itself stays there.

use std::ffi::{OsStr, OsString};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// The variables of the environment a program gets; every other one is left out.
pub const ENV_KEPT: [&str; 5] = ["PATH", "HOME", "TMPDIR", "LANG", "LC_ALL"];

/// What a program may take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// The time of the whole run.
    pub time: Duration,
    /// The address space, bytes.
    pub memory: u64,
    /// The largest file it may write, bytes.
    pub file: u64,
    /// The most bytes it may print on stdout, and on stderr.
    pub output: usize,
}

/// The limits of `cadtool` (proposed): five minutes, 4 GiB, files and output up to 64 MiB.
/// A release of a house meshes in seconds and its report is a few kilobytes.
pub const CADTOOL_LIMITS: Limits = Limits {
    time: Duration::from_secs(300),
    memory: 4 << 30,
    file: 64 << 20,
    output: 64 << 20,
};

/// What a program printed and how it ended.
#[derive(Debug)]
pub struct Output {
    pub status: ExitStatus,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

/// Why a run gave no output.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunError {
    /// The program could not be started.
    Start(String),
    /// The shell could not set the limits; the program did not run.
    Limits(String),
    /// The time ran out; the program and its processes were stopped.
    Time(Duration),
    /// It printed more than the limit; it was stopped.
    Output(usize),
    /// The caller asked for it no more; it was stopped.
    Unwanted,
}

impl std::fmt::Display for RunError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RunError::Start(e) => write!(f, "could not start: {e}"),
            RunError::Limits(e) => write!(f, "the limits could not be set: {e}"),
            RunError::Time(t) => write!(
                f,
                "no answer in {} s; stopped with every process it started",
                t.as_secs()
            ),
            RunError::Output(n) => write!(f, "printed more than {n} bytes; stopped"),
            RunError::Unwanted => write!(f, "stopped on request"),
        }
    }
}

/// Whether `p` is a file this process may run.
pub fn runnable(p: &Path) -> bool {
    let Ok(m) = std::fs::metadata(p) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        m.is_file() && m.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        m.is_file()
    }
}

/// The program named by `name`: a path (relative ones from `base`, the project directory) or,
/// without a `/`, a name looked up in `PATH`. `None` when there is no such file or it may not
/// be run.
pub fn find_program(name: &str, base: &Path) -> Option<PathBuf> {
    if name.is_empty() {
        return None;
    }
    if name.contains('/') {
        let p = base.join(name);
        return runnable(&p).then_some(p);
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|d| d.join(name))
        .find(|p| runnable(p))
}

/// The variables of `vars` a program gets: those of [`ENV_KEPT`].
pub fn clean_env(vars: impl Iterator<Item = (OsString, OsString)>) -> Vec<(OsString, OsString)> {
    vars.filter(|(k, _)| ENV_KEPT.iter().any(|kept| OsStr::new(kept) == k))
        .collect()
}

/// The shell that sets the limits and becomes the program: `$1` the address space in
/// KiB, `$2` the file size in blocks of 512 bytes (a shell that counts in KiB allows
/// twice that), then the program and its arguments.
const LIMITS_SH: &str = "ulimit -v \"$1\" || { echo 'sikkatu-limits: ulimit -v' >&2; exit 125; }; \
ulimit -f \"$2\" || { echo 'sikkatu-limits: ulimit -f' >&2; exit 125; }; shift 2; exec \"$@\"";

/// The marker of a shell that could not set the limits.
const LIMITS_FAILED: &str = "sikkatu-limits: ulimit";

/// What one output of a program has given so far, and whether it has ended.
#[derive(Default)]
struct Pipe {
    got: Mutex<Vec<u8>>,
    done: AtomicBool,
}

/// Reads `from` into `pipe` up to `cap` bytes; past that it sets `over` and stops
/// reading (the program then gets a broken pipe).
fn reader(mut from: impl Read + Send + 'static, cap: usize, over: Arc<AtomicBool>) -> Arc<Pipe> {
    let pipe = Arc::new(Pipe::default());
    let p = Arc::clone(&pipe);
    thread::spawn(move || {
        let mut buf = [0u8; 64 * 1024];
        loop {
            match from.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let mut got = p.got.lock().unwrap_or_else(|e| e.into_inner());
                    if got.len() + n > cap {
                        over.store(true, Ordering::SeqCst);
                        break;
                    }
                    got.extend_from_slice(&buf[..n]);
                }
            }
        }
        p.done.store(true, Ordering::SeqCst);
    });
    pipe
}

/// What `pipe` gave, once it ended or `wait` passed: a process that left the group of
/// the program may still hold the pipe, and it is not waited for.
fn take(pipe: &Pipe, wait: Duration) -> Vec<u8> {
    let until = Instant::now() + wait;
    while !pipe.done.load(Ordering::SeqCst) && Instant::now() < until {
        thread::sleep(Duration::from_millis(10));
    }
    std::mem::take(&mut *pipe.got.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Stops the process group of `child` (it leads one of its own), then the child itself.
fn stop(child: &mut Child) {
    #[cfg(unix)]
    {
        let _ = Command::new("sh")
            .arg("-c")
            .arg("kill -9 -\"$0\"")
            .arg(child.id().to_string())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let _ = child.kill();
}

/// Runs `program` with `args` within `limits`, waits for it and gives what it printed.
pub fn run_limited(program: &Path, args: &[&OsStr], limits: &Limits) -> Result<Output, RunError> {
    run(program, args, None, limits, &|| false)
}

/// The same in the folder `dir`, which is its home as well, until `unwanted` says that nobody
/// waits for it any more.
pub fn run_in(
    dir: &Path,
    program: &Path,
    args: &[&OsStr],
    limits: &Limits,
    unwanted: &dyn Fn() -> bool,
) -> Result<Output, RunError> {
    // A relative path would be looked for from the folder.
    let from_here = |p: &Path| std::path::absolute(p).map_err(|e| RunError::Start(e.to_string()));
    let dir = from_here(dir)?;
    run(&from_here(program)?, args, Some(&dir), limits, unwanted)
}

fn run(
    program: &Path,
    args: &[&OsStr],
    dir: Option<&Path>,
    limits: &Limits,
    unwanted: &dyn Fn() -> bool,
) -> Result<Output, RunError> {
    #[cfg(unix)]
    let mut cmd = {
        use std::os::unix::process::CommandExt;
        let mut c = Command::new("sh");
        c.arg("-c")
            .arg(LIMITS_SH)
            .arg("sikkatu-limits")
            .arg((limits.memory / 1024).max(1).to_string())
            .arg((limits.file / 512).max(1).to_string())
            .arg(program)
            .args(args);
        c.process_group(0);
        c
    };
    #[cfg(not(unix))]
    let mut cmd = {
        let mut c = Command::new(program);
        c.args(args);
        c
    };
    cmd.env_clear()
        .envs(clean_env(std::env::vars_os()))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(dir) = dir {
        cmd.current_dir(dir).env("HOME", dir);
    }
    let mut child = cmd.spawn().map_err(|e| RunError::Start(e.to_string()))?;
    let over = Arc::new(AtomicBool::new(false));
    let out = reader(
        child.stdout.take().expect("piped"),
        limits.output,
        Arc::clone(&over),
    );
    let err = reader(
        child.stderr.take().expect("piped"),
        limits.output,
        Arc::clone(&over),
    );
    let deadline = Instant::now() + limits.time;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {}
            Err(e) => {
                stop(&mut child);
                return Err(RunError::Start(e.to_string()));
            }
        }
        if over.load(Ordering::SeqCst) {
            stop(&mut child);
            let _ = child.wait();
            return Err(RunError::Output(limits.output));
        }
        if unwanted() {
            stop(&mut child);
            let _ = child.wait();
            return Err(RunError::Unwanted);
        }
        if Instant::now() >= deadline {
            stop(&mut child);
            let _ = child.wait();
            return Err(RunError::Time(limits.time));
        }
        thread::sleep(Duration::from_millis(20));
    };
    // What the program left running in its group goes too.
    stop(&mut child);
    let stdout = take(&out, Duration::from_secs(2));
    let stderr = take(&err, Duration::from_secs(2));
    if over.load(Ordering::SeqCst) {
        return Err(RunError::Output(limits.output));
    }
    if status.code() == Some(125) && String::from_utf8_lossy(&stderr).contains(LIMITS_FAILED) {
        return Err(RunError::Limits(
            String::from_utf8_lossy(&stderr).trim().to_string(),
        ));
    }
    Ok(Output {
        status,
        stdout,
        stderr,
    })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// A shell script `name` with `body` in `dir`, ready to run.
    fn script(dir: &Path, name: &str, body: &str) -> std::path::PathBuf {
        let p = dir.join(name);
        std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p
    }

    fn small(time_ms: u64) -> Limits {
        Limits {
            time: Duration::from_millis(time_ms),
            memory: 2 << 30,
            file: 1 << 20,
            output: 1 << 20,
        }
    }

    /// Whether the process `pid` is gone (or only waits to be reaped).
    fn gone(pid: &str) -> bool {
        for _ in 0..100 {
            match std::fs::read_to_string(format!("/proc/{pid}/stat")) {
                Err(_) => return true,
                Ok(s)
                    if s.rsplit(')')
                        .next()
                        .unwrap_or("")
                        .trim_start()
                        .starts_with('Z') =>
                {
                    return true
                }
                Ok(_) => thread::sleep(Duration::from_millis(20)),
            }
        }
        false
    }

    #[test]
    fn a_program_over_its_time_is_stopped_with_its_children() {
        let d = tempfile::tempdir().unwrap();
        let pid_file = d.path().join("child.pid");
        let p = script(d.path(), "hang", "sleep 60 &\necho $! > \"$1\"\nsleep 60");
        let start = Instant::now();
        let e = run_limited(&p, &[pid_file.as_os_str()], &small(500)).unwrap_err();
        assert_eq!(e, RunError::Time(Duration::from_millis(500)));
        assert!(start.elapsed() < Duration::from_secs(10));
        let pid = std::fs::read_to_string(&pid_file).unwrap();
        assert!(gone(pid.trim()), "the child {pid} still runs");
        assert!(e.to_string().contains("stopped"), "{e}");
    }

    #[test]
    fn the_output_of_a_program_is_limited() {
        let d = tempfile::tempdir().unwrap();
        let p = script(d.path(), "flood", "while :; do echo 0123456789abcdef; done");
        let e = run_limited(&p, &[], &small(20_000)).unwrap_err();
        assert_eq!(e, RunError::Output(1 << 20));
    }

    #[test]
    fn a_program_that_writes_gets_a_folder() {
        let d = tempfile::tempdir().unwrap();
        script(d.path(), "write", "echo here > made\necho \"$HOME\"");
        let dir = d.path().join("work");
        std::fs::create_dir(&dir).unwrap();
        let no = || false;
        let out = run_in(&dir, &d.path().join("write"), &[], &small(20_000), &no).unwrap();
        assert!(out.status.success());
        assert_eq!(std::fs::read_to_string(dir.join("made")).unwrap(), "here\n");
        let home = String::from_utf8(out.stdout).unwrap();
        assert_eq!(Path::new(home.trim()), dir);
        // A folder that is not there: the program does not run at all.
        let none = d.path().join("none");
        let e = run_in(&none, &d.path().join("write"), &[], &small(20_000), &no).unwrap_err();
        assert!(matches!(e, RunError::Start(_)), "{e}");
        // Nobody waits for it any more.
        let long = script(d.path(), "long", "sleep 60");
        let start = Instant::now();
        let e = run_in(&dir, &long, &[], &small(20_000), &|| true).unwrap_err();
        assert_eq!(e, RunError::Unwanted);
        assert!(start.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn a_program_gets_a_clean_environment_and_its_limits() {
        let d = tempfile::tempdir().unwrap();
        let p = script(d.path(), "show", "env\necho \"vmem=$(ulimit -v)\"");
        let out = run_limited(&p, &[], &small(20_000)).unwrap();
        assert!(out.status.success());
        let text = String::from_utf8(out.stdout).unwrap();
        // The shell adds its own few; nothing else of the environment of Sikkatu.
        let added = ["PWD", "SHLVL", "_", "OLDPWD"];
        for line in text.lines().filter(|l| !l.starts_with("vmem=")) {
            let name = line.split('=').next().unwrap();
            assert!(
                ENV_KEPT.contains(&name) || added.contains(&name),
                "{name} reached the program"
            );
        }
        assert!(
            text.contains(&format!("vmem={}", (2u64 << 30) / 1024)),
            "{text}"
        );
        // The filter keeps only the variables of the list.
        let vars = [
            ("PATH", "/bin"),
            ("ANTHROPIC_API_KEY", "k"),
            ("SIKKATU_TOKEN", "t"),
        ]
        .map(|(k, v)| (OsString::from(k), OsString::from(v)));
        assert_eq!(
            clean_env(vars.into_iter()),
            [(OsString::from("PATH"), OsString::from("/bin"))]
        );
    }
}
