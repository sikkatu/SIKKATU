#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# S-SUANPAN: suanPan on this machine. For the official 4.3 release and for the CI build of the
# commit in third_party/suanpan.rev (4.4 or newer: ModalRecorder, ModalForceRecorder): version,
# size, ldd (no "not found" allowed), then the probe with all items. Writes out/run.<arch>.md;
# the work folders of the runs stay in out/work/ and are not committed.
#
#   bash spikes/suanpan/run.sh
#   SUANPAN_43=/path/to/release SUANPAN_DEV=/path/to/bundle bash spikes/suanpan/run.sh
#
# Without SUANPAN_43 the 4.3 archive for this architecture is downloaded from the suanPan
# releases (sha256 checked) into ~/.cache/sikkatu/suanpan. Without SUANPAN_DEV the CI build is
# downloaded from the prerelease suanpan-<7 characters of the commit> of this repository (built
# once by .github/workflows/suanpan.yml) and checked against third_party/suanpan.sha256; a
# cached archive with another sha256 is downloaded again. SUANPAN_DEV_SHA (CI) is the sha256 of
# the archive SUANPAN_DEV came from, for the report.
set -euo pipefail
cd "$(dirname "$0")"
rev=$(tr -d '[:space:]' < ../../third_party/suanpan.rev)
short=${rev:0:7}
case "$(uname -m)" in
  x86_64|amd64) label=x86; rel=amd64-openblas-no-avx; dev=amd64
    sha43=3dcf4001c951d3c960e4276039c23bf41028d6572103391fe0ee8d18d1c2f9f5 ;;
  aarch64|arm64) label=aarch64; rel=arm64-openblas; dev=arm64
    sha43=17545bc045e0e9034ec4222313af58c180c07495dd0cbaccca95f443de6b21a2 ;;
  *) echo "unknown architecture $(uname -m)" >&2; exit 1 ;;
esac
mkdir -p out
if ! mkdir out/.run.lock 2>/dev/null; then
  echo "run.sh is already running (or a killed run left out/.run.lock: remove it)" >&2
  exit 1
fi
trap 'rmdir out/.run.lock' EXIT
report="out/run.$label.md"
say() { printf '%s\n' "$*" | tee -a "$report"; }
: > "$report"
cache="${XDG_CACHE_HOME:-$HOME/.cache}/sikkatu/suanpan"
mkdir -p "$cache"

fetch() { # url file
  if command -v curl >/dev/null; then curl -fsSL -o "$2" "$1"; else wget -q -O "$2" "$1"; fi
}

say "# S-SUANPAN run on $label"
say ""
say "- $(uname -srm)"
say "- C library: $(getconf GNU_LIBC_VERSION 2>/dev/null || ldd --version | head -1)"
say "- $(rustc --version)"
say "- CPUs: $(nproc)"
say ""

if [ -z "${SUANPAN_43:-}" ]; then
  SUANPAN_43="$cache/4.3-$label"
  if [ ! -x "$SUANPAN_43/bin/suanPan" ]; then
    tgz="$cache/suanPan-4.3-linux-$rel.tar.gz"
    echo "== downloading suanPan 4.3 ($rel)"
    fetch "https://github.com/TLCFEM/suanPan/releases/download/suanPan-v4.3/suanPan-linux-$rel.tar.gz" "$tgz"
    echo "$sha43  $tgz" | sha256sum -c -
    rm -rf "$SUANPAN_43" && mkdir -p "$SUANPAN_43"
    tar -xzf "$tgz" -C "$SUANPAN_43"
  fi
fi
name="suanPan-$short-linux-$dev"
pin=$(awk -v f="$name.tar.gz" '$2 == f { print $1 }' ../../third_party/suanpan.sha256)
dev_sha=${SUANPAN_DEV_SHA:-}
if [ -z "${SUANPAN_DEV:-}" ]; then
  tgz="$cache/$name.tar.gz"
  have=""
  [ -f "$tgz" ] && have=$(sha256sum "$tgz" | cut -d' ' -f1)
  if [ -z "$pin" ]; then
    echo "   no sha256 for $name.tar.gz in third_party/suanpan.sha256 (run spikes/suanpan/pin.sh once CI has published it)" >&2
  elif [ "$have" != "$pin" ]; then
    echo "== downloading $name"
    if fetch "https://github.com/sikkatu/SIKKATU/releases/download/suanpan-$short/$name.tar.gz" "$tgz.part"; then
      mv "$tgz.part" "$tgz"
      have=$(sha256sum "$tgz" | cut -d' ' -f1)
      rm -rf "${cache:?}/$name"
    else
      rm -f "$tgz.part"
      echo "   not available (run the suanpan workflow on main first)" >&2
    fi
  fi
  if [ -n "$pin" ] && [ "$have" = "$pin" ]; then
    [ -x "$cache/$name/suanPan" ] || tar -xzf "$tgz" -C "$cache"
    SUANPAN_DEV="$cache/$name"
    dev_sha=$have
  elif [ -n "$have" ]; then
    echo "   sha256 of $tgz is $have, third_party/suanpan.sha256 has ${pin:-nothing}: not used" >&2
  fi
