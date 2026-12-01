#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# S-DXF: run tests (write, read back, compare), then write out/probe.dxf for
# a manual check in SikkatuCAD.
set -euo pipefail
cd "$(dirname "$0")"
echo "== S-DXF on $(uname -m) =="
cargo test --release
cargo run --release --quiet | tee out_run.txt
mkdir -p out && mv out_run.txt out/run.txt
