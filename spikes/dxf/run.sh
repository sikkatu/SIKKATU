#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# S-DXF: сборка и прогон пробы, файл out/probe.dxf проверяется в SikkatuCAD.
set -u
cd "$(dirname "$0")"
mkdir -p out
arch=$(uname -m)
echo "== S-DXF on $arch =="
t0=$(date +%s%N)
cargo test --release 2>&1 | tail -5
t1=$(date +%s%N)
echo "time_total_ms=$(( (t1-t0)/1000000 ))"
./target/release/s-dxf-probe | tee out/run.txt
