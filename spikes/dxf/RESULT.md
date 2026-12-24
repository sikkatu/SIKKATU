# S-DXF: drawings through `acadrust`

Run: `bash spikes/dxf/run.sh` (first `cargo test --release`, then `out/probe.dxf` and `out/run.txt`).
CI job `spike-dxf` runs the tests and checks that `out/probe.dxf` and `out/run.txt` are what the
code writes (the file is byte-for-byte reproducible).
Licence of `acadrust` `=0.6.9` is MPL-2.0 (compatible with AGPL-3.0, allow-listed in `deny.toml`).

Written with `acadrust` 0.5.5 and checked in SikkatuCAD 1.3.3 (PR 0.3); since PR 3.16 with 0.6.9
and the core of SikkatuCAD at commit `c02373a`, the version both projects take (at its release
1.5.0, commit `9bd5b9a`, since PR 6.10, with the same results). The same objects
and layers come back; the file is 12 KB longer (header variables, records of objects) and has no
object with the handle 0 any more (`ezdxf` refused the old file for it), and the tests pass as before, but for the cells of
the table (finding 5). The pictures and the check on the tablet below are of the first file.

## The test sheet

`src/lib.rs` builds one sheet the way the drawing rules propose it: a plan at 1:1 in model space,
in millimetres, with an A3 frame (21 000 x 14 850 mm) and a title drawn at 1:50; the same plan once
more through a paper layout `A3` with a viewport at 1:50. Layers carry the names of the layer table
of the rules: `AXIS`, `WALL`, `WALL-CUT`, `HATCH-CUT`, `COL`, `DIM`, `TEXT`, `FRAME`, `TITLE`.

`out/sikkatucad-1.3.3.png` is the sheet as the core of SikkatuCAD 1.3.3 draws it
(`cadtool view out/probe.dxf --fit all --size 1600x1140`, x86_64). That picture has no dash
patterns: `cadtool` draws every line solid, while the app gets the pattern of each line
(`lt` in `scene`) and dashes it on the screen.

## Results

`tests/roundtrip.rs` (12 tests): written, read back by `acadrust`, compared.
`tests/sikkatucad.rs` (6 tests): read by the core of SikkatuCAD (`cadbridge`, without JNI)
in the same process, through `cadbridge::api_global::call` (`info`, `scene`).

| Item | `acadrust` round trip | SikkatuCAD core |
| --- | --- | --- |
| AC1027, unit | version kept; `$INSUNITS` = 4 | `dwg_version` AC1027, `units` Millimeters |
| `Line`, `Arc`, `Circle`, `LwPolyline` | counts per type and per layer match | all read, `unsupported` and `warnings` empty |
| `Text`, `MText` with Cyrillic and one `Text` in Thai, text style `SKT` (TrueType `tahoma.ttf`) | strings byte-identical, style and font file kept (the TrueType face name is not: finding 8) | strings identical on the screen; Thai drawn with its marks above the letters |
| Layer colours; line type `SKT_DASHDOT` on layer `AXIS` | colours, line type and its four elements kept | the axis line carries the pattern `[600, -150, 0, -150]` for the screen |
| `Hatch`: solid (`HATCH-CUT`) and `ANSI31` (`WALL-CUT`) | solid flag, pattern name, 45 degrees, 79.4 mm step, boundaries kept | the solid one is a fill; `ANSI31` gives 53 lines over the 5.8 m wall |
| Linear `Dimension`, style `SKT_DIM` | measurement 6000 = distance of the points; text not overridden; style kept | drawn from the style: `6000`, 125 mm text (2.5 mm x 50), arrows and extension lines by the style |
| Block `COL_MARK` and two `Insert`s (one turned 45 degrees) | block content, names, points, rotation kept | both drawn |
| `Table` 3 x 3 with Cyrillic | cell strings kept | grid and strings drawn, but the cell texts are **0.25 and 0.18 mm** high |
| Layout `A3` with a viewport at 1:50 | layout, viewports 1 and 2, scale 0.02 and target kept | **not shown**: SikkatuCAD shows model space only |
| XDATA of the application `SKT`: `guid:<GlobalId>` on a room outline | record and application kept | the outline answers with that GlobalId (`g`) |

## Findings for the writer of sheets (PR 6.4)

1. **Set `$INSUNITS` = 4.** `acadrust` writes 0 (no unit) by default; a reader then guesses.
2. **Set the total length of a line type yourself.** `LineType::add_element` leaves
   `pattern_length` (group 40) at 0.
3. **Dimensions need their style, not a block.** `acadrust` writes no picture block (`*D`);
   SikkatuCAD draws the dimension from `DIMDEC`, `DIMZIN`, `DIMTXT`, `DIMASZ`, `DIMEXO`, `DIMEXE`,
   `DIMGAP` times `DIMSCALE`. `SKT_DIM`: 0 decimals, 2.5 mm text and arrows, `DIMSCALE` = the
   scale of the sheet.
