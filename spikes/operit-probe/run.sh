#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# S-OPERIT on the tablet, run inside the Linux of Operit (its terminal), stage by stage:
#
#   bash spikes/operit-probe/run.sh            setup: build, checks 1 and 2, token, wrapper,
#                                              HTTP server, MCP config, package copy
#   bash spikes/operit-probe/run.sh server     (re)start the HTTP server of the probe
#   bash spikes/operit-probe/run.sh cad        check 8 now: SikkatuCAD API from this Linux
#   bash spikes/operit-probe/run.sh cad-later  check 8 later: the API 10 minutes after the
#                                              SikkatuCAD screen is closed and the display is off
#   bash spikes/operit-probe/run.sh report     questions about what Operit showed, then
#                                              out/run.<arch>.md and out/probe.<arch>.log
#
# The stages between setup and report happen in the Operit chat (routes A, B, C). Runtime
# files live in ~/sikkatu-probe (log, tokens, wrapper, mcp.json; SIKKATU_PROBE_HOME moves
# them); nothing there is committed. SikkatuCAD's token: SIKKATU_CAD_TOKEN or the file
# ~/sikkatu-probe/cad-token.
set -euo pipefail
cd "$(dirname "$0")"
here=$(pwd)
case "$(uname -m)" in
  x86_64|amd64) label=x86 ;;
  aarch64|arm64) label=aarch64 ;;
  *) echo "unknown architecture $(uname -m)" >&2; exit 1 ;;
esac
home_dir="${SIKKATU_PROBE_HOME:-$HOME/sikkatu-probe}"
log="$home_dir/probe.log"
wrapper="$home_dir/probe"
bin="$here/target/release/probe"
port=8790
shared=/sdcard/Download
stage="${1:-setup}"
mkdir -p "$home_dir" out

health() {
  # GET /health with bash alone (curl may be missing in a fresh Linux of Operit).
  local reply
  reply=$(timeout 5 bash -c "exec 3<>/dev/tcp/127.0.0.1/$port && \
    printf 'GET /health HTTP/1.1\r\nHost: 127.0.0.1:$port\r\nConnection: close\r\n\r\n' >&3 && \
    cat <&3" 2>/dev/null || true)
  case "$reply" in
    *'"ok":true'*) return 0 ;;
    *) return 1 ;;
  esac
}

start_server() {
  if [ -s "$home_dir/serve.pid" ] && kill -0 "$(cat "$home_dir/serve.pid")" 2>/dev/null; then
    kill "$(cat "$home_dir/serve.pid")" 2>/dev/null || true
    sleep 1
  fi
  # Its own session, so that closing this terminal tab does not take the server with it.
  if command -v setsid > /dev/null; then
    nohup setsid "$wrapper" serve --port "$port" > "$home_dir/serve.out" 2>&1 < /dev/null &
  else
    nohup "$wrapper" serve --port "$port" > "$home_dir/serve.out" 2>&1 < /dev/null &
  fi
  echo $! > "$home_dir/serve.pid"
  for _ in 1 2 3 4 5 6 7 8 9 10; do
    if health; then
      echo "HTTP server of the probe: http://127.0.0.1:$port (pid $(cat "$home_dir/serve.pid"))"
      return 0
    fi
    sleep 1
  done
  echo "the HTTP server did not answer; its output:" >&2
  cat "$home_dir/serve.out" >&2
  return 1
}

