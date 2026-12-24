#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Puts suanPan on this machine for the second calculation of a house (PR 4.5): the build of the
# commit in third_party/suanpan.rev, taken from the prerelease suanpan-<first 7 characters> of
# this repository and held to third_party/suanpan.sha256, goes into ~/.sikkatu/suanpan, where
# sikkatu finds it by itself. Linux on x86_64 and ARM64 with glibc 2.38 or newer, Operit among
# them; no root, nothing outside that folder. A build that is there already stays.
#
#   bash tools/suanpan-fetch.sh
#   SUANPAN_DIR=DIR bash tools/suanpan-fetch.sh    # another folder; name DIR/suanPan as "suanpan"
#                                                  # in inputs/local/tools.json of a project
#
# To take it away again: rm -r ~/.sikkatu/suanpan
set -euo pipefail
cd "$(dirname "$0")/.."

rev=$(tr -d '[:space:]' < third_party/suanpan.rev)
short=${rev:0:7}
case "$(uname -s) $(uname -m)" in
  "Linux x86_64") arch=amd64 ;;
  "Linux aarch64" | "Linux arm64") arch=arm64 ;;
  *) echo "suanpan-fetch: no build for $(uname -s) $(uname -m)" >&2; exit 1 ;;
esac
name="suanPan-$short-linux-$arch"
sum=$(awk -v f="$name.tar.gz" '$2 == f { print $1 }' third_party/suanpan.sha256)
if [ -z "$sum" ]; then
  echo "suanpan-fetch: no sha256 of $name.tar.gz in third_party/suanpan.sha256 (spikes/suanpan/pin.sh writes it once CI has published the build)" >&2
  exit 1
fi

to=${SUANPAN_DIR:-$HOME/.sikkatu/suanpan}
mark=ARCHIVE.sha256
if [ -x "$to/suanPan" ] && [ "$(cat "$to/$mark" 2>/dev/null)" = "$sum" ]; then
  echo "suanpan-fetch: $to has suanPan $short already"
  exit 0
fi
# Only what this script has put there is replaced.
if [ -e "$to" ] && [ ! -f "$to/$mark" ] && [ -n "$(ls -A "$to")" ]; then
  echo "suanpan-fetch: $to holds something else; take it away or name another folder by SUANPAN_DIR" >&2
  exit 1
fi

mkdir -p "$(dirname "$to")"
work=$(mktemp -d "$(dirname "$to")/.suanpan-fetch.XXXXXX")
trap 'rm -rf "$work"' EXIT
base=${SUANPAN_BASE:-https://github.com/sikkatu/SIKKATU/releases/download}
url="$base/suanpan-$short/$name.tar.gz"
echo "suanpan-fetch: $url"
if command -v curl > /dev/null; then
  curl -fsSL -o "$work/archive.tar.gz" "$url"
else
  wget -q -O "$work/archive.tar.gz" "$url"
fi
if ! echo "$sum  $work/archive.tar.gz" | sha256sum -c --quiet - > /dev/null 2>&1; then
  echo "suanpan-fetch: the archive is not the one in third_party/suanpan.sha256: not installed" >&2
  exit 1
fi
tar -xzf "$work/archive.tar.gz" --no-same-owner -C "$work"
new="$work/$name"
# It must start here: another C library, or a file system that runs nothing, shows now.
if ! said=$(HOME="$work" "$new/suanPan" -nc -nu -v 2>&1); then
  printf 'suanpan-fetch: suanPan does not start on this machine:\n%s\n' "$said" >&2
  exit 1
fi
version=$(printf '%s\n' "$said" | sed -n 's/.*The binary (\([0-9.]*\)).*/\1/p' | head -1)
echo "$sum" > "$new/$mark"
rm -rf "$to"
mv "$new" "$to"
echo "suanpan-fetch: suanPan ${version:-$short} is in $to ($(du -sh "$to" | cut -f1)); solve.run now calculates every house twice"