4. **Hatch pattern data is stored already scaled** (offset and dash lengths in model units).
5. **No `TABLE` on sheets.** `acadrust` writes no text height into the cells of a TABLE
   entity (only into the `TABLECONTENT` object), so a reader falls back to the heights of the table style, 0.25 and 0.18 mm; SikkatuCAD
   also takes the height of the content before a style override. Schedules are drawn with lines
   and `TEXT`. `table_cells_come_back_tiny` fails when this changes.
6. **No paper layouts.** They are written and read back correctly, but SikkatuCAD shows model
   space only. `add_layout` makes the overall viewport (id 1) itself; add only the viewport id 2.
7. **XDATA `SKT` works as rule 9 proposes**: SikkatuCAD reads `guid:<GlobalId>` of the
   application `SKT` as the identity of the object.
8. **Text style: Tahoma, by its file.** Tahoma has Latin, Cyrillic and Thai, so a CAD program
   on Windows shows every language of the sheets (Arial has no Thai); the wall sheets of
   SikkatuCAD use it too. `acadrust` keeps the font file (`tahoma.ttf`) but not the
   TrueType face name (AutoCAD keeps that as XDATA of `ACAD`); the file is what programs use.
9. **SikkatuCAD draws text smaller than the sheet does.** The 2D view of the app (1.3.3,
   `DxfCanvasView.kt`) sets the font size of a `TEXT` to 0.45 x its height on the screen and
   to at least 18 px; capitals come out at about a third of the height the DXF gives, and at
   the view of the whole sheet every label of this sheet sits at the 18 px floor (so do the
   0.18 mm cells of the table, which is why they look like the other labels there; zoomed
   in, they stay at 18 px). Whether labels of a sheet run into each other is therefore
   checked on the geometry by the writer of sheets, not by looking at SikkatuCAD.
10. **Two calls at once can lose a session of the global API of SikkatuCAD.** A request
    that names a file (`"path"`) opens a session by itself (at most 4; the least recently
    used auto-opened one is dropped to make room), and the operation runs after the session
    table is taken a second time (`api_global.rs`, `open_named` and then `call_inner`). A
    call from another thread in between can drop that session, and the request answers
    `no_session`. In CI one run of `tests/sikkatucad.rs` failed this way (six tests, six
    files); eight threads on eight files gave 5 such answers in 320 calls here, and none
    once the calls take one lock. The tests now call the core one at a time; Sikkatu calls
    the core one at a time too until SikkatuCAD runs the open and the operation under one
    lock.

## Drawing rules (confirmed by the owner on 2026-12-14)

| Rule | Decision | Evidence |
| --- | --- | --- |
| Version | AC1027 (R2013) | read and written by both |
| Sheet | one file per sheet; model space at 1:1 in millimetres; frame and title at the sheet scale; no paper layouts | finding 6 |
| Unit | `$INSUNITS` = 4 | finding 1 |
| Dimensions | real `Dimension` objects with the style `SKT_DIM` (`DIMSCALE` = sheet scale), text never overridden | finding 3 |
| Text | style `SKT`, TrueType `tahoma.ttf`; height in paper millimetres times the scale | Cyrillic and Thai intact in both; finding 8 |
| Schedules | lines and `TEXT`, not `TABLE` | finding 5 |
| Line types | own types (`SKT_*`) with lengths in model millimetres at the sheet scale, total length set | finding 2 |
| Link to the model | XDATA `SKT`: `guid:<GlobalId>`, application `SKT` in `APPID` | finding 7 |

## Checked on the tablet (2026-12-14)

`out/probe.dxf` as committed, opened in SikkatuCAD 1.3.3 on the tablet (as `probe_1.dxf`).
Screenshots in `shots/`, the status bar of the tablet cut off.

| Check | Answer | Screenshot |
| --- | --- | --- |
| 1. Cyrillic of the two labels and the title, the Thai label | yes: all readable; the table cells look like the other labels at this view (finding 9) | `shots/sheet.png` |
| 2. The dimension shows `6000` | yes | `shots/sheet.png` |
| 3. The column section filled, the wall strip hatched at 45 degrees | yes | `shots/fit.png` |
| 4. The layers with their colours, the axis dash-dot | yes: `0` and the nine layers of the sheet (the list counts drawn pieces: `WALL-CUT` 53 for the lines of one hatch); the axis is dash-dot | `shots/layers.png` |
| 5. Both column marks, the second turned 45 degrees | yes | `shots/sheet.png` |
| 6. The card of the room outline | `LWPOLYLINE` on `WALL`, GUID `0YvctVUKr0kugbFTf53O9L`, perimeter 20 000 mm, area 24 000 000 mm², closed, points (0, 4000) (6000, 4000) (6000, 8000) (0, 8000) | `shots/room-card.png`, `shots/room-points.png` |
| 7. The paper layout `A3` is not offered | yes, as expected (finding 6) | - |

The card of the table (`shots/table-card.png`) says its geometry cannot be typed in the
app: one more reason for schedules drawn with lines and `TEXT`, whose texts the user can
edit one by one.
