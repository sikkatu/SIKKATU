#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# S-GEOM: run tests (each case against the hand-computed answer), then run the
# cases; writes out/geom.<x86|aarch64>.json. When both files exist, compares them byte for byte.
set -euo pipefail
cd "$(dirname "$0")"
mkdir -p out
case "$(uname -m)" in
  x86_64|amd64) label=x86 ;;
  aarch64|arm64) label=aarch64 ;;
  *) echo "unknown architecture $(uname -m)" >&2; exit 1 ;;
esac
echo "== S-GEOM on $label =="
cargo test --release
cargo run --release --quiet > "out/geom.$label.json"
echo "wrote out/geom.$label.json"
if [ -f out/geom.x86.json ] && [ -f out/geom.aarch64.json ]; then
  if cmp out/geom.x86.json out/geom.aarch64.json; then
    echo "OK: geom.x86.json and geom.aarch64.json are byte-identical"
  else
    echo "MISMATCH: geom.x86.json and geom.aarch64.json differ" >&2
    exit 2
  fi
fi
