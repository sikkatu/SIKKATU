# S-OPERIT on aarch64

Probe 0.1.0, `probe.log`: 151 lines from 2026-12-10T16:32:11.425Z to 2026-12-11T14:05:20.056Z.
Torn lines: 0; lines written without the lock: 0.

Cyrillic is written as `\u{...}` escapes here (Markdown in the repository stays English); `probe.<arch>.log` has it as it arrived.

## Draft of the S-OPERIT table

| # | check | result | from the log |
| --- | --- | --- | --- |
| 1 | binary in Linux of Operit | works | ops.catalog from the command line: 4 ok |
| 2 | File::lock | works | Linux of Operit: true; shared storage: flock false, .lock.pid true |
| 3 | route A: MCP | works | initialize: 2024-11-05 -> 2024-11-05; model_summary ok: true; design_run refused: true; text in chat right: true |
| 4 | route B: HTTP | works | call from the Operit package: true; Cyrillic same: true; longest job read after 87 s |
| 5 | route C: terminal | works | catalog: true; wait >= 60 s: true; 1 MB whole: true; exit code 6 seen: true |
| 6 | actor and channel | works | cli/agent: 13, cli/user: 2, http/agent: 10, mcp/agent: 9 |
| 7 | tool permissions | works | permission_mcp: Allowed globally; with Ask on model_summary: dialog shown, user pressed Always allow; permission_package: no; Allowed globally; permission_terminal: no; Allowed globally; forbid_works: y |
| 8 | SikkatuCAD from Linux | works | now: true; >= 10 min after the screen was closed: true; seen in the Inbox: true |

## 1. Binary

- arch: aarch64
- rustc: rustc 1.99.0 (b940084d7 2026-09-28)
- build_s: 8
- bytes: 1053640
- glibc: 2.39
- ldd_missing: 0
- kernel: 6.6.118-android15-8-gc4127a25dcf3-ab15863337-4k
- `ops.catalog` from the command line: ok true, actor agent, exit 0, stdin/stdout terminal true/false
- `ops.catalog` from the command line: ok true, actor agent, exit 0, stdin/stdout terminal true/false
- `ops.catalog` from the command line: ok true, actor agent, exit 0, stdin/stdout terminal false/false
- `ops.catalog` from the command line: ok true, actor agent, exit 0, stdin/stdout terminal false/false

## 2. File::lock

| where | dir | filesystem | flock | exclusive blocks | shared + shared | journal 202 lines | .lock.pid | errors |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| linux | `/root/sikkatu-probe/lock` | f2fs | true | blocked | acquired | true (202 lines, seq true, chain true) | true |  |
| shared | `/sdcard/Download/sikkatu-probe-lock` | fuseblk | false | - | - | false (0 lines, seq true, chain true) | true | lock .lock: Function not implemented (os error 38); lock .lock: Function not implemented (os error 38); lock .lock: Function not implemented (os error 38); lock .lock: Function not implemented (os error 38); worker said "" |

## 3. Route A: MCP over stdio

