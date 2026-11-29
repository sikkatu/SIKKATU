#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# S-GEOM: собирает и запускает пробу, пишет results в out/geom.<arch>.json.
set -u
cd "$(dirname "$0")"
arch=$(uname -m)
out=out
mkdir -p "$out"
normalize_arch() {
  case "$1" in
    x86_64|amd64) echo x86_64 ;;
    aarch64|arm64) echo aarch64 ;;
    *) echo "$1" ;;
  esac
}
label=$(normalize_arch "$arch")

echo "== S-GEOM on $arch =="
t0=$(date +%s%N)
cargo test --release 2>&1 | tail -20
t1=$(date +%s%N)
echo "time_total_ms=$(( (t1-t0)/1000000 ))"

./target/release/s-geom-probe > "$out/geom.$label.json"
cp "$out/geom.$label.json" "$out/geom.json"
echo "wrote $out/geom.$label.json"

if [ -f "$out/geom.x86.json" ] && [ -f "$out/geom.aarch64.json" ]; then
  echo "== cmp x86 vs aarch64 =="
  if cmp -s "$out/geom.x86.json" "$out/geom.aarch64.json"; then
    echo OK: identical
  else
    echo MISMATCH
    exit 2
  fi
fi
