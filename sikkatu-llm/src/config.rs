// SPDX-License-Identifier: AGPL-3.0-or-later
//! `inputs/local/llm.json`: the profiles of the model and where their keys are.
//!
//! ```json
//! {
//!   "mode": "live",
//!   "profile": "api",
//!   "profiles": {
//!     "api": { "format": "anthropic", "url": "https://api.anthropic.com",
//!              "model": "<model>", "key_env": "ANTHROPIC_API_KEY", "constrained": true },
//!     "local": { "format": "openai-compatible", "url": "http://127.0.0.1:8080/v1",
//!                "model": "<model>" }
//!   },
//!   "route": { "chat": "local" },
//!   "budget": { "tokens_per_project": 3000000 }
//! }
//! ```
//!
//! `mode` (`live` or `off`, `live` by default) is what the file says when neither the call
//! nor the launch names a mode; `profile` is the profile of every task (`api` by default)
//! that `route` gives no other (PR 4.7, [`crate::route`]). The class `vision` (pictures,
//! PR 3.9) goes to the profile of its row, else to the one `vision` names, else to
//! `profile`, and that profile must say `"images": true`. The key is read from the variable
//! `key_env` or from the file `key_file`, which must lie outside the project and be readable
//! by its owner only; a profile on this machine may have no key.
//!
//! `budget.tokens_per_project` is what the project may spend, tokens in and out together,
//! counted from the answers it keeps (PR 4.7, [`crate::spend`]): once it is spent, no
//! request goes to the network. The request that crosses the limit is answered: what an
//! answer costs is known when it is there. Without `tokens_per_project` there is no limit.
//!
//! The file is read again at every request (PR 4.7), so a limit raised or a row changed
//! while a dialogue is open holds from the next request on.
//!
//! What goes with a request depends on the model, not only on the format (PR 3.11):
//! `send_temperature` (no by default: the newer models of the Messages API and the
//! reasoning models of OpenAI refuse any temperature but their own, and a reasoning model
//! on a server of the user, decoding greedily at temperature 0, goes round in its thinking
//! until the token limit), `max_tokens_field` (`openai-compatible` only:
//! `max_completion_tokens` for the API of OpenAI), `max_tokens` (the token limit of an
//! answer in place of that of the request, PR 3.12), `retries` (repeats after 429, 5xx or a
//! broken connection) and `extra_body`: fields added to the body of every request, such as
//! the sampling a model asks for (`temperature`, `top_p`) or whether it thinks
//! (`chat_template_kwargs`, `reasoning_effort`); a field the program sets itself stays the
//! program's, and fields that change the form of the answer are refused.
//!
//! `private_http` lets a profile speak plain `http://` to a server in a private network
//! (PR 3.11): its address must be an IP of `10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`,
//! `100.64.0.0/10` or `fc00::/7`, never a name. The key goes in clear on that network, so
//! it is for a network that is encrypted itself (WireGuard, another VPN) or one the user
//! keeps alone.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::Value;

use crate::error::LlmError;
use crate::route::{RouteTable, Routed, TaskClass, TEMPERATURE_MAX};

/// Where the user describes the model.
pub const LLM_FILE: &str = "inputs/local/llm.json";

/// How the profile is spoken to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum Format {
    /// `POST {url}/v1/messages`, the key in `x-api-key`.
    #[serde(rename = "anthropic")]
    Messages,
    /// `POST {url}/chat/completions`, the key as a bearer token.
    #[serde(rename = "openai-compatible")]
    OpenAiCompatible,
}