fi

# Item 1: how suanPan reaches this machine.
say "## 1. Installations"
say ""
inst=()
for pair in "4.3:${SUANPAN_43:-}" "$short:${SUANPAN_DEV:-}"; do
  tag=${pair%%:*}; dir=${pair#*:}
  if [ -z "$dir" ] || [ ! -d "$dir" ]; then
    say "### $tag: not available"
    say ""
    continue
  fi
  inst+=("$tag:$dir")
  if [ -x "$dir/bin/suanPan" ]; then bin="$dir/bin/suanPan"; libs="$dir/lib"; else bin="$dir/suanPan"; libs=""; fi
  say "### $tag: \`$dir\`"
  say ""
  say "- size of the folder: $(du -sh "$dir" | cut -f1); binary: $(stat -c %s "$bin") bytes"
  if [ "$tag" = "$short" ] && [ -n "$dev_sha" ]; then
    if [ "$dev_sha" = "$pin" ]; then same="the same as in third_party/suanpan.sha256"; else same="not the one in third_party/suanpan.sha256 (${pin:-none})"; fi
    say "- sha256 of the archive: \`$dev_sha\`, $same"
  fi
  [ -f "$dir/BUILD.txt" ] && say "- build: $(tr '\n' ';' < "$dir/BUILD.txt")"
  if command -v readelf >/dev/null; then
    say "- RUNPATH: \`$(readelf -d "$bin" | grep -E 'RPATH|RUNPATH' | sed 's/.*\[\(.*\)\]/\1/' || true)\`"
    say "- newest glibc symbol version needed: $(readelf -V "$bin" "$dir"/lib/*.so* "$dir"/*.so* 2>/dev/null | grep -o 'GLIBC_[0-9.]*' | sort -t. -k2,2n -k3,3n -u | tail -1)"
  fi
  if [ -x "$dir/suanPan.sh" ]; then ver=$("$dir/suanPan.sh" -nc -v 2>&1 | head -20 || true); else ver=$("$bin" -nc -v 2>&1 | head -20 || true); fi
  say "- \`suanPan -v\`:"
  say ""
  say '```'
  say "$ver"
  say '```'
  say ""
  # ldd as the launcher sees it (the 4.3 wrapper sets LD_LIBRARY_PATH to lib/), then bare
  if [ -n "$libs" ]; then
    out=$(LD_LIBRARY_PATH="$libs" ldd "$bin" 2>&1 || true)
    say "- ldd with LD_LIBRARY_PATH=lib (as \`suanPan.sh\` runs it): $(printf '%s\n' "$out" | grep -c 'not found' || true) not found"
  fi
  bare=$(env -u LD_LIBRARY_PATH ldd "$bin" 2>&1 || true)
  say "- ldd of the bare binary: $(printf '%s\n' "$bare" | grep -c 'not found' || true) not found"
  say ""
  say '```'
  say "$bare"
  say '```'
  say ""
done

echo "== probe"
features=""
if command -v pkg-config >/dev/null && pkg-config --exists hdf5 2>/dev/null; then
  features="--features metno"
  say "Probe built with \`--features metno\` (libhdf5 $(pkg-config --modversion hdf5)): both HDF5 readers."
else
  say "Probe built without \`--features metno\` (no libhdf5 here): HDF5 read by hdf5-pure only."
fi
say ""
# shellcheck disable=SC2086
cargo build --release --locked $features
status=0
for pair in "${inst[@]}"; do
  tag=${pair%%:*}; dir=${pair#*:}
  set +e
  ./target/release/s-suanpan-probe --suanpan "$dir" --label "$tag" --work out/work | tee -a "$report"
  code=${PIPESTATUS[0]}
  set -e
  say ""
  [ "$code" -ne 0 ] && status=$code
done
exit "$status"
