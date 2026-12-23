// SPDX-License-Identifier: AGPL-3.0-or-later
//! The servers of Sikkatu, for programs that call it from outside: HTTP ([`http`], PR 6.7);
//! MCP comes with PR 6.8.
//!
//! A server is one more interface over [`sikkatu_ops::dispatch`]: it reads a request, says
//! who called (always the agent) and through what, and gives the reply back. The gates, the
//! journal and the lock of the project are not its business, so nothing here can go around
//! them.

pub mod http;
mod jobs;
mod multipart;
pub mod token;
mod wire;

pub use http::{Limits, Server, Settings, ADDRESS};
pub use token::{new_token, Token, TOKEN_MIN};