case "$stage" in
setup)
  echo "== build =="
  t0=$(date +%s)
  cargo build --release --locked
  t1=$(date +%s)
  printf '#!/bin/sh\nexec %s --log %s "$@"\n' "$bin" "$log" > "$wrapper"
  chmod 755 "$wrapper"
  glibc=$(ldd --version 2>&1 | head -n 1 | awk '{print $NF}')
  missing=$(ldd "$bin" 2>&1 | grep -c 'not found' || true)
  "$wrapper" note "$(printf '{"stage":"build","arch":"%s","rustc":"%s","build_s":%d,"bytes":%d,"glibc":"%s","ldd_missing":%d,"kernel":"%s"}' \
    "$label" "$(rustc --version)" "$((t1 - t0))" "$(stat -c %s "$bin")" "$glibc" "$missing" "$(uname -r)")" > /dev/null

  echo "== check 1: the binary from this terminal =="
  # Typed by a person in a terminal: probe should call this actor "user".
  "$wrapper" call ops.catalog --via run.sh
  # The same call marked as an agent's.
  "$wrapper" call ops.catalog --as-agent --via run.sh > /dev/null
  echo "exit codes: design.run (expect 4) and fail (expect 6)"
  "$wrapper" call design.run --as-agent --via run.sh > /dev/null || echo "design.run exit $?"
  "$wrapper" call fail --as-agent --via run.sh > /dev/null || echo "fail exit $?"

  echo "== check 2: File::lock in this Linux and in shared storage =="
  mkdir -p "$home_dir/lock"
  "$wrapper" lock "$home_dir/lock" --place linux --fs "$(stat -f -c %T "$home_dir/lock" 2>/dev/null || echo '?')" \
    || echo "File::lock in this Linux: DOES NOT WORK (see the JSON above)"
  if mkdir -p "$shared/sikkatu-probe-lock" 2>/dev/null; then
    "$wrapper" lock "$shared/sikkatu-probe-lock" --place shared \
      --fs "$(stat -f -c %T "$shared/sikkatu-probe-lock" 2>/dev/null || echo '?')" \
      || echo "File::lock in shared storage: does not work (expected on some Android storage, see the JSON above)"
  else
    echo "no $shared here: the shared-storage half of check 2 is skipped"
  fi

  echo "== token, HTTP server, MCP config, package =="
  [ -s "$home_dir/token" ] || "$wrapper" token new "$home_dir/token"
  start_server
  printf '{"mcpServers":{"sikkatu-probe":{"command":"%s","args":["mcp"]}}}\n' "$wrapper" > "$home_dir/mcp.json"
  if [ -d "$shared" ]; then
    cp operit/sikkatu_probe.js "$shared/sikkatu_probe.js"
    cp "$home_dir/mcp.json" "$shared/sikkatu-probe-mcp.json"
    echo "copied: $shared/sikkatu_probe.js and $shared/sikkatu-probe-mcp.json"
  fi
  if [ "$wrapper" != /root/sikkatu-probe/probe ]; then
    echo "NOTE: the package expects /root/sikkatu-probe/probe; set SIKKATU_PROBE_BIN=$wrapper in its environment"
  fi
  echo
  echo "MCP config for Operit (paste it as JSON):"
  cat "$home_dir/mcp.json"
  echo
  echo "Next: the Operit chat (routes A, B, C), then: bash spikes/operit-probe/run.sh cad"
  ;;
server)
  start_server
  ;;
cad)
  file="$here/../dxf/out/probe.dxf"
  if [ -n "${SIKKATU_CAD_TOKEN:-}" ]; then
    "$wrapper" cad --file "$file"
  elif [ -s "$home_dir/cad-token" ]; then
    "$wrapper" cad --file "$file" --token-file "$home_dir/cad-token"
  else
    echo "no SikkatuCAD token: export SIKKATU_CAD_TOKEN=... or put it in $home_dir/cad-token" >&2
    exit 1
  fi
  ;;
cad-later)
  echo "SikkatuCAD stays in the background: do not swipe it away from the recent apps."
  echo "Turn the display off now. In 10 minutes this stage asks SikkatuCAD's /health and"
  echo "the probe's own /health; then turn the display on and read the result here."
  sleep 600
  if "$wrapper" cad --health-only --minutes-after-close 10; then
    echo "SikkatuCAD API alive after 10 minutes"
  else
    echo "SikkatuCAD API did NOT answer after 10 minutes"
  fi
  if health; then
    "$wrapper" note '{"stage":"later","probe_server_alive":true,"minutes":10}' > /dev/null
    echo "probe HTTP server alive after 10 minutes"
  else
    "$wrapper" note '{"stage":"later","probe_server_alive":false,"minutes":10}' > /dev/null
    echo "probe HTTP server did NOT answer after 10 minutes"
  fi
  ;;
report)
  ask() {
    local key=$1 question=$2 value
    read -r -p "$question " value || value=""
    "$wrapper" answer "$key" "${value:--}"
  }
  echo "Answer y or n where asked; a short text where asked. Enter alone = no answer."
  ask mcp_text_ok "Route A: did the chat show the model_summary text exactly as the probe sent it (y/n)?"
  ask mcp_refusal_seen "Route A: did the chat show the design_run refusal gate-blocked (y/n)?"
  ask mcp_wait70 "Route A: what did the chat show for wait 70 s (the answer, or the error text)?"
  ask mcp_echo_types "Route A: echo - which types did the reply show for count, flag, data (text)?"
  ask permission_mcp "Permissions: did Operit ask before the MCP tool calls (ask / no / text)?"
  ask permission_package "Permissions: did Operit ask before the package tool calls (ask / no / text)?"
  ask permission_terminal "Permissions: did Operit ask for the terminal commands inside the package (ask / no / text)?"
  ask forbid_works "Permissions: with a tool set to Forbid, was the call refused (y/n)?"
  ask cad_visible "SikkatuCAD: is the folder sikkatu-probe with its Russian title in the Inbox (y/n)?"
  ask notes "Anything else seen (text)?"
  "$wrapper" report --arch "$label" > "out/run.$label.md"
  cp "$log" "out/probe.$label.log"
  echo "wrote out/run.$label.md and out/probe.$label.log; commit both"
  sed -n '/## Draft/,/## 1\./p' "out/run.$label.md"
  ;;
*)
  sed -n '3,16p' "$0" >&2
  exit 2
  ;;
esac
