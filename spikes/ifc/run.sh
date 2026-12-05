#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# S-IFC: tests (SikkatuCAD's mesher in process included), the five house files
# with sizes and times, sha256 of the files, probe binary size with and without
# cadbridge, mesh_report in process and, when CADTOOL names a cadtool binary,
# through it. Writes out/run.<arch>.md and out/sha256.<arch>.txt; the .ifc files
# stay in out/ and are not committed.
#
#   bash spikes/ifc/run.sh
#   CADTOOL=/path/to/cadtool bash spikes/ifc/run.sh
set -euo pipefail
cd "$(dirname "$0")"
case "$(uname -m)" in
  x86_64|amd64) label=x86 ;;
  aarch64|arm64) label=aarch64 ;;
  *) echo "unknown architecture $(uname -m)" >&2; exit 1 ;;
esac
mkdir -p out
report="out/run.$label.md"
say() { printf '%s\n' "$*" | tee -a "$report"; }
: > "$report"
say "# S-IFC run on $label"
say ""
say "- $(rustc --version)"
say "- $(uname -srm)"
say ""

echo "== probe without cadbridge =="
cargo build --release --locked
plain=$(stat -c %s target/release/s-ifc-probe)
say "## Files"
say ""
./target/release/s-ifc-probe all --out out | tee -a "$report"
(cd out && sha256sum house-*.ifc) > "out/sha256.$label.txt"

echo "== tests, cadbridge in process =="
cargo test --release --locked --features cad-lib
cargo build --release --locked --features cad-lib
lib=$(stat -c %s target/release/s-ifc-probe)
say ""
say "## Probe binary (release, stripped)"
say ""
say "| build | bytes |"
say "| --- | --- |"
say "| without cadbridge | $plain |"
say "| with cadbridge (\`--features cad-lib\`) | $lib |"
say ""
say "## mesh_report"
say ""
say '```text'
for f in out/house-*.ifc; do
  ./target/release/s-ifc-probe mesh-report "$f" | tee -a "$report"
done
if [ -n "${CADTOOL:-}" ]; then
  for f in out/house-*.ifc; do
    ./target/release/s-ifc-probe tool-report "$f" --cadtool "$CADTOOL" | tee -a "$report"
  done
else
  say "cadtool: CADTOOL is not set, the cadtool path is not measured"
fi
say '```'
echo "wrote $report and out/sha256.$label.txt"

if [ -f out/sha256.x86.txt ] && [ -f out/sha256.aarch64.txt ]; then
  if cmp out/sha256.x86.txt out/sha256.aarch64.txt; then
    echo "OK: the five files are byte-identical on x86 and aarch64"
  else
    echo "MISMATCH: sha256.x86.txt and sha256.aarch64.txt differ" >&2
    exit 2
  fi
fi