/// One profile of `llm.json`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub format: Format,
    /// The base address: `https://...`, or `http://` on this machine (or in a private
    /// network with `private_http`).
    pub url: String,
    pub model: String,
    /// The environment variable that holds the key.
    #[serde(default)]
    pub key_env: Option<String>,
    /// A file outside the project that holds the key (mode 0600).
    #[serde(default)]
    pub key_file: Option<PathBuf>,
    /// The profile can force the schema of the answer.
    #[serde(default)]
    pub constrained: bool,
    /// `anthropic-version` of the requests (`2023-06-01` by default). From
    /// `2026-10-21` on the API takes no `temperature`, so none is sent.
    #[serde(default)]
    pub anthropic_version: Option<String>,
    /// Seconds for one exchange ([`TIMEOUT_S`] by default): the model thinks before it
    /// answers, and its thinking counts against the time too.
    #[serde(default)]
    pub timeout_s: Option<u64>,
    /// The model of the profile reads pictures (PR 3.9).
    #[serde(default)]
    pub images: bool,
    /// Whether a request carries the temperature of its template (PR 3.11): no by
    /// default. The newer models of the Messages API refuse any value but their own (400)
    /// under every version of the API, as do the reasoning models of OpenAI; a reasoning
    /// model on a server of the user decodes greedily at temperature 0 and goes round in its
    /// thinking until the token limit. Without it the server takes the sampling of the
    /// model, or the one `extra_body` names. With `anthropic_version` `2026-10-21` or later
    /// it is never sent. The record keeps the temperature of the request either way.
    #[serde(default)]
    pub send_temperature: Option<bool>,
    /// `openai-compatible` only: the field of the token limit, `max_tokens` (by default)
    /// or `max_completion_tokens` (the API of OpenAI: its reasoning models take no other).
    #[serde(default)]
    pub max_tokens_field: Option<TokensField>,
    /// How many times a request goes again after 429, 408, a 5xx or a broken connection
    /// ([`RETRIES`] by default, at most [`RETRIES_MAX`]); not after a timeout.
    #[serde(default)]
    pub retries: Option<u32>,
    /// Plain `http://` also to an IP of a private network (PR 3.11), not only to this
    /// machine: a server behind WireGuard or another VPN.
    #[serde(default)]
    pub private_http: bool,
    /// Fields added to the body of every request (PR 3.11): the sampling the model asks
    /// for (`"top_p": 0.95`), whether it thinks (`"chat_template_kwargs": {"enable_thinking":
    /// false}`, `"reasoning_effort": "low"`). A field the program sets itself (the model, the
    /// messages, the token limit, a temperature it sends, a forced schema) stays the
    /// program's; [`EXTRA_REFUSED`] are refused.
    #[serde(default)]
    pub extra_body: Option<serde_json::Map<String, Value>>,
    /// The token limit of one answer, thinking included (PR 3.12), in place of the limit
    /// of the request (16000 for a brief): higher for a model that thinks long (the
    /// owner's model wrote 15451 tokens on a description of 900 characters), lower for a
    /// server that takes no more. From [`MAX_TOKENS_MIN`] to [`MAX_TOKENS_MAX`].
    #[serde(default)]
    pub max_tokens: Option<u32>,
}

/// Fields `extra_body` may not hold: they change the form of the answer the program reads
/// (a stream, several answers, calls of tools instead of text).
pub const EXTRA_REFUSED: [&str; 7] = [
    "stream",
    "stream_options",
    "n",
    "tools",
    "tool_choice",
    "functions",
    "function_call",
];

/// The longest `extra_body`, as JSON text, in bytes.
pub const EXTRA_MAX: usize = 4096;

/// The seconds of one exchange when the profile names none.
pub const TIMEOUT_S: u64 = 300;
/// The repeats of a request when the profile names none.
pub const RETRIES: u32 = 2;
/// The most repeats a profile may ask for.
pub const RETRIES_MAX: u32 = 10;
/// The least token limit a profile may name.
pub const MAX_TOKENS_MIN: u32 = 1024;
/// The most token limit a profile may name.
pub const MAX_TOKENS_MAX: u32 = 200_000;

/// The field of a request of `openai-compatible` that carries the token limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum TokensField {
    #[serde(rename = "max_tokens")]
    MaxTokens,
    #[serde(rename = "max_completion_tokens")]
    MaxCompletionTokens,
}

impl TokensField {
    pub fn as_str(self) -> &'static str {
        match self {
            TokensField::MaxTokens => "max_tokens",
            TokensField::MaxCompletionTokens => "max_completion_tokens",
        }
    }
}

fn default_profile() -> String {
    "api".to_string()
}

