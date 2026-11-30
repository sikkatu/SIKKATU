#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# S-GEOM: тесты (сверка каждого случая с ручным ответом), затем прогон случаев;
# пишет out/geom.<x86|aarch64>.json. Если лежат оба файла, сравнивает их побайтно.
set -euo pipefail
cd "$(dirname "$0")"
mkdir -p out
case "$(uname -m)" in
  x86_64|amd64) label=x86 ;;
  aarch64|arm64) label=aarch64 ;;
  *) echo "неизвестная архитектура $(uname -m)" >&2; exit 1 ;;
esac
echo "== S-GEOM on $label =="
cargo test --release
cargo run --release --quiet > "out/geom.$label.json"
echo "записан out/geom.$label.json"
if [ -f out/geom.x86.json ] && [ -f out/geom.aarch64.json ]; then
  if cmp out/geom.x86.json out/geom.aarch64.json; then
    echo "OK: geom.x86.json и geom.aarch64.json совпадают побайтно"
  else
    echo "MISMATCH: geom.x86.json и geom.aarch64.json различаются" >&2
    exit 2
  fi
fi
