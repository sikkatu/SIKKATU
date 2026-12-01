# Step 0: platform probe

Script: `spikes/step0/step0.sh` (run: `bash step0.sh`, model API address via `SIKKATU_API_URL`).
Run date: 2026-11-29. Hardware: Android tablet, Linux arm64 in Operit (PRoot, Ubuntu 24.04 / glibc 2.39), 8 cores, 15 432 MB RAM.

| Check | Result | What we do instead |
| --- | --- | --- |
| Architecture `uname -m` | OK - `aarch64` | - |
| C library | OK - `getconf GNU_LIBC_VERSION = glibc 2.39` | - |
| `rustc` | OK - 1.100.1 (need 1.99 or newer); rustup installs the toolchain | - |
| `cargo` | OK - 1.100.1 | - |
| `cc`, `make`, `git`, `python3` | OK - found in `/usr/bin` | - |
| `cmake` | **FAIL** - not found; `apt-get install cmake` is unavailable in this environment (exit 100, protected FS) | suanPan is built in CI under `aarch64-unknown-linux-gnu` (where the image has cmake) and copied to the tablet as a ready binary; if cmake becomes available later - build on the tablet |
| `libhdf5` / `pkg-config` | **FAIL** - no `pkg-config`, hdf5 cannot be checked | HDF5 is only needed by suanPan and `ModalRecorder` parsing; suanPan builds from the CI image; the HDF5 reading method is decided by the S-SUANPAN spike (`hdf5-pure` without C is the preferred candidate) |
| Disk: `$HOME` and `/sdcard` | OK - 284 GB free on both (shared partition) | - |
| Memory (`/proc/meminfo`, no `free` utility) | OK - 15 432 MB total, 5 769 MB available | - |
| `nproc` | OK - 8 | - |
| Probe crate build (`serde_json`, `httparse`, `ureq`) under aarch64 | OK - 28 s, binary 470 872 bytes | - |
| HTTPS `ureq` request to `https://api.openai.com/v1/models` | OK - `HTTP 401` (tablet TLS and network work, 401 without a key is enough). This is not the owner model API address: it has not been named yet. When it is - rerun `SIKKATU_API_URL=<address> bash spikes/step0/step0.sh` and record the `tls-net` row here | - |
| Script exit code | 0 (the script always exits 0; the FAIL count is printed in the `summary` row) | - |

## Outcome

The `sikkatu` binary for the tablet is built **on the tablet itself** (aarch64 Linux, rustup installs the needed rustc, workspace crate build takes tens of seconds). suanPan is built in CI under `aarch64-unknown-linux-gnu` and copied over as a ready binary (`cmake` is missing in the tablet environment).

Two FAIL rows: `cmake` and `libhdf5`. Each has a "what we do instead" entry (see the table).