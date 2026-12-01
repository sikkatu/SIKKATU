# S-DXF: drawings through `acadrust`

Run: `bash spikes/dxf/run.sh` (first `cargo test --release`, then `out/probe.dxf` and `out/run.txt`).
Licence of `acadrust` `=0.5.5` is MPL-2.0 (compatible with AGPL-3.0, allow-listed in `deny.toml`).

## Covered by the test (`tests/roundtrip.rs`: write - file - read back - compare)

| Item | Result |
| --- | --- |
| AC1027 write (`DxfVersion::AC1027`) | yes |
| `Line`, `Arc`, `Circle`, `LwPolyline` | entity counts per type match after read-back |
| `Text` and `MText` with Cyrillic | strings byte-identical after read-back |
| Layers `SKT_WALLS` (red) and `SKT_TEXT` (white) | both layers survive the round trip and hold 4 and 2 entities on them |

## Not done (six `#[ignore]` tests in `tests/roundtrip.rs`; PR 0.3 is not accepted until all of them are green)

Layer line type; `Hatch` (pattern and solid); linear `Dimension`; block and `Insert`; `Table`;
a layout with a viewport at 1:50. Manual check of `out/probe.dxf` on the tablet in SikkatuCAD
(Cyrillic text, dimension value, hatch, layers, the viewport sheet, screenshots into
`spikes/dxf/shots/`) comes after those are done.

## Decision

Not accepted yet: all elements from the list above must pass first. Decisions on the drawing
conventions (DXF version, one file per sheet, geometry at 1:1 in model space, text style for
Cyrillic, paper layouts or model space only) are recorded here line by line after the run.