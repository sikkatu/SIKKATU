# S-OPERIT: how Operit reaches Sikkatu on the tablet

Probe: `spikes/operit-probe` (outside the workspace). One binary, `probe`, plays Sikkatu on
every route Operit has to it; an Operit package (`operit/sikkatu_probe.js`) plays the agent on
routes B and C; `probe.log` records every call with its `actor` and `channel`; `probe report`
turns the log into the S-OPERIT table.

Status: **written, checked on x86_64, waiting for the tablet run.** The table below is filled
from `out/run.aarch64.md` after that run.

## The probe

| command | what it is |
| --- | --- |
| `probe call OP [--args JSON] [--project NAME] [--as-agent] [--via TEXT]` | the command line Sikkatu will have: one JSON reply line on stdout, the exit code by the call-code table (0, 2, 4, 6) |
| `probe mcp` | an MCP server over stdio: tools `model_summary`, `design_run`, `wait`, `big`, `echo`; both protocol eras (`initialize` up to 2025-11-25, and the stateless 2026-07-28 with `server/discover`) |
| `probe serve [--port 8790]` | HTTP on 127.0.0.1 with a bearer token: `GET /health` (no token), `GET /ops`, `POST /call`, `POST /call?async=1` -> `GET /jobs/<id>`, `POST /note` |
| `probe lock DIR` | `File::lock` between processes: exclusive blocks, shared + shared, 202 journal lines from four writers, `create_new` pid file |
| `probe cad` | SikkatuCAD's HTTP API from the Linux of Operit: `/health`, `PUT` a file and `folder.json`, the file list with sha256 |
| `probe note`, `probe answer`, `probe report` | facts the package and the person add to the log, and the report |

Operations: `ops.catalog`, `model.summary` (a Russian text with the characters that break
first in a wrong encoding), `design.run` (closed to the agent: `gate-blocked`, exit 4, HTTP 403),
`wait` (up to 600 s, progress every 5 s), `big` (up to 8 MiB of numbered 64-byte lines),
`echo` (arguments and their JSON types), `fail` (`op-failed`, exit 6, HTTP 422). The Russian
texts live in `texts.json`, compiled in.

`actor`: `agent` for HTTP and MCP; for the command line `agent` unless both stdin and stdout
are a terminal and neither `--as-agent` nor `SIKKATU_AS_AGENT=1` is given.

## The run on the tablet

Everything runs in the terminal of Operit (its Linux), from the repository:

1. `bash spikes/operit-probe/run.sh` — builds, checks 1 and 2, makes `~/sikkatu-probe/`
   (token, wrapper `probe`, `mcp.json`, `probe.log`), starts `probe serve`, copies
   `sikkatu_probe.js` and `sikkatu-probe-mcp.json` to `/sdcard/Download`.
2. Operit: MCP server from `mcp.json` (route A); the package imported (routes B and C); the chat
   prompts; the permission settings (check 7).
3. `bash spikes/operit-probe/run.sh cad`, then `bash spikes/operit-probe/run.sh cad-later`
   (check 8).
4. `bash spikes/operit-probe/run.sh report` — the questions only a person can answer, then
   `out/run.aarch64.md` (Cyrillic as `\u{...}` escapes) and `out/probe.aarch64.log` (as it
   arrived), both committed.

## Result

| # | check | how | result |
| --- | --- | --- | --- |
| 1 | binary in the Linux of Operit | `cargo build` there; `probe call ops.catalog` from the terminal | after the run |
| 2 | `File::lock` in the Linux of Operit and in shared storage | `probe lock` in `~/sikkatu-probe/lock` and `/sdcard/Download/sikkatu-probe-lock` | after the run |
| 3 | route A: MCP | Operit starts `probe mcp`; the chat calls `model_summary`, `design_run`, `wait` 70 s, `echo` | after the run |
| 4 | route B: HTTP from an Operit package | `http_call` (Cyrillic both ways, refusal, 401), `http_wait_sync`, `http_async` (70 s job, polled), `http_async_start` + `http_job` driven by the model | after the run |
| 5 | route C: terminal | `term_catalog`, `term_wait` (70 s), `term_big` (1 MiB, 16384 lines in order), `term_fail` (exit 6) | after the run |
| 6 | `actor` and `channel` | every call in `probe.log`; `term_actor`: no flag, hidden terminal and visible terminal | after the run |
| 7 | tool permissions in Operit | what Operit asks for MCP and package tools; a tool set to Forbid | after the run |
| 8 | SikkatuCAD API from the Linux of Operit | `probe cad` now; `/health` 10 minutes after SikkatuCAD left the screen and the display went off | after the run |

## What the Operit source says (AAswordman/Operit at `a3613c8`, 2026-12-10)

The run confirms or refutes these; they come from reading the code, not from a device.

MCP (route A):

- Operit's MCP client is a Node bridge in its own Linux terminal (127.0.0.1:8752); it starts
  stdio servers with `@modelcontextprotocol/sdk`, so the app, the bridge and `probe serve` share
  one loopback.
- The SDK speaks the `initialize` era, newest 2025-11-25, and never sends `server/discover`.
- `callTool` keeps the SDK default of 60 s; progress notifications do not extend it (the bridge's
  own limit is 180 s). A tool call longer than 60 s fails in the chat even though the server
  goes on; `wait` 70 s shows it.
- Only `content` reaches the model; `structuredContent` is dropped; `isError: true` becomes a
  failed tool call carrying the joined text. The probe puts the whole reply in `content` text.
- Only top-level schema properties are kept; string values are converted by the declared type
  and `object` parameters are parsed from JSON strings (`echo` shows what arrives).
- An absolute `command` runs as is, with the command's directory as the working directory;
  stderr is inherited.

HTTP (route B):

- `network_security_config.xml` allows cleartext, so `http://127.0.0.1` works from the app.
- The package HTTP tool (OkHttp) sends a desktop-browser `User-Agent`; the package names itself
  in `X-Sikkatu-Via`. It sends `Content-Length` for a body, no `Origin`, and returns any status
  with its body. Defaults: connect 15 s, read 20 s; the package sets its own read time-out.
- A package script may run up to 1800 s.

Terminal (route C):

- `terminal.hiddenExec` runs without a PTY, default time-out 120 s; exit 0 resolves, a time-out
  resolves with `timedOut`, any other exit rejects with the result (`output`, `exitCode`) in
  `error.data`. `terminal.exec` runs in a visible PTY session.

Permissions (check 7):

- Levels Allow, Ask, Forbid per tool name; the default is Ask. They are checked when the model
  calls a tool (MCP or package), not for the calls a package makes inside its own script
  (HTTP, terminal, sleep).

## Checked on x86_64

`cargo test --release` in `spikes/operit-probe`: 16 unit tests and 8 end-to-end tests
(command line codes and journal, MCP in both eras with a cancelled call, HTTP routes, tokens,
jobs, 413 and 411, the token file rules, `File::lock` in a local directory, SikkatuCAD against a
stand-in, the Operit package against the probe's texts and port). CI runs them in the
`spike-operit` job. The package itself was also run against the probe with a stand-in for
Operit's `Tools` (Node, not committed): every tool, the 70 s waits included, gave the expected
facts; the stand-in is not Operit, so this checks the package's own logic only.

## Decisions

After the run.
