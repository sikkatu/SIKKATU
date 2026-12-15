#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# S-GEOPDF: the tests (rows of every test PDF whole, Chinese and Thai letters right, a scan
# without text drawn as an image), then each test PDF read with its time into out/.
# GEOPDF_TH01=<path of the owner's PDF of th-geo-01> adds the Thai report.
set -euo pipefail
cd "$(dirname "$0")"
echo "== S-GEOPDF on $(uname -m) =="
cargo test --release --locked
for f in samples/*.pdf; do
  cargo run --release --locked --quiet -- "$f" "out/$(basename "$f" .pdf)"
done
if [ -n "${GEOPDF_TH01:-}" ]; then
  cargo run --release --locked --quiet -- "$GEOPDF_TH01" out/th01
fi
