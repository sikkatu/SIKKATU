// SPDX-License-Identifier: AGPL-3.0-or-later
//! `sikkatu mcp`: the Model Context Protocol ([`crate::mcp`]) by the input and the output of
//! a program its client starts for itself (PR 6.8). A message is a line of JSON; the output
//! has the messages of the server and nothing else.
//!
//! The end of the server. A client closes the input, waits for a second or two, and then
//! kills the program, whatever that is doing: when the client is closed itself, or when it
//! has asked nothing for some minutes. A call that it got the name of a job for is to be
//! ended all the same. So the server works in a process apart ([`apart`]), and the one the
//! client started only passes on what is said. Killed, it closes the input of the server; and
//! the server, once its input is closed, ends what it has begun ([`serve`]) and goes.

use std::io::{self, BufRead, ErrorKind, Read, Write};
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::{mpsc, Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use sikkatu_ops::{utc_now, CallError};

use crate::calls::{Calls, Settings};
use crate::mcp::{Client, Mcp, Message};
use crate::wire::word;

/// How long the end of a server waits for its log to be read whole; for a client that does
/// not read it, no longer.
pub const LOG_ENDS: Duration = Duration::from_secs(2);

/// Answers the client that writes to `input` and reads `output` until it closes the input,
/// then ends the calls that were begun.
pub fn serve(
    settings: Settings,
    mut input: impl BufRead,
    output: impl Write + Send,
) -> Result<(), CallError> {
    let mcp = Mcp::new(Arc::new(Calls::open(settings)?));
    let output = Mutex::new(output);
    let (mcp, output) = (&mcp, &output);
    thread::scope(|s| loop {
        let mut line = Vec::new();
        if !matches!(input.read_until(b'\n', &mut line), Ok(n) if n > 0) {
            break;
        }
        if line.trim_ascii().is_empty() {
            continue;
        }
        let message = mcp.read(&line, None);
        // The calls go beside each other and beside the rest, which is answered in turn.
        if message.calls() {
            s.spawn(move || answer(mcp, &message, output));
        } else {
            answer(mcp, &message, output);
        }
    });
    mcp.calls.jobs.all_done();
    Ok(())
}

/// The client at the output.
struct Reader<'a, W>(&'a Mutex<W>);

impl<W: Write> Reader<'_, W> {
    /// A client that has closed its end hears nothing more; the call it asked for goes on.
    fn say(&self, line: &str) {
        let mut out = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = out
            .write_all(format!("{line}\n").as_bytes())
            .and_then(|()| out.flush());
    }
}

impl<W: Write> Client for Reader<'_, W> {
    fn tell(&mut self, notice: &str) {
        self.say(notice);
    }

    /// It is there until it closes the input, and what it has asked for until then is
    /// answered.
    fn is_left(&self) -> bool {
        false
    }
}

fn answer<W: Write>(mcp: &Mcp, message: &Message, output: &Mutex<W>) {
    let began = Instant::now();
    let mut client = Reader(output);
    let answered = mcp.answer(message, &mut client);
    if let Some(text) = &answered.text {
        client.say(text);
    }
    (mcp.calls.settings.log)(&format!(
        "{} mcp {} {} {} {} ms",
        utc_now().as_str(),
        word(&answered.about.op),
        word(&answered.about.project),
        answered.status,
        began.elapsed().as_millis(),
    ));
}

/// Runs the server `command` in a process that is not stopped together with this one, and
/// passes on what is said between it and the client of this one, until it ends. Gives back its
/// exit code.
pub fn apart(command: &mut Command) -> io::Result<i32> {
    let mut server = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        // Some clients stop the whole group of the program they started.
        .process_group(0)
        .spawn()?;
    let input = server.stdin.take().expect("a pipe");
    let output = server.stdout.take().expect("a pipe");
    let log = server.stderr.take().expect("a pipe");
    thread::spawn(move || pass_on(io::stdin(), input));
    let (reads, read) = mpsc::channel::<()>();
    thread::spawn(move || {
        pass_on(log, io::stderr());
        drop(reads);
    });
    pass_on(output, io::stdout());
    let code = server.wait()?.code().unwrap_or(1);
    let _ = read.recv_timeout(LOG_ENDS);
    Ok(code)
}

/// Passes on what comes from `from`, at once, until either end is closed.
fn pass_on(mut from: impl Read, mut to: impl Write) {
    let mut piece = vec![0; 64 * 1024];
    loop {
        let sent = match from.read(&mut piece) {
            Ok(0) => return,
            Ok(n) => to.write_all(&piece[..n]).and_then(|()| to.flush()),
            Err(e) if e.kind() == ErrorKind::Interrupted => Ok(()),
            Err(e) => Err(e),
        };
        if sent.is_err() {
            return;
        }
    }
}