/// What a project may spend on the model (PR 4.7).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Budget {
    /// Tokens in and out together, over the whole life of the project; no limit when not
    /// named.
    #[serde(default)]
    pub tokens_per_project: Option<u64>,
}

/// What `llm.json` says.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default = "default_profile")]
    pub profile: String,
    pub profiles: BTreeMap<String, Profile>,
    /// The profile of the class `vision` (PR 3.9); `profile` when not given. The short form
    /// of a row of `route`.
    #[serde(default)]
    pub vision: Option<String>,
    /// The profile, the temperature and the token limit of each class of tasks (PR 4.7).
    #[serde(default)]
    pub route: RouteTable,
    /// What the project may spend (PR 4.7).
    #[serde(default)]
    pub budget: Budget,
}

impl Config {
    /// The settings in `text`. The reason of a refusal names the line and column only: the
    /// parser's own words can quote a value of the file.
    pub fn from_json(text: &str) -> Result<Config, LlmError> {
        let c: Config = serde_json::from_str(text).map_err(|e| {
            LlmError::unavailable(format!(
                "{LLM_FILE} is not valid (line {}, column {})",
                e.line(),
                e.column()
            ))
        })?;
        if let Some(m) = &c.mode {
            if m != "live" && m != "off" {
                return Err(LlmError::unavailable(format!(
                    "{LLM_FILE}: mode is live or off"
                )));
            }
        }
        for (name, p) in &c.profiles {
            check_address(&p.url, p.private_http).map_err(|why| {
                LlmError::unavailable(format!("{LLM_FILE}: profile {name}: {why}"))
            })?;
            p.check().map_err(|why| {
                LlmError::unavailable(format!("{LLM_FILE}: profile {name}: {why}"))
            })?;
        }
        c.check_route()
            .map_err(|why| LlmError::unavailable(format!("{LLM_FILE}: {why}")))?;
        if c.budget.tokens_per_project == Some(0) {
            return Err(LlmError::unavailable(format!(
                "{LLM_FILE}: budget: tokens_per_project is above 0; leave it out for no limit"
            )));
        }
        Ok(c)
    }

    /// What the rows of `route` say together with the profiles they name; the reason when
    /// they disagree.
    fn check_route(&self) -> Result<(), String> {
        for (class, row) in &self.route {
            let at = |why: String| format!("route: {class}: {why}");
            let task = TaskClass::parse(class).ok_or_else(|| {
                let known: Vec<&str> = TaskClass::ALL.iter().map(|c| c.as_str()).collect();
                at(format!(
                    "no such class of tasks (there are {})",
                    known.join(", ")
                ))
            })?;
            if let Some(name) = &row.profile {
                if !self.profiles.contains_key(name) {
                    return Err(at(format!("no profile {name}")));
                }
                if task == TaskClass::Vision && self.vision.as_ref().is_some_and(|v| v != name) {
                    return Err(at("vision names another profile".to_string()));
                }
            }
            if let Some(t) = row.temperature {
                if !(0.0..=TEMPERATURE_MAX).contains(&t) {
                    return Err(at(format!("temperature is 0 to {TEMPERATURE_MAX}")));
                }
                if let Some(p) = self.profiles.get(self.profile_of(task)) {
                    p.takes_temperature().map_err(at)?;
                }
            }
            if let Some(m) = row.max_tokens {
                check_max_tokens(m).map_err(at)?;
            }
        }
        Ok(())
    }

    /// The settings of the project `root`, `None` when it has no `llm.json`.
    pub fn load(root: &Path) -> Result<Option<Config>, LlmError> {
        match std::fs::read_to_string(root.join(LLM_FILE)) {
            Ok(text) => Config::from_json(&text).map(Some),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(LlmError::unavailable(format!("{LLM_FILE}: {}", e.kind()))),
        }
    }

    /// The name of the profile of the class `task`: that of its row, for `vision` else the
    /// one `vision` names, else the one of the file.
    fn profile_of(&self, task: TaskClass) -> &str {
        let row = self.route.get(task.as_str());
        let short = self.vision.as_ref().filter(|_| task == TaskClass::Vision);
        row.and_then(|r| r.profile.as_ref())
            .or(short)
            .unwrap_or(&self.profile)
    }

