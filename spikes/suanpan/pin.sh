#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Writes third_party/suanpan.sha256 for the commit in third_party/suanpan.rev. When
# .github/workflows/suanpan.yml builds a new commit, it publishes the archives with their sha256
# files in the prerelease suanpan-<first 7 characters of the commit>; this script takes those
# sha256 lines (after a format check) and writes them to the file. Commit the file: the next run
# of the workflow downloads both archives and checks them against it, and run.sh does the same
# on the tablet.
#
#   bash spikes/suanpan/pin.sh
set -euo pipefail
root=$(cd "$(dirname "$0")/../.." && pwd)
rev=$(tr -d '[:space:]' < "$root/third_party/suanpan.rev")
short=${rev:0:7}
base="https://github.com/sikkatu/SIKKATU/releases/download/suanpan-$short"

fetch() { # url
  if command -v curl >/dev/null; then curl -fsSL "$1"; else wget -q -O - "$1"; fi
}

lines=""
for arch in amd64 arm64; do
  name="suanPan-$short-linux-$arch.tar.gz"
  if ! line=$(fetch "$base/$name.sha256"); then
    echo "no $name.sha256 in the prerelease suanpan-$short yet: wait for the suanpan workflow to finish" >&2
    exit 1
  fi
  line=$(printf '%s\n' "$line" | head -1)
  sum=${line%% *}
  if ! [[ "$sum" =~ ^[0-9a-f]{64}$ ]] || [ "${line##* }" != "$name" ]; then
    echo "unexpected content of $name.sha256: $line" >&2
    exit 1
  fi
  lines+="$sum  $name"$'\n'
done
printf '%s' "$lines" > "$root/third_party/suanpan.sha256"
echo "third_party/suanpan.sha256 for suanPan $rev:"
cat "$root/third_party/suanpan.sha256"
