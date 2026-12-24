# Records of SikkatuCAD

What the core of SikkatuCAD says of the IFC files of the samples, for the check `mesh`
in tests and CI without SikkatuCAD (`CadRecorded` of `sikkatu-verify`, and the
stand-ins for `cadtool` in `tests/stub/`).

- `house-a.json`, `house-b.json`: the reply of
  `cadtool call <sample>.ifc '{"op":"mesh_report","detail":"problems"}'` (SikkatuCAD
  1.3.5, commit `99ed40f`; `house-b` since PR 5.7, when its slopes began to meet at the
  ridge, `c02373a`), with three keys beside it: `recorded` (`true`, a live run),
  `source` (the command and the version) and `ifc_sha256` (the file the reply is about:
  the line of `tests/ifc/<sample>.sha256`). Written by
  `cargo xtask cad-record --cadtool PATH --version TEXT`; the output of that run goes
  into the PR.
- `house-a-failed.json`: `house-a.json` edited by hand (`recorded: false`): the wall
  `wal-1` failed to mesh. It gives `ifc-mesh-failed`.

`cargo test -p sikkatu-verify cad_view` holds `ifc_sha256` against `tests/ifc/`: when
the writer changes the IFC file of a sample, its record is made again, and
`house-a-failed.json` takes the new `ifc_sha256` by hand.