    /// Where a request of the class `task` goes and what it goes with (PR 4.7); the
    /// profile of `vision` must read pictures.
    pub fn for_task(&self, task: TaskClass) -> Result<Routed<'_>, LlmError> {
        let name = self.profile_of(task);
        let (name, profile) = self
            .profiles
            .get_key_value(name)
            .ok_or_else(|| LlmError::unavailable(format!("{LLM_FILE}: no profile {name}")))?;
        if task == TaskClass::Vision && !profile.images {
            return Err(LlmError::unavailable(format!(
                "{LLM_FILE}: the profile {name} reads no pictures; a scanned page needs a profile with \"images\": true, named in \"vision\" or in the row vision of \"route\""
            )));
        }
        Ok(Routed {
            name,
            profile,
            row: self.route.get(task.as_str()),
        })
    }
}

/// Whether `m` is a token limit the file may name.
fn check_max_tokens(m: u32) -> Result<(), String> {
    if (MAX_TOKENS_MIN..=MAX_TOKENS_MAX).contains(&m) {
        Ok(())
    } else {
        Err(format!(
            "max_tokens is {MAX_TOKENS_MIN} to {MAX_TOKENS_MAX}"
        ))
    }
}

/// Whether requests may go to `url`: `https://` to any host, `http://` only to this
/// machine (`127.0.0.1`, `[::1]`, `localhost`) or, when `private_http`, to an IP of a
/// private network; no user name or password in the address.
pub fn check_address(url: &str, private_http: bool) -> Result<(), String> {
    let (scheme, rest) = url
        .split_once("://")
        .ok_or_else(|| "the address has no scheme".to_string())?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() {
        return Err("the address has no host".to_string());
    }
    if authority.contains('@') {
        return Err("the address holds a user name".to_string());
    }
    let host = if let Some(v6) = authority.strip_prefix('[') {
        v6.split(']').next().unwrap_or("")
    } else {
        authority.split(':').next().unwrap_or("")
    };
    match scheme {
        "https" => Ok(()),
        "http" if matches!(host, "127.0.0.1" | "::1" | "localhost") => Ok(()),
        "http" if private_http && is_private_ip(host) => Ok(()),
        "http" if private_http => Err(format!(
            "plain http only to this machine or an IP of a private network, not to {host}"
        )),
        "http" => Err(format!("plain http only to this machine, not to {host}")),
        other => Err(format!("the scheme {other} is not allowed")),
    }
}

/// Whether `host` is the IP of a private network: `10.0.0.0/8`, `172.16.0.0/12`,
/// `192.168.0.0/16`, the shared space `100.64.0.0/10` (Tailscale and other VPNs) or the
/// unique local `fc00::/7`. Not a name, which could resolve anywhere, and not link-local.
pub fn is_private_ip(host: &str) -> bool {
    match host.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V4(ip)) => {
            let [a, b, ..] = ip.octets();
            ip.is_private() || (a == 100 && (64..128).contains(&b))
        }
        Ok(std::net::IpAddr::V6(ip)) => ip.segments()[0] & 0xfe00 == 0xfc00,
        Err(_) => false,
    }
}

