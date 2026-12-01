# Third-party notices

Sikkatu is licensed under AGPL-3.0-or-later (see `LICENSE`). This file records
third-party code included in the repository together with its licence text, as
required by the project licence policy.

Currently the project vendors no third-party source code. Dependencies pulled
by Cargo are listed by `cargo deny check licenses` and must stay within the
allow-list in `deny.toml` (MIT, Apache-2.0, BSD, ISC, Zlib, Unicode-3.0,
MPL-2.0, CC0-1.0, LGPL-3.0, GPL-3.0, AGPL-3.0 in their modern SPDX spellings
"-only" and "-or-later"). suanPan and XC are invoked as separate processes and
are not part of the build.
