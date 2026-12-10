// SPDX-License-Identifier: AGPL-3.0-or-later
//! S-OPERIT probe: the four ways Operit can reach Sikkatu on the tablet, with stand-in
//! operations instead of the real ones.
//!
//! - `probe call OP`: the command line (route C runs it in the terminal of Operit);
//! - `probe mcp`: an MCP server over stdio (route A, Operit's MCP settings);
//! - `probe serve`: the HTTP server on `127.0.0.1` (route B, a package of Operit calls it);
//! - `probe lock DIR`: `File::lock` between two processes, in Linux of Operit and in the shared
//!   storage of Android;
//! - `probe cad`: the HTTP-API of SikkatuCAD from Linux of Operit.
//!
//! Every call and event goes to `probe.log` with `actor` and `channel`; `probe report` turns
//! the log into the report of the run.
pub mod cad;
pub mod client;
pub mod http;
pub mod journal;
pub mod lock;
pub mod mcp;
pub mod ops;
pub mod report;
pub mod texts;
pub mod util;