impl Profile {
    /// The key of the profile, if it has one. `project` is the project directory: a key
    /// file inside it is refused, as is one that others can read.
    pub fn key(&self, project: &Path) -> Result<Option<String>, LlmError> {
        if let Some(var) = &self.key_env {
            return match std::env::var(var) {
                Ok(v) if !v.trim().is_empty() => Ok(Some(v.trim().to_string())),
                _ => Err(LlmError::unavailable(format!(
                    "the variable {var} holds no key"
                ))),
            };
        }
        let Some(file) = &self.key_file else {
            return Ok(None);
        };
        let abs = std::path::absolute(file)
            .map_err(|e| LlmError::unavailable(format!("key file: {}", e.kind())))?;
        let inside = std::path::absolute(project)
            .map(|p| abs.starts_with(p))
            .unwrap_or(true);
        if inside {
            return Err(LlmError::unavailable(
                "the key file lies inside the project; keep it outside",
            ));
        }
        let meta = std::fs::metadata(&abs)
            .map_err(|e| LlmError::unavailable(format!("key file: {}", e.kind())))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = meta.permissions().mode() & 0o777;
            if mode & 0o077 != 0 {
                return Err(LlmError::unavailable(format!(
                    "the key file can be read by others (mode {mode:o}); chmod 600"
                )));
            }
        }
        #[cfg(not(unix))]
        let _ = meta;
        let text = std::fs::read_to_string(&abs)
            .map_err(|e| LlmError::unavailable(format!("key file: {}", e.kind())))?;
        let key = text.trim().to_string();
        if key.is_empty() {
            return Err(LlmError::unavailable("the key file is empty"));
        }
        Ok(Some(key))
    }

    /// What the fields of the profile say together; the reason when they disagree.
    fn check(&self) -> Result<(), String> {
        if self.format == Format::Messages && self.max_tokens_field.is_some() {
            return Err("max_tokens_field is for openai-compatible".to_string());
        }
        if self.format == Format::Messages
            && self.send_temperature == Some(true)
            && !self.version_takes_temperature()
        {
            return Err(format!(
                "send_temperature: API version {} takes no temperature",
                self.anthropic_version()
            ));
        }
        if self.retries.is_some_and(|r| r > RETRIES_MAX) {
            return Err(format!("retries is at most {RETRIES_MAX}"));
        }
        if self.timeout_s == Some(0) {
            return Err("timeout_s is above 0".to_string());
        }
        if let Some(m) = self.max_tokens {
            check_max_tokens(m)?;
        }
        if let Some(extra) = &self.extra_body {
            if let Some(k) = EXTRA_REFUSED.iter().find(|k| extra.contains_key(**k)) {
                return Err(format!(
                    "extra_body: {k} changes the form of the answer, it is not taken"
                ));
            }
            if Value::Object(extra.clone()).to_string().len() > EXTRA_MAX {
                return Err(format!("extra_body is longer than {EXTRA_MAX} bytes"));
            }
        }
        Ok(())
    }

    fn version_takes_temperature(&self) -> bool {
        // Dates compare as text.
        self.anthropic_version().as_str() < "2026-10-21"
    }

    /// Whether a temperature named for its requests may go to the profile; else why not.
    fn takes_temperature(&self) -> Result<(), String> {
        if self.format == Format::Messages && !self.version_takes_temperature() {
            return Err(format!(
                "temperature: API version {} takes none",
                self.anthropic_version()
            ));
        }
        if self.send_temperature == Some(false) {
            return Err("temperature: its profile says send_temperature false".to_string());
        }
        Ok(())
    }

    /// Whether `temperature` goes with a request of this profile.
    pub(crate) fn sends_temperature(&self) -> bool {
        match self.format {
            Format::OpenAiCompatible => self.send_temperature.unwrap_or(false),
            Format::Messages => {
                self.send_temperature.unwrap_or(false) && self.version_takes_temperature()
            }
        }
    }

    /// The field of the request that carries the token limit.
    pub(crate) fn tokens_field(&self) -> TokensField {
        match self.format {
            Format::Messages => TokensField::MaxTokens,
            Format::OpenAiCompatible => self.max_tokens_field.unwrap_or(TokensField::MaxTokens),
        }
    }

    pub(crate) fn retries(&self) -> u32 {
        self.retries.unwrap_or(RETRIES)
    }

    pub(crate) fn anthropic_version(&self) -> String {
        self.anthropic_version
            .clone()
            .unwrap_or_else(|| "2023-06-01".to_string())
    }

    pub(crate) fn timeout_s(&self) -> u64 {
        self.timeout_s.unwrap_or(TIMEOUT_S)
    }

    /// The token limit of an answer to a request that asks for `asked`.
    pub(crate) fn tokens(&self, asked: u32) -> u32 {
        self.max_tokens.unwrap_or(asked)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        for ok in [
            "https://api.anthropic.com",
            "https://example.org:8443/v1",
            "http://127.0.0.1:8080/v1",
            "http://localhost/v1",
            "http://[::1]:9000",
        ] {
            assert_eq!(check_address(ok, false), Ok(()), "{ok}");
            assert_eq!(check_address(ok, true), Ok(()), "{ok}");
        }
        for bad in [
            "http://example.org/v1",
            "http://192.168.1.5:8080",
            "ftp://127.0.0.1",
            "https://user:pw@example.org",
            "example.org",
            "https:///v1",
        ] {
            assert!(check_address(bad, false).is_err(), "{bad}");
        }
        // A private network: plain http to its IPs only with private_http, never to a
        // name, a public IP, a link-local one or with a user name.
        for private in [
            "http://192.168.220.2:30007/v1",
            "http://10.1.2.3/v1",
            "http://172.16.0.1:8000/v1",
            "http://172.31.255.254/v1",
            "http://100.64.0.7:8080/v1",
            "http://100.127.1.1/v1",
            "http://[fd12:3456::1]:8000/v1",
        ] {
            assert!(check_address(private, false).is_err(), "{private}");
            assert_eq!(check_address(private, true), Ok(()), "{private}");
        }
        for bad in [
            "http://example.org/v1",
            "http://server.lan:8000/v1",
            "http://8.8.8.8/v1",
            "http://172.32.0.1/v1",
            "http://100.128.0.1/v1",
            "http://169.254.169.254/v1",
            "http://[fe80::1]/v1",
            "http://[2001:db8::1]/v1",
            "http://user:pw@192.168.1.5/v1",
            "ftp://192.168.1.5",
        ] {
            assert!(check_address(bad, true).is_err(), "{bad}");
        }
        let err = check_address("http://8.8.8.8/v1", true).unwrap_err();
        assert!(err.contains("private network"), "{err}");
    }

    #[test]
    fn what_a_profile_adds_to_the_body() {
        let file = |extra: &str| {
            format!(
                r#"{{"profiles": {{"api": {{"format": "openai-compatible",
                    "url": "http://127.0.0.1:8080/v1", "model": "m", "extra_body": {extra}}}}}}}"#
            )
        };
        let c = Config::from_json(&file(
            r#"{"top_p": 0.95, "chat_template_kwargs": {"enable_thinking": false}}"#,
        ))
        .unwrap();
        let p = c.for_task(TaskClass::Extract).unwrap().profile;
        assert_eq!(p.extra_body.as_ref().unwrap()["top_p"], 0.95);
        // No temperature by default, for either format.
        assert!(!p.sends_temperature());
        for refused in EXTRA_REFUSED {
            let err = Config::from_json(&file(&format!(r#"{{"{refused}": true}}"#)))
                .unwrap_err()
                .to_string();
            assert!(err.contains(&format!("extra_body: {refused} ")), "{err}");
        }
        let long = format!(r#"{{"x": "{}"}}"#, "a".repeat(EXTRA_MAX));
        let err = Config::from_json(&file(&long)).unwrap_err().to_string();
        assert!(err.contains("longer than"), "{err}");
        assert!(Config::from_json(&file("[1]")).is_err());
    }

    #[test]
    fn a_private_network_is_named_by_the_profile() {
        let file = |extra: &str| {
            format!(
                r#"{{"profiles": {{"api": {{"format": "openai-compatible",
                    "url": "http://192.168.220.2:30007/v1", "model": "mimo-pro"{extra}}}}}}}"#
            )
        };
        let err = Config::from_json(&file("")).unwrap_err().to_string();
        assert!(err.contains("plain http only to this machine"), "{err}");
        let c = Config::from_json(&file(r#", "private_http": true"#)).unwrap();
        assert!(c.for_task(TaskClass::Chat).unwrap().profile.private_http);
        let err = Config::from_json(
            r#"{"profiles": {"api": {"format": "openai-compatible", "url": "http://gpu.lan/v1",
                "model": "m", "private_http": true}}}"#,
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("private network, not to gpu.lan"), "{err}");
    }

    #[test]
    fn the_file_is_read_with_its_profiles() {
        let c = Config::from_json(
            r#"{"profiles": {"api": {"format": "anthropic", "url": "https://api.anthropic.com",
                "model": "m", "key_env": "K", "constrained": true}},
                "route": {"extract": "api"}}"#,
        )
        .unwrap();
        let to = c.for_task(TaskClass::Extract).unwrap();
        let (name, p) = (to.name, to.profile);
        assert_eq!(name, "api");
        assert_eq!(p.format, Format::Messages);
        assert_eq!((p.timeout_s(), p.retries()), (TIMEOUT_S, RETRIES));
        assert_eq!(p.tokens_field(), TokensField::MaxTokens);
        // The Messages API gets no temperature unless the profile says so, and never from API
        // version 2026-10-21 on.
        assert!(!p.sends_temperature());
        let mut older = p.clone();
        older.send_temperature = Some(true);
        assert!(older.sends_temperature());
        older.anthropic_version = Some("2026-10-21".into());
        assert!(!older.sends_temperature());
        let local = Config::from_json(
            r#"{"profiles": {"o": {"format": "openai-compatible", "url": "https://api.openai.com/v1",
                "model": "o", "send_temperature": false, "max_tokens_field": "max_completion_tokens",
                "retries": 4}}}"#,
        )
        .unwrap();
        let o = &local.profiles["o"];
        assert!(!o.sends_temperature());
        assert_eq!(o.tokens_field(), TokensField::MaxCompletionTokens);
        assert_eq!(o.retries(), 4);
        assert_eq!((o.tokens(16000), p.tokens(16000)), (16000, 16000));
        let mut long = o.clone();
        long.max_tokens = Some(32000);
        assert_eq!(long.tokens(16000), 32000);
        for bad in [
            r#"{"profiles": {}, "mode": "on"}"#,
            r#"{"profiles": {"api": {"format": "anthropic", "url": "http://example.org", "model": "m"}}}"#,
            r#"{"profiles": {}, "extra": 1}"#,
            r#"{"profiles": {"api": {"format": "anthropic", "url": "https://a", "model": "m", "key": "SECRET-IN-FILE"}}}"#,
            r#"{"profiles": {"api": {"format": "anthropic", "url": "https://a", "model": "m", "max_tokens_field": "max_tokens"}}}"#,
            r#"{"profiles": {"api": {"format": "anthropic", "url": "https://a", "model": "m", "send_temperature": true, "anthropic_version": "2026-10-21"}}}"#,
            r#"{"profiles": {"api": {"format": "openai-compatible", "url": "https://a", "model": "m", "retries": 11}}}"#,
            r#"{"profiles": {"api": {"format": "openai-compatible", "url": "https://a", "model": "m", "timeout_s": 0}}}"#,
            r#"{"profiles": {"api": {"format": "openai-compatible", "url": "https://a", "model": "m", "max_tokens": 100}}}"#,
            r#"{"profiles": {"api": {"format": "openai-compatible", "url": "https://a", "model": "m", "max_tokens": 300000}}}"#,
        ] {
            match Config::from_json(bad) {
                Err(LlmError::Unavailable { reason }) => {
                    assert!(!reason.contains("SECRET"), "{reason}")
                }
                other => panic!("{bad}: {other:?}"),
            }
        }
        assert!(Config::from_json(r#"{"profiles": {}}"#)
            .unwrap()
            .for_task(TaskClass::Extract)
            .is_err());
    }

    #[test]
    fn pictures_go_to_the_profile_that_reads_them() {
        let c = Config::from_json(
            r#"{"profile": "local", "vision": "api", "profiles": {
                "api": {"format": "anthropic", "url": "https://api.anthropic.com", "model": "m", "images": true},
                "local": {"format": "openai-compatible", "url": "http://127.0.0.1:8080/v1", "model": "small"}}}"#,
        )
        .unwrap();
        assert_eq!(c.for_task(TaskClass::Extract).unwrap().name, "local");
        assert_eq!(c.for_task(TaskClass::Vision).unwrap().name, "api");
        // Without vision the active profile serves, if it reads pictures.
        let c = Config::from_json(
            r#"{"profile": "local", "profiles": {
                "local": {"format": "openai-compatible", "url": "http://127.0.0.1:8080/v1", "model": "small"}}}"#,
        )
        .unwrap();
        match c.for_task(TaskClass::Vision) {
            Err(LlmError::Unavailable { reason }) => assert!(reason.contains("images"), "{reason}"),
            other => panic!("{other:?}"),
        }
    }

    /// The table `route` (PR 4.7): a row is a profile or what the requests of its class go
    /// with; what it does not say, the profile says, and then the template.
    #[test]
    fn a_class_goes_where_its_row_says() {
        let file = |rest: &str| {
            format!(
                r#"{{"profile": "think", "profiles": {{
                    "think": {{"format": "openai-compatible", "url": "http://127.0.0.1:1/v1",
                              "model": "m", "max_tokens": 32000}},
                    "fast": {{"format": "openai-compatible", "url": "http://127.0.0.1:1/v1",
                             "model": "m", "images": true, "send_temperature": true}},
                    "new": {{"format": "anthropic", "url": "https://a", "model": "m",
                            "anthropic_version": "2026-10-21"}},
                    "fixed": {{"format": "openai-compatible", "url": "https://a", "model": "m",
                              "send_temperature": false}}}}{rest}}}"#
            )
        };
        let c = Config::from_json(&file(
            r#", "route": {"chat": "fast", "extract": {"temperature": 0.6, "max_tokens": 8000},
                "vision": {"profile": "fast", "max_tokens": 4000}, "write": {}}"#,
        ))
        .unwrap();
        // The profile, the temperature and the limit of each class, for a template that asks
        // for the temperature 0 and 16000 tokens.
        for (class, name, temperature, tokens) in [
            (TaskClass::Extract, "think", Some(0.6), 8000),
            (TaskClass::Vision, "fast", Some(0.0), 4000),
            (TaskClass::Zone, "think", None, 32000),
            (TaskClass::Choose, "think", None, 32000),
            (TaskClass::Write, "think", None, 32000),
            (TaskClass::Chat, "fast", Some(0.0), 16000),
        ] {
            let to = c.for_task(class).unwrap();
            assert_eq!(
                (to.name, to.temperature(0.0), to.tokens(16000)),
                (name, temperature, tokens),
                "{class}"
            );
            assert_eq!(TaskClass::parse(class.as_str()), Some(class));
        }
        // `vision` is the short form of its row; the two may not name two profiles.
        let c = Config::from_json(&file(
            r#", "vision": "fast", "route": {"vision": {"max_tokens": 4000}}"#,
        ))
        .unwrap();
        let to = c.for_task(TaskClass::Vision).unwrap();
        assert_eq!((to.name, to.tokens(16000)), ("fast", 4000));
        for (rest, why) in [
            (
                r#", "route": {"extrakt": "fast"}"#,
                "extrakt: no such class",
            ),
            (r#", "route": {"chat": "slow"}"#, "chat: no profile slow"),
            (
                r#", "route": {"chat": {"temperature": 2.5}}"#,
                "temperature is 0 to 2",
            ),
            (
                r#", "route": {"chat": {"max_tokens": 10}}"#,
                "max_tokens is 1024",
            ),
            (
                r#", "route": {"chat": {"profile": "new", "temperature": 1}}"#,
                "2026-10-21 takes none",
            ),
            (
                r#", "route": {"chat": {"profile": "fixed", "temperature": 1}}"#,
                "send_temperature false",
            ),
            (
                r#", "vision": "think", "route": {"vision": "fast"}"#,
                "vision names another",
            ),
            (r#", "route": {"chat": {"model": "m"}}"#, "is not valid"),
            (r#", "budget": {"tokens_per_project": 0}"#, "above 0"),
            (r#", "budget": {"tokens": 5}"#, "is not valid"),
            (r#", "budget": {"tokens_per_project": -5}"#, "is not valid"),
        ] {
            let err = Config::from_json(&file(rest)).unwrap_err().to_string();
            assert!(err.contains(why), "{rest}: {err}");
        }
        let c = Config::from_json(&file(r#", "budget": {"tokens_per_project": 3000000}"#)).unwrap();
        assert_eq!(c.budget.tokens_per_project, Some(3_000_000));
        assert_eq!(
            Config::from_json(&file("")).unwrap().budget,
            Budget::default()
        );
    }
}
