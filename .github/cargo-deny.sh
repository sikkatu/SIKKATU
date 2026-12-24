#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# cargo-deny for a job of ci.yml: the release its authors keep on GitHub, known by its checksum,
# for the next steps of the job. Their action takes a Docker image of 300 MB from Docker Hub in
# every job, and when Docker Hub refuses, the run is red and the code is not at fault.
set -euo pipefail

version=0.22.2
sha256=9f831cfb5d03a5093c0810091a7bd3b5e4724a1288cbe5718d8ce8cef2590adf
name=cargo-deny-$version-x86_64-unknown-linux-musl
bin=$RUNNER_TEMP/cargo-deny

curl -fsSL --retry 5 --retry-all-errors -o "$RUNNER_TEMP/$name.tar.gz" \
  "https://github.com/EmbarkStudios/cargo-deny/releases/download/$version/$name.tar.gz"
echo "$sha256  $RUNNER_TEMP/$name.tar.gz" | sha256sum -c -
mkdir -p "$bin"
tar -xzf "$RUNNER_TEMP/$name.tar.gz" -C "$bin" --strip-components=1 --no-same-owner "$name/cargo-deny"
echo "$bin" >> "$GITHUB_PATH"
"$bin/cargo-deny" --version
