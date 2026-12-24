// SPDX-License-Identifier: AGPL-3.0-or-later
//! `inputs/local/tools.json`: where the outside programs are and how the release is
//! checked by SikkatuCAD. The user writes it, no operation does; it may hold the token of the
//! HTTP API of SikkatuCAD (`cad_api`, for this project alone: [`crate::exchange`]), so it is
//! readable by its owner only (mode 0600) and nothing of it but the choice of the view goes
//! into a reply or the journal.
//!
//! `cad` picks the core of SikkatuCAD for the check `mesh`:
//!
//! * `auto` (the default): `cadtool` when it is named and can be run, else the core in
//!   this process when the build has the feature `cad-lib`, else none (the check is
//!   skipped with `no-cad-view`);
//! * `tool`, `lib`: that one, and a refusal `cad-view-missing` when it is not there;
//! * `off`: none.
//!
//! `cadtool` is a path (a relative one from the project directory) or a name looked up in
//! `PATH`. So is `suanpan`, the program of the second calculation of a house
//! ([`crate::second`], PR 4.5); `off` in its place is none. `publish_keep` is how many models
//! that went to SikkatuCAD stay in `runs/published/`. `xc` belongs to a later phase and is only
//! read here, so a file written for it now stays valid.

use std::fs;
use std::io;
use std::path::Path;

use serde::Deserialize;
use sikkatu_verify::cad_api::CadApi;
use sikkatu_verify::{cad_lib, CadTool, CadView};

use crate::call::CallError;
use crate::ops::op_failed;

/// Where the user names the outside programs.
pub const TOOLS_FILE: &str = "inputs/local/tools.json";

/// How the release is checked by SikkatuCAD.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CadMode {
    #[default]
    Auto,
    Tool,
    Lib,
    Off,
}

impl CadMode {
    pub fn as_str(self) -> &'static str {
        match self {
            CadMode::Auto => "auto",
            CadMode::Tool => "tool",
            CadMode::Lib => "lib",
            CadMode::Off => "off",
        }
    }
}

/// How to reach the HTTP API of SikkatuCAD, as a file of the user says it. The token leaves
/// this struct for the client of that API only: it has no `Debug` that would print it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CadLink {
    pub port: u16,
    token: String,
}

impl CadLink {
    /// The link in `file`; none when it is no such file, or others can read it.
    pub fn read(file: &Path) -> Option<CadLink> {
        private(&fs::metadata(file).ok()?).ok()?;
        serde_json::from_str(&fs::read_to_string(file).ok()?).ok()
    }

    /// The client that speaks with SikkatuCAD.
    pub fn api(&self) -> CadApi {
        CadApi::new(self.port, &self.token)
    }
}

impl std::fmt::Debug for CadLink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CadLink")
            .field("port", &self.port)
            .field("token", &"<hidden>")
            .finish()
    }
}

/// The settings of `tools.json`.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tools {
    #[serde(default)]
    pub cad: CadMode,
    pub cadtool: Option<String>,
    pub cad_api: Option<CadLink>,
    pub publish_keep: Option<u64>,
    pub suanpan: Option<String>,
    pub xc: Option<String>,
}

/// Whether only its owner can read a file; else its mode.
fn private(meta: &fs::Metadata) -> Result<(), u32> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = meta.permissions().mode() & 0o777;
        if mode & 0o077 != 0 {
            return Err(mode);
        }
    }
    #[cfg(not(unix))]
    let _ = meta;
    Ok(())
}

/// Why `tools.json` was not taken.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToolsError {
    /// Readable by others than its owner.
    Mode(u32),
    /// Not JSON or not these keys: where the parser stopped. The text of the parser is
    /// not kept, because it can quote a value of the file.
    Invalid {
        line: usize,
        column: usize,
    },
    Unreadable(String),
}

impl Tools {
    /// The settings in `text`.
    pub fn from_json(text: &str) -> Result<Tools, ToolsError> {
        serde_json::from_str(text).map_err(|e| ToolsError::Invalid {
            line: e.line(),
            column: e.column(),
        })
    }