- `initialize`: protocol 2024-11-05 (answered 2024-11-05), client {"name":"manual-test","version":"0"}
- client capabilities: `{}`
- `initialize`: protocol 2025-11-25 (answered 2025-11-25), client {"name":"helper-for-sikkatu-probe","version":"1.0.0"}
- client capabilities: `{}`
- `initialize`: protocol 2025-11-25 (answered 2025-11-25), client {"name":"helper-for-sikkatu-probe","version":"1.0.0"}
- client capabilities: `{}`
- `initialize`: protocol 2025-11-25 (answered 2025-11-25), client {"name":"helper-for-sikkatu-probe","version":"1.0.0"}
- client capabilities: `{}`
- `initialize`: protocol 2025-11-25 (answered 2025-11-25), client {"name":"helper-for-sikkatu-probe","version":"1.0.0"}
- client capabilities: `{}`
- `initialize`: protocol 2025-11-25 (answered 2025-11-25), client {"name":"helper-for-sikkatu-probe","version":"1.0.0"}
- client capabilities: `{}`
- `initialize`: protocol 2025-11-25 (answered 2025-11-25), client {"name":"helper-for-sikkatu-probe","version":"1.0.0"}
- client capabilities: `{}`
- `initialize`: protocol 2025-11-25 (answered 2025-11-25), client {"name":"helper-for-sikkatu-probe","version":"1.0.0"}
- client capabilities: `{}`
- `initialize`: protocol 2025-11-25 (answered 2025-11-25), client {"name":"helper-for-sikkatu-probe","version":"1.0.0"}
- client capabilities: `{}`
- `server/discover` requests: 0
- server started: cwd `/home/sikkatu-work/SIKKATU`, args `["/home/sikkatu-work/SIKKATU/spikes/operit-probe/target/release/probe","--log","/root/sikkatu-probe/probe.log","mcp"]`
- server started: cwd `/home/sikkatu-work/SIKKATU`, args `["/home/sikkatu-work/SIKKATU/spikes/operit-probe/target/release/probe","--log","/root/sikkatu-probe/probe.log","mcp"]`
- server started: cwd `/home/sikkatu-work/SIKKATU`, args `["/home/sikkatu-work/SIKKATU/spikes/operit-probe/target/release/probe","--log","/root/sikkatu-probe/probe.log","mcp"]`
- server started: cwd `/home/sikkatu-work/SIKKATU`, args `["/home/sikkatu-work/SIKKATU/spikes/operit-probe/target/release/probe","--log","/root/sikkatu-probe/probe.log","mcp"]`
- server started: cwd `/home/sikkatu-work/SIKKATU`, args `["/home/sikkatu-work/SIKKATU/spikes/operit-probe/target/release/probe","--log","/root/sikkatu-probe/probe.log","mcp"]`
- server started: cwd `/root/mcp_plugins/sikkatu-probe`, args `["/home/sikkatu-work/SIKKATU/spikes/operit-probe/target/release/probe","--log","/root/sikkatu-probe/probe.log","mcp"]`
- server started: cwd `/root/mcp_plugins/sikkatu-probe`, args `["/home/sikkatu-work/SIKKATU/spikes/operit-probe/target/release/probe","--log","/root/sikkatu-probe/probe.log","mcp"]`
- server started: cwd `/root/mcp_plugins/sikkatu-probe`, args `["/home/sikkatu-work/SIKKATU/spikes/operit-probe/target/release/probe","--log","/root/sikkatu-probe/probe.log","mcp"]`
- server started: cwd `/root/mcp_plugins/sikkatu-probe`, args `["/home/sikkatu-work/SIKKATU/spikes/operit-probe/target/release/probe","--log","/root/sikkatu-probe/probe.log","mcp"]`
- server started: cwd `/root/mcp_plugins/sikkatu-probe`, args `["/home/sikkatu-work/SIKKATU/spikes/operit-probe/target/release/probe","--log","/root/sikkatu-probe/probe.log","mcp"]`
- server started: cwd `/root/mcp_plugins/sikkatu-probe`, args `["/home/sikkatu-work/SIKKATU/spikes/operit-probe/target/release/probe","--log","/root/sikkatu-probe/probe.log","mcp"]`
- server started: cwd `/root/mcp_plugins/sikkatu-probe`, args `["/home/sikkatu-work/SIKKATU/spikes/operit-probe/target/release/probe","--log","/root/sikkatu-probe/probe.log","mcp"]`
- server started: cwd `/root/mcp_plugins/sikkatu-probe`, args `["/home/sikkatu-work/SIKKATU/spikes/operit-probe/target/release/probe","--log","/root/sikkatu-probe/probe.log","mcp"]`
- server started: cwd `/root/mcp_plugins/sikkatu-probe`, args `["/home/sikkatu-work/SIKKATU/spikes/operit-probe/target/release/probe","--log","/root/sikkatu-probe/probe.log","mcp"]`
- mcp-list: 8 (tools/list, tools/list, tools/list, tools/list, tools/list, tools/list, tools/list, tools/list)
- mcp-unknown-tool: 2 (-, -)
- the client cancelled request 4 after 60062 ms (reason McpError: MCP error -32001: Request timed out)

