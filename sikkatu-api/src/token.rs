// SPDX-License-Identifier: AGPL-3.0-or-later
//! The token of the server (PR 6.7): one line of a file that only its owner reads. A client
//! sends it in the header `Authorization: Bearer TOKEN`.
//!
//! Nothing prints it: neither the command that makes it, nor a refusal, nor the log of the
//! server. A request that carries it anywhere else than in that header is refused
//! ([`Token::is_in`]) before the journal or an answer could repeat it.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::Path;

use sikkatu_ops::{sha256_hex, CallCode, CallError};

/// The shortest token, in characters.
pub const TOKEN_MIN: usize = 32;

/// The longest file of a token, in bytes.
const FILE_MAX: u64 = 4096;

/// The token a client has to know.
pub struct Token(String);

fn refused(reason: &str, file: &Path, more: &[(&str, String)]) -> CallError {
    let mut params = vec![("file", file.display().to_string())];
    params.extend_from_slice(more);
    CallError::with_reason(CallCode::BadRequest, reason, &params)
}

impl Token {
    /// The token of `file`: one line of at least [`TOKEN_MIN`] printable characters without
    /// spaces, in a file closed to everybody but its owner.
    pub fn read(file: &Path) -> Result<Token, CallError> {
        let missing = || refused("token-missing", file, &[]);
        let short = || refused("token-short", file, &[("n", TOKEN_MIN.to_string())]);
        let opened = File::open(file).map_err(|_| missing())?;
        let meta = opened.metadata().map_err(|_| missing())?;
        if !meta.is_file() {
            return Err(missing());
        }
        let mode = meta.permissions().mode() & 0o777;
        if mode & 0o077 != 0 {
            let mode = format!("{mode:03o}");
            return Err(refused("token-mode", file, &[("mode", mode)]));
        }
        let mut text = String::new();
        opened
            .take(FILE_MAX + 1)
            .read_to_string(&mut text)
            .map_err(|_| short())?;
        let line = text.strip_suffix('\n').unwrap_or(&text);
        let line = line.strip_suffix('\r').unwrap_or(line);
        let fits = (TOKEN_MIN..=FILE_MAX as usize).contains(&line.len())
            && line.bytes().all(|b| b.is_ascii_graphic());
        if fits {
            Ok(Token(line.to_string()))
        } else {
            Err(short())
        }
    }

    /// What a program of this device sends with its requests.
    pub(crate) fn text(&self) -> &str {
        &self.0
    }

    /// Whether `given` is the token.
    pub fn is(&self, given: &str) -> bool {
        same(&self.0, given)
    }

    /// Whether the token stands somewhere in `bytes`. This too takes the same time whatever
    /// part of it is there: a client is asked before it has shown the token.
    pub fn is_in(&self, bytes: &[u8]) -> bool {
        let ours = self.0.as_bytes();
        let same = |w: &[u8]| w.iter().zip(ours).fold(0, |d, (a, b)| d | (a ^ b)) == 0;
        bytes
            .windows(ours.len())
            .fold(false, |found, w| found | same(w))
    }
}

/// Whether `given` is the secret `ours`. How long this takes says nothing of how much of it was
/// right: the hashes of the two are compared, and to the end.
pub(crate) fn same(ours: &str, given: &str) -> bool {
    let (ours, given) = (sha256_hex(ours.as_bytes()), sha256_hex(given.as_bytes()));
    let pairs = ours.as_str().bytes().zip(given.as_str().bytes());
    pairs.fold(0, |differ, (a, b)| differ | (a ^ b)) == 0
}

/// Makes `file` with a new token: 32 random bytes as hex digits. A file that exists is left
/// as it is: the programs that hold its token would lose it.
pub fn new_token(file: &Path) -> Result<(), CallError> {
    let failed = |e: io::Error| {
        let params = [
            ("path", file.display().to_string()),
            ("detail", e.to_string()),
        ];
        CallError::with_reason(CallCode::BadRequest, "cannot-write", &params)
    };
    let mut random = [0u8; 32];
    File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut random))
        .map_err(failed)?;
    let text: String = random.iter().map(|b| format!("{b:02x}")).collect();
    let mut made = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(file)
        .map_err(|e| match e.kind() {
            io::ErrorKind::AlreadyExists => refused("token-exists", file, &[]),
            _ => failed(e),
        })?;
    // Read back as the server will read it: a file system that keeps no modes (the shared
    // storage of Android) would show the token to every program.
    writeln!(made, "{text}")
        .and_then(|()| made.sync_all())
        .map_err(failed)
        .and_then(|()| Token::read(file).map(|_| ()))
        .inspect_err(|_| {
            let _ = fs::remove_file(file);
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reason(e: CallError) -> String {
        assert_eq!(e.code.exit_code(), 2);
        assert!(!e.message.contains('{'), "{}", e.message);
        e.data["reason"].as_str().unwrap().to_string()
    }

    fn read(file: &Path) -> Result<Token, String> {
        Token::read(file).map_err(reason)
    }

    #[test]
    fn a_new_token_is_read_back_and_never_replaced() {
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join("token");
        new_token(&file).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        assert_eq!(
            fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let token = read(&file).unwrap();
        let word = text.trim_end();
        assert_eq!(word.len(), 64);
        assert!(token.is(word));
        for other in ["", &word[1..], &word.to_uppercase(), &format!("{word} ")] {
            assert!(!token.is(other), "{other:?}");
        }
        assert!(token.is_in(format!("{{\"text\":\"{word}\"}}").as_bytes()));
        assert!(!token.is_in(&word.as_bytes()[1..]));

        assert_eq!(new_token(&file).map_err(reason), Err("token-exists".into()));
        assert_eq!(fs::read_to_string(&file).unwrap(), text);
        let other = d.path().join("other");
        new_token(&other).unwrap();
        assert_ne!(fs::read_to_string(&other).unwrap(), text);
        let nowhere = d.path().join("no/token");
        assert_eq!(
            new_token(&nowhere).map_err(reason),
            Err("cannot-write".into())
        );
    }

    #[test]
    fn a_file_that_holds_no_token_is_refused() {
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join("token");
        let put = |text: &[u8], mode: u32| {
            let _ = fs::remove_file(&file);
            fs::write(&file, text).unwrap();
            fs::set_permissions(&file, fs::Permissions::from_mode(mode)).unwrap();
            read(&file).map(|t| t.0)
        };
        assert_eq!(read(&file).map(|t| t.0), Err("token-missing".into()));
        assert_eq!(read(d.path()).map(|t| t.0), Err("token-missing".into()));
        let word = "a".repeat(TOKEN_MIN);
        for text in [word.clone(), format!("{word}\n"), format!("{word}\r\n")] {
            assert_eq!(put(text.as_bytes(), 0o600), Ok(word.clone()));
        }
        assert_eq!(put(word.as_bytes(), 0o400), Ok(word.clone()));
        for mode in [0o640, 0o604, 0o660, 0o777] {
            assert_eq!(put(word.as_bytes(), mode), Err("token-mode".into()));
        }
        for text in [
            word[1..].to_string(),
            format!("{word} b"),
            format!("{word}\n{word}\n"),
            format!("{word}\n\n"),
            "\u{e9}".repeat(TOKEN_MIN),
            "a".repeat(FILE_MAX as usize + 1),
        ] {
            assert_eq!(
                put(text.as_bytes(), 0o600),
                Err("token-short".into()),
                "{text:?}"
            );
        }
        assert_eq!(put(&[0xff; TOKEN_MIN], 0o600), Err("token-short".into()));
    }
}
