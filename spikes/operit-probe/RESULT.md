# S-OPERIT: how Operit reaches Sikkatu on the tablet

Probe: `spikes/operit-probe` (outside the workspace). One binary, `probe`, plays Sikkatu on
every route Operit has to it; an Operit package (`operit/sikkatu_probe.js`) plays the agent on
routes B and C; `probe.log` records every call with its `actor` and `channel`; `probe report`
turns the log into the S-OPERIT table.

Status: **done.** Run on the tablet on 2026-12-10 and 2026-12-11: aarch64, Ubuntu 24.04 in the
PRoot of Operit, glibc 2.39, rustc 1.99.0, Operit 1.12.2, SikkatuCAD 1.3.1. All eight checks
work. Report: `out/run.aarch64.md`; log: `out/probe.aarch64.log`. The route for Sikkatu is B,
then A, with C as the fallback (Decisions); the owner confirmed the decisions on 2026-12-11.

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

| # | check | result |
| --- | --- | --- |
| 1 | binary in the Linux of Operit | **works.** Built there in 8 s (1.05 MB, no missing libraries); `ops.catalog` answers from the terminal. |
| 2 | `File::lock` | **works in the Linux of Operit** (`/root`, f2fs): exclusive blocks, shared + shared, 202 journal lines from four writers with an unbroken chain. **Not on shared storage** (`/sdcard`, fuseblk): `flock` fails with "Function not implemented" (ENOSYS); a `create_new` pid file works there. |
| 3 | route A: MCP | **works, with setup by hand** (below). Operit's client (`helper-for-sikkatu-probe` 1.0.0, through its bridge) sends `initialize` with 2025-11-25, never `server/discover`, and no `progressToken`. Russian descriptions and arguments arrive intact; argument types come as declared (integer, boolean, object, array, string). `design_run` is refused with `gate-blocked` and the chat shows it. `wait` 70 s is cut by the client at 60.08 s: `MCP error -32001: Request timed out`, with a cancel notification at 60.06 s. |
| 4 | route B: HTTP from an Operit package | **works.** The package's HTTP tool reaches `127.0.0.1:8790` (cleartext is allowed). Summary, echo and refusal arrive byte for byte; 401 without the token. A synchronous 70 s call completes (the package sets its read time-out). A 70 s job is polled to the end (14 polls); a job the model started was polled by the model itself (3 polls, done at 87 s). |
| 5 | route C: terminal | **works.** `hiddenExec` returns after 70 s; 1 MiB of stdout, all 16384 lines in order, in 0.4 s; exit code 6 comes back as data; stderr is merged into the output; no hang. |
| 6 | `actor` and `channel` | **works.** Every MCP and HTTP call is `agent`. On the command line a call is `agent` unless both stdin and stdout are a terminal; in Operit's visible terminal (a PTY) a call without `--as-agent` is `user`, as the rule says. |
| 7 | tool permissions in Operit | **works.** A global level (Allowed, Ask, Forbid) and per-tool exceptions. With Ask, the call raised a dialog ("Always allow" puts the tool on the allowed list). A tool on the forbidden list was refused before it reached the probe. |
| 8 | SikkatuCAD API from the Linux of Operit | **works.** `/health`, `PUT` of `probe.dxf` and `folder.json`, the list with the same sha256. `/health` answers 10 minutes later with SikkatuCAD in the background and the display off, and the probe's own server is alive too. The folder shows in SikkatuCAD's Inbox under its Russian title. |

## What the tablet added to the source reading

Operit 1.12.2 is the release on the tablet; some of what is below is already different in
Operit's master (2026-12-10), which no release carries yet.

- **Setting up a stdio MCP server by hand.** A server with a plain command counts as installed
  only with a folder `/sdcard/Download/Operit/mcp_plugins/<id>/` and a non-empty
  `~/mcp_plugins/<id>` in the Linux; it runs with that directory as its working directory.
  Import writes `connectionType: httpStream` into the server's metadata, which 1.12.2 reads only
  for remote servers. (Master runs an absolute command as is since 2026-11-04.)
- **The bridge does not start by itself.** It needs node, and in 1.12.2 pnpm, in the Linux of
  Operit, and after every restart of Operit it had to be started by hand:
  `node ~/bridge/index.js 8752`. When nothing listens on 8752 the app tries 8751 (the SSH
  variant), so the error names that port.
- **The bridge stops an idle server** after 300 s without requests and starts it again on the
  next one.
- **The package HTTP tool sends a desktop Chrome `User-Agent`;** the package names itself in
  `X-Sikkatu-Via`.
- **`hiddenExec` resolved with exit code 6** instead of rejecting, as its documentation says a
  non-zero exit does.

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

Confirmed by the owner on 2026-12-11.

1. **Route: B first, A second, C as the fallback.** Route A works (check 3), and MCP is the
   standard, typed way. But on Operit 1.12.2 route A needs node, pnpm, a marker folder and a start
   of the bridge by hand after every restart of Operit, and it cuts every call at 60 s. Route B
   needs only the package and `sikkatu serve`. So the Operit plugin of Sikkatu is a package over
   HTTP. `sikkatu mcp` is built as planned and documented for the clients that run it. It becomes
   the first route when an Operit release starts its bridge by itself and lets a call run longer;
   the owner asked the Operit developers for both on 2026-12-11. The terminal route stays as the
   fallback and for diagnosis.
2. **Long operations never hold a call open.** Over MCP a call ends at 60 s on Operit (other
   clients have limits of their own), and Operit sends no progress token that could stretch it.
   Over MCP the long operations (plan generation, solving, design iterations, export, texts
   from the model) answer at once with a job, read with a job tool. Jobs live outside the MCP server process, because Operit
   stops that process after 300 s without requests. Over HTTP `?async=1` stays as planned: a model
   polled a job on its own.
3. **Both MCP eras stay.** Operit 1.12.2 uses `initialize` with 2025-11-25; the stateless
   2026-07-28 era is for other clients. Tool names with `_` work; Operit shows them as
   `<server>:<tool>`.
4. **Projects live in the Linux of Operit only.** `File::lock` works there and not on shared
   storage. Sikkatu refuses a projects directory on a file system without `File::lock`, with a
   plain message, instead of falling back to a pid file. Files for SikkatuCAD go over its HTTP
   API, so nothing needs shared storage.
5. **Who calls.** The rule holds: in a PTY without `--as-agent` the caller is a person. The
   package and the MCP server are always the agent. Operit's own terminal tool is set to Forbid
   or Ask for the model (Operit has both, check 7). No extra gate file is needed for Operit: its
   Forbid stops a tool before it runs, and Sikkatu's gate refused `design.run` on every route.
6. **HTTP server.** A body comes with `Content-Length`; a chunked body is refused, not read as
   empty. The server reads no meaning into `User-Agent`.
7. **Command line through the terminal.** The reply is the last line of stdout and progress goes
   to stderr; Operit merges the two, and the package takes the last reply line. Exit codes come
   back as data.
8. **SikkatuCAD.** Files reach the screen through SikkatuCAD's HTTP API: it works from the Linux
   of Operit, outlives the screen for at least 10 minutes, and its Inbox shows the folder with
   its title. Opening files by hand is only the fallback.
