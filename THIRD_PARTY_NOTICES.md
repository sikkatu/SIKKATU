# Third-party notices

Sikkatu is licensed under AGPL-3.0-or-later (see `LICENSE`). This file records
third-party code included in the repository together with its licence text, as
required by the project licence policy.

Currently the project vendors no third-party source code. Dependencies pulled
by Cargo are listed by `cargo deny check licenses` and must stay within the
allow-list in `deny.toml` (MIT, MIT-0, Apache-2.0, BSD, ISC, Zlib, Unicode-3.0,
MPL-2.0, CC0-1.0, LGPL-3.0, GPL-3.0, AGPL-3.0 in their modern SPDX spellings
"-only" and "-or-later"). suanPan and XC are invoked as separate processes and
are not part of the build.

With the optional cargo feature `cad-lib` of `sikkatu-verify` (PR 2.1) the core of
SikkatuCAD (`cadbridge`, AGPL-3.0-or-later, same owner) is linked in. It brings
`openbim-ifc` and its `ifc-*` crates ("AGPL-3.0-or-later OR LicenseRef-Commercial")
and the `axiolid-*` crates ("MPL-2.0 OR LicenseRef-Commercial"); Sikkatu takes them
under the open licence of each pair. `deny.toml` checks every feature
(`[graph] all-features = true`), so this tree is checked although the feature is off
by default. Since PR 2.6 `sikkatu-ops` and `sikkatu-cli` pass the feature through
(`cargo build -p sikkatu-cli --features cad-lib`), so the `sikkatu` binary can carry the
core; the default build runs the external `cadtool` instead. Since PR 6.10 the program in the
package of Operit carries it, at the release 1.5.0 of SikkatuCAD; the core writes on its pictures,
and since PR 6.9 on the sheets it prints, with DejaVu Sans (the licence of Bitstream Vera) and Noto
Sans Thai (OFL-1.1), whose licences go with the program as well.

Since PR 2.5 `sikkatu-ifc` links `openbim-ifc` 0.42.0 and its `ifc-*` crates in every
build (features `step`, `authoring` and `occurrence`; `validate` in its tests only),
under AGPL-3.0-or-later, the open licence of the pair.

Since PR 3.1 `sikkatu-llm` talks to the network with `ureq` 3 over `rustls` with the
`ring` provider (Apache-2.0 AND ISC) and the certificates of the system
(`rustls-native-certs`); it validates answers with `jsonschema` 0.66 without its
network features. `jsonschema` brings `borrow-or-share` under MIT-0 (MIT No
Attribution, OSI approved, no conditions), which `deny.toml` allows for that reason.

Since PR 3.3 `sikkatu-brief` reads and writes sketches with `acadrust` (MPL-2.0, the DXF
crate of SikkatuCAD, 0.6.9 since PR 3.16, the version the spike S-DXF checks), unchanged and as a separate
crate, so MPL-2.0 asks nothing of the rest of Sikkatu; `sikkatu-geom` uses `libm` (MIT OR
Apache-2.0) for the UTM projection.

Since PR 3.9 `sikkatu-brief` reads site investigation reports in PDF with `pdf_oxide`
0.3.78 (MIT OR Apache-2.0, pure Rust, the version the spike S-GEOPDF of PR 3.8 checked)
with its feature `rendering`, which draws a scanned page with `tiny-skia` (BSD-3-Clause)
and finds the fonts of the system with `fontdb` (MIT). Every crate of its tree has a
licence of the allow-list (some under one branch of a choice, such as MIT of
"Unlicense OR MIT"); none of them is C code to build. Since PR 6.9 `sikkatu-docs` makes one
file of several printed sheets with it.

Since PR 6.7 `sikkatu-api` reads HTTP requests with `httparse` 1.10 (MIT OR Apache-2.0),
which `ureq` had brought before; since PR 6.10 `sikkatu-verify` reads the answers of SikkatuCAD
with it.

Since PR 6.9 `cargo xtask operit-pkg` writes the package of Operit with `flate2` (MIT OR
Apache-2.0) and `zip` (MIT), which the readers of sketches and of reports had brought before.
When the program goes into the package, `THIRD_PARTY_LICENSES.txt` goes with it: the licences
of every crate it is built from. The tests of `xtask` run the scripts of the package in QuickJS
through `rquickjs` 0.15 (MIT, and so is QuickJS), C code that is built for the tests alone.
