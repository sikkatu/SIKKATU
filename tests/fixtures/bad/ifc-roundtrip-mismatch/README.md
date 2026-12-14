# ifc-roundtrip-mismatch

`out/` is the release of `house-a` as `export.all` wrote it (PR 2.5), with one fault:
in `out/model.ifc` the `GlobalId` of the wall `wal-1` lost its last letter `Y` to a `Z`.
`out/manifest.json` is as written. The check `export` reads the file back and finds the
hash of the `GlobalId`s different from `counts.ifc` of the manifest: exactly
`ifc-roundtrip-mismatch`.