    /// The settings of the project `root`: the defaults when it has no `tools.json`.
    pub fn load(root: &Path) -> Result<Tools, ToolsError> {
        let path = root.join(TOOLS_FILE);
        let meta = match fs::metadata(&path) {
            Ok(m) => m,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Tools::default()),
            Err(e) => return Err(ToolsError::Unreadable(e.kind().to_string())),
        };
        private(&meta).map_err(ToolsError::Mode)?;
        let text =
            fs::read_to_string(&path).map_err(|e| ToolsError::Unreadable(e.kind().to_string()))?;
        Tools::from_json(&text)
    }

    /// The core of SikkatuCAD these settings choose for the project `root`, or `None`;
    /// the error is the `cad` asked for that is not there.
    pub fn cad_view(&self, root: &Path) -> Result<Option<Box<dyn CadView>>, CadMode> {
        let tool = || {
            self.cadtool
                .as_deref()
                .and_then(|name| CadTool::find(name, root))
                .map(|p| Box::new(CadTool::new(p)) as Box<dyn CadView>)
        };
        match self.cad {
            CadMode::Off => Ok(None),
            CadMode::Tool => tool().map(Some).ok_or(CadMode::Tool),
            CadMode::Lib => cad_lib().map(Some).ok_or(CadMode::Lib),
            CadMode::Auto => Ok(tool().or_else(cad_lib)),
        }
    }
}

/// The settings of the project `root` as `op` sees them: the refusals `tools-json-mode`,
/// `tools-json-invalid` and `tools-json-unreadable` when the file was not taken.
pub fn tools_for(op: &str, root: &Path) -> Result<Tools, CallError> {
    Tools::load(root).map_err(|e| match e {
        ToolsError::Mode(mode) => {
            op_failed(op, "tools-json-mode", &[("mode", format!("{mode:o}"))])
        }
        ToolsError::Invalid { line, column } => op_failed(
            op,
            "tools-json-invalid",
            &[("line", line.to_string()), ("column", column.to_string())],
        ),
        ToolsError::Unreadable(why) => op_failed(op, "tools-json-unreadable", &[("detail", why)]),
    })
}

/// The core of SikkatuCAD for the project `root` as `op` sees it: the refusals of
/// [`tools_for`], and `cad-view-missing` when the one asked for is not there.
pub fn cad_view_for(op: &str, root: &Path) -> Result<Option<Box<dyn CadView>>, CallError> {
    tools_for(op, root)?
        .cad_view(root)
        .map_err(|m| op_failed(op, "cad-view-missing", &[("cad", m.as_str().to_string())]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_takes_known_keys_only_and_hides_the_token() {
        let t = Tools::from_json(
            r#"{"cad": "tool", "cadtool": "/opt/cadtool", "cad_api": {"port": 8765, "token": "abc"},
                "publish_keep": 5, "suanpan": "/opt/suanPan", "xc": "xc"}"#,
        )
        .unwrap();
        assert_eq!(t.cad, CadMode::Tool);
        assert_eq!(t.cad_api.as_ref().unwrap().port, 8765);
        assert!(!format!("{t:?}").contains("abc"));
        assert_eq!(Tools::from_json("{}").unwrap().cad, CadMode::Auto);
        for text in [
            "{",
            r#"{"cad": "maybe"}"#,
            r#"{"cadtol": "/opt/cadtool"}"#,
            r#"{"cad_api": "abc"}"#,
        ] {
            assert!(
                matches!(Tools::from_json(text), Err(ToolsError::Invalid { .. })),
                "{text}"
            );
        }
    }

    #[test]
    fn off_and_missing_views() {
        let d = tempfile::tempdir().unwrap();
        let off = Tools::from_json(r#"{"cad": "off", "cadtool": "/bin/sh"}"#).unwrap();
        assert!(off.cad_view(d.path()).unwrap().is_none());
        let tool = Tools::from_json(r#"{"cad": "tool", "cadtool": "no/such/cadtool"}"#).unwrap();
        assert_eq!(tool.cad_view(d.path()).err(), Some(CadMode::Tool));
        let auto = Tools::from_json(r#"{"cadtool": "no/such/cadtool"}"#).unwrap();
        assert_eq!(
            auto.cad_view(d.path()).unwrap().is_some(),
            sikkatu_verify::LIB_BUILT
        );
        let lib = Tools::from_json(r#"{"cad": "lib"}"#).unwrap();
        assert_eq!(lib.cad_view(d.path()).is_ok(), sikkatu_verify::LIB_BUILT);
        // No file: the defaults.
        assert_eq!(Tools::load(d.path()).unwrap().cad, CadMode::Auto);
    }
}
