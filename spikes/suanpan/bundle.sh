#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Packs a suanPan build for the tablet: the binary and every shared library it needs except
# the C library itself (libc, libm, ld-linux, libpthread, libdl, librt come from the system:
# glibc 2.39 on the runner and on the tablet) in one folder, RPATH=$ORIGIN on the binary and
# on each library, so it runs from any place without LD_LIBRARY_PATH. Fails if the bare
# binary still has a "not found" in ldd.
#
#   bash spikes/suanpan/bundle.sh BUILD/dist/bin/suanPan OUT_DIR
set -euo pipefail
bin=$1
out=$2
libdir="$(cd "$(dirname "$bin")/.." && pwd)/lib"
mkdir -p "$out"
cp "$bin" "$out/suanPan"
LD_LIBRARY_PATH="$libdir${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}" ldd "$bin" \
  | awk '/=>/ { print $1, $3 }' | while read -r name path; do
  case "$name" in
    linux-vdso*|ld-linux*|libc.so*|libm.so*|libpthread.so*|libdl.so*|librt.so*) continue ;;
  esac
  if [ -f "$path" ]; then
    cp -L "$path" "$out/$name"
  else
    echo "bundle.sh: $name not found" >&2
    exit 1
  fi
done
# Single quotes: $ORIGIN is for the loader, not for the shell.
patchelf --set-rpath '$ORIGIN' "$out/suanPan"
for f in "$out"/*.so*; do
  [ -f "$f" ] && patchelf --set-rpath '$ORIGIN' "$f"
done
env -u LD_LIBRARY_PATH ldd "$out/suanPan" | tee "$out/ldd.txt"
if grep -q 'not found' "$out/ldd.txt"; then
  echo "bundle.sh: unresolved libraries" >&2
  exit 1
fi
ls -la "$out"