| tool | ok | code | ms | cancelled | arguments as they came |
| --- | --- | --- | --- | --- | --- |
| echo | true | - | 0 | false | `{"count":3,"data":{"\u{044d}\u{0442}\u{0430}\u{0436}":2},"flag":true,"list":["\u{0430}","\u{0431}"],"text":"\u{0451}\u{043b}\u{043a}\u{0430}"}` |
| model_summary | true | - | 0 | false | `{"project":"\u{0434}\u{043e}\u{043c}-1"}` |
| design_run | false | gate-blocked | 0 | false | `{"project":"\u{0434}\u{043e}\u{043c}-1","reason":"\u{043f}\u{0440}\u{043e}\u{0431}\u{0430}"}` |
| model_summary | true | - | 0 | false | `{"project":"\u{0434}\u{043e}\u{043c}-1"}` |
| design_run | false | gate-blocked | 0 | false | `{"project":"\u{0434}\u{043e}\u{043c}-1","reason":"\u{043f}\u{0440}\u{043e}\u{0431}\u{0430}"}` |
| wait | false | op-failed | 60076 | true | `{"seconds":70}` |
| echo | true | - | 0 | false | `{"count":3,"data":{"\u{044d}\u{0442}\u{0430}\u{0436}":2},"flag":true,"list":["\u{0430}","\u{0431}"],"text":"\u{0451}\u{043b}\u{043a}\u{0430}"}` |
| model_summary | true | - | 0 | false | `{"project":"\u{0434}\u{043e}\u{043c}-1"}` |
| model_summary | true | - | 0 | false | `{"project":"\u{0434}\u{043e}\u{043c}-1"}` |

## 4. Route B: HTTP on 127.0.0.1

- `GET /health`: 5 times, user agents:  (via -), Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/122.0.0.0 Safari/537.36 (via operit-package),  (via -),  (via -), Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/122.0.0.0 Safari/537.36 (via -)
- calls from the Operit package: 10, user agent `Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/122.0.0.0 Safari/537.36`
- refused: GET /ops -> 401 unauthorized (Host 127.0.0.1:8790, agent Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/122.0.0.0 Safari/537.36)
- refused: GET /ops -> 401 unauthorized (Host 127.0.0.1:8790, agent Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/122.0.0.0 Safari/537.36)
- refused: GET / -> 401 unauthorized (Host 127.0.0.1:8790, agent Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/122.0.0.0 Safari/537.36)
- refused: POST /call -> 401 unauthorized (Host 127.0.0.1:8790, agent Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/122.0.0.0 Safari/537.36)
- job j-1 (wait) read done after 70166 ms, 14 polls
- job j-2 (wait) read done after 87107 ms, 3 polls

| tool | facts the package saw |
| --- | --- |
| http_wait_sync | `{"asked_s":70,"completed":true,"error":null,"seconds":70,"status":200}` |
| http_health | `{"error":null,"ok":true,"seconds":0,"status":200,"version":"0.1.0"}` |
| http_call | `{"cyrillic_same":true,"echo_same":true,"error":null,"project_same":true,"refusal_code":"gate-blocked","refusal_message_cyrillic":true,"refusal_status":403,"status":200,"summary_same":true,"token_from":"file","unauthorized_status":401}` |
| http_wait_sync | `{"asked_s":70,"completed":true,"error":null,"seconds":70,"status":200}` |
| http_async | `{"asked_s":70,"completed":true,"error":null,"job":"j-1","polls":14,"seconds":70.2,"state":"done","status_start":202}` |
| http_async_start | `{"asked_s":70,"error":null,"job":"j-2","status":202}` |
| http_job | `{"completed":false,"elapsed_ms":22799,"error":null,"job":"j-2","state":"running","status":200}` |
| http_job | `{"completed":false,"elapsed_ms":52997,"error":null,"job":"j-2","state":"running","status":200}` |
| http_job | `{"completed":true,"elapsed_ms":87107,"error":null,"job":"j-2","state":"done","status":200}` |
| http_call | `{"cyrillic_same":true,"echo_same":true,"error":null,"project_same":true,"refusal_code":"gate-blocked","refusal_message_cyrillic":true,"refusal_status":403,"status":200,"summary_same":true,"token_from":"file","unauthorized_status":401}` |

## 5. Route C: terminal of Operit


