# dxf-roundtrip-mismatch

`out/` is the release of `house-a` as `export.all` with `only: dxf` wrote it (PR 6.4), cut down to
the plan of the roof, with one fault: in `out/drawings/A-10_roof.dxf` one of the four edges of the
roof, the first line on the layer `COVER`, is gone. `out/manifest.json` is as written but for its
lists of files and of drawings. The check `export` reads the drawing back and finds three lines there
where the manifest counts four; its strings, its dimensions and its frame are as they were: exactly
`dxf-roundtrip-mismatch`.