| tool | facts the package saw |
| --- | --- |
| term_catalog | `{"bin":"/root/sikkatu-probe/probe","cyrillic_same":true,"exit_code":0,"ops":7,"project_same":true,"rejected":null,"seconds":0.1,"summary_exit":0,"summary_same":true}` |
| term_wait | `{"asked_s":70,"completed":true,"exit_code":0,"progress_lines":13,"rejected":null,"seconds":70.1,"timed_out":false}` |
| term_big | `{"exit_code":0,"first_bad":null,"lines_good":16384,"lines_ok":true,"lines_total":16385,"output_chars":1048769,"rejected":null,"reply_lines":16384,"reply_sha256":"3d13c08b61be372909ed47bf9fed4543165e295473278a22c9e61d535919bde0","seconds":0.4}` |
| term_fail | `{"code":"op-failed","exit_code":6,"message_cyrillic":true,"rejected":false,"rejection":null}` |
| term_actor | `{"hidden_exit":0,"hidden_reply":true,"pty_exit":0,"pty_reply":true,"see":"\u{043a}\u{0435}\u{043c} probe \u{0441}\u{0447}\u{0451}\u{043b} \u{0432}\u{044b}\u{0437}\u{043e}\u{0432} — \u{0432} probe.log (actor), \u{0440}\u{0430}\u{0437}\u{0434}\u{0435}\u{043b} 6 \u{043e}\u{0442}\u{0447}\u{0451}\u{0442}\u{0430}"}` |
| term_catalog | `{"bin":"/root/sikkatu-probe/probe","cyrillic_same":true,"exit_code":0,"ops":7,"project_same":true,"rejected":null,"seconds":0.1,"summary_exit":0,"summary_same":true}` |

## 6. actor and channel

| channel | actor | calls |
| --- | --- | --- |
| cli | agent | 13 |
| cli | user | 2 |
| http | agent | 10 |
| mcp | agent | 9 |

Command-line calls without `--as-agent`:

- `ops.catalog`: actor agent, stdin/stdout terminal true/false, SIKKATU_AS_AGENT false, via run.sh
- `echo`: actor agent, stdin/stdout terminal false/false, SIKKATU_AS_AGENT false, via hiddenExec-no-flag
- `echo`: actor user, stdin/stdout terminal true/true, SIKKATU_AS_AGENT false, via pty-no-flag
- `--help`: actor agent, stdin/stdout terminal true/false, SIKKATU_AS_AGENT false, via -
- `model.summary`: actor user, stdin/stdout terminal true/true, SIKKATU_AS_AGENT false, via -

## 7. Tool permissions in Operit

- permission_mcp: Allowed globally; with Ask on model_summary: dialog shown, user pressed Always allow
- permission_package: no; Allowed globally
- permission_terminal: no; Allowed globally
- forbid_works: y

## 8. SikkatuCAD from Linux of Operit

- 2026-12-10T17:14:12.545Z: ok true, health `{"api":1,"ok":true,"version":"1.3.1"}`, file `sikkatu-probe/probe.dxf` 48417 bytes, sha256 in the app the same: true
- 2026-12-10T17:25:09.057Z: ok true, health `{"api":1,"ok":true,"version":"1.3.1"}`, 10.0 min after the screen was closed
- 2026-12-11T13:59:00.524Z: ok true, health `{"api":1,"ok":true,"version":"1.3.1"}`, file `sikkatu-probe/probe.dxf` 48417 bytes, sha256 in the app the same: true

- the probe's own HTTP server 10 min later, display off: alive true

## Answers

- mcp_text_ok: y
- mcp_refusal_seen: y
- mcp_wait70: MCP clipboard wait
- mcp_echo_types: terminate timeout operation name rollout acts
- permission_mcp: no
- permission_package: no
- permission_terminal: no
- forbid_works: y
- cad_visible: y
- notes: model did for long time ai actually stated to file
- mcp_text_ok: -
- mcp_refusal_seen: y
- mcp_text_ok: y
- mcp_refusal_seen: y
- mcp_wait70: error MCP error -32001: Request timed out, call cancelled at 60.08 s (ms=60076)
- mcp_echo_types: count=integer flag=boolean data=object list=array text=string
- permission_mcp: Allowed globally; with Ask on model_summary: dialog shown, user pressed Always allow
- permission_package: no; Allowed globally
- permission_terminal: no; Allowed globally
- forbid_works: y
- cad_visible: n
- notes: Operit 1.12.2. Bridge does not self-start after app restart: manual 'node ~/bridge/index.js 8752' needed every time, even with node and pnpm installed. mcp-bridge-daemon tail: 'MCP service sikkatu-probe is ready with 5 tools'; 'Service has been idle for over 300s. Unspawning...'; 'Helper process exited with code null, signal SIGTERM' - the daemon respawns per request but does not listen 8752 on its own.
- cad_visible: y
