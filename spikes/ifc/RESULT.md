# S-IFC: IFC writing and reinforcement

Probe: `spikes/ifc` (outside the workspace). Run: `bash spikes/ifc/run.sh`, or
`CADTOOL=/path/to/cadtool bash spikes/ifc/run.sh` to time the external tool too.

Libraries:

- `openbim-ifc` 0.42.0, features `step`, `authoring`, `occurrence`;
- `ifc-occurrence` 0.4.0;
- with `--features cad-lib`: `cadbridge` of SikkatuCAD 1.1.0, commit `55c10de`, for `mesh_report` in process.

## What the probe writes

A synthetic two-storey house on a piled raft, IFC4, lengths in millimetres:

- foundation storey:
  - raft `IfcFooting` `PILE_CAP`;
  - 17 grade beams `IfcFooting` `FOOTING_BEAM`;
  - 13 piles `IfcPile` `DRIVEN`;
  - a separate pile cap `IfcFooting` `PILE_CAP`;
- level 1 and level 2:
  - 12 columns `IfcColumn` `COLUMN` per level;
  - 17 beams `IfcBeam` `BEAM` per level;
  - four outer walls `IfcWall` `SOLIDWALL` per level, with `Pset_WallCommon`;
  - one `IfcSpace` `INTERNAL` per level;
- level 1 only:
  - two openings `IfcOpeningElement` in the south wall (`IfcRelVoidsElement`), filled by `IfcDoor` and `IfcWindow` (`IfcRelFillsElement`);
  - a straight stair `IfcStair`;
- level 2 only:
  - two floor slabs `IfcSlab` `FLOOR`;
  - a gable roof `IfcRoof` `GABLE_ROOF` aggregating two sloped `IfcSlab` `ROOF`;
- `IfcMaterial` concrete on every concrete element; steel on every bar type (`IfcRelAssociatesMaterial`);
- bars `IfcReinforcingBar`:
  - in the raft, the slabs, the beams, the columns, the piles and the cap;
  - each aggregated into its host (`IfcRelAggregates`);
  - typed by one `IfcReinforcingBarType` per position (`IfcRelDefinesByType`).

The type carries `NominalDiameter`, `CrossSectionArea` (square metres, the project's area unit), `BarLength` and `BarSurface`. The bar leaves its IFC4-deprecated attributes unset.

How the entities are made:

- **Occurrences** (walls, slabs, columns, beams, footings, piles, roof, stair, openings, door, window, bars): `ifc_occurrence::create`. It checks the `PredefinedType` token and the occurrence/type pairing.
- **Everything else**: `ifc::EntityBuilder`. It sets attributes by name and refuses an unknown attribute, a missing required one, or a value of the wrong type.
- **`GlobalId`**: `ifc::name_based_guid` over a stable key. The same variant gives the same bytes on every write. An element keeps its `GlobalId` in every `rebar` variant.

Variants: `rebar` = `full` (every bar), `main` (no ligatures), `none` (no bars, no bar types, no steel). Two bodies for the bars:

- `swept` — each bar has its own `IfcSweptDiskSolid` along its own polyline;
- `mapped` — one `IfcRepresentationMap` per bar type, and each bar an `IfcMappedItem` with its own placement.

## Checked on x86_64

`cargo test --release --features cad-lib` runs ten tests. All of them pass:

- every required class (`REQUIRED_CLASSES`) is written;
- `full` has at least 5000 bars, `main` has no ligatures, `none` has no bars;
- a second write is byte-identical;
- reading back gives the same entity count per class, the same products and the same `GlobalId`s, all distinct;
- non-bar elements keep their `GlobalId`s across variants;
- every bar has exactly one type and exactly one host, and every type is steel;
- `swept` has one `IfcSweptDiskSolid` per bar, and `mapped` one `IfcMappedItem` per bar;
- door and window fill two openings of one wall;
- footing, pile, roof and stair carry the intended predefined types;
- SikkatuCAD's mesher (`cadbridge`, in process) meshes every product of both `full` variants.

The CI job `spike-ifc` repeats the build and the tests without `cadbridge` on x86_64. It uses the rustc of `rust-toolchain.toml` and prints the sha256 of the five files.

Reviewer's run on x86_64 (`out/run.x86.md`; rustc 1.97 with `--ignore-rust-version`, because 1.99 cannot be installed in that sandbox):

| file | bars | bar types | size, MiB | build + write, s | read, s | products |
| --- | --- | --- | --- | --- | --- | --- |
| `house-full-swept.ifc` | 5227 | 13 | 2.77 | 0.24 | 0.06 | 5342 |
| `house-full-mapped.ifc` | 5227 | 13 | 2.04 | 0.14 | 0.03 | 5342 |
| `house-main-swept.ifc` | 1744 | 9 | 0.77 | 0.05 | 0.01 | 1859 |
| `house-main-mapped.ifc` | 1744 | 9 | 0.70 | 0.06 | 0.01 | 1859 |
| `house-none.ifc` | 0 | 0 | 0.05 | 0.00 | 0.00 | 115 |

`mesh_report`, the full house, both paths:

- 5336 products, 0 failed, 307 718 triangles for both bodies;
- 0.53 s in process (`cad-lib`), 0.52 s through `cadtool call`.

`mesh_report` counts six products fewer than the census: site, building, three storeys and the roof have no body of their own.

Probe binary, release, stripped:

- 2 325 528 bytes without `cadbridge`;
- 12 835 320 bytes with it.

## Tablet (aarch64, Operit)

Probe run on the tablet (aarch64, Android, rustc 1.99.0): `bash spikes/ifc/run.sh` with
`CADTOOL` pointing at `cadtool` built from `sikkatucad` commit `55c10de` (the probe itself is in
`out/run.aarch64.md`; sha256 of all five files is byte-identical to x86 — `run.sh` ends with
`OK: the five files are byte-identical on x86 and aarch64`).

`mesh_report` on the tablet, both paths (see `out/run.aarch64.md`): cad-lib 0.47–0.50 s and
cadtool 0.50–0.55 s for the full house (both bodies, 5336 products, 0 failed, 307 718 triangles).

Ten round-trip tests pass on the tablet as well.

The five files were opened in SikkatuCAD 1.1.0 on the tablet (OnePlus OPD2415, Android 16).
The app reports the load time itself in its FPS test dialog (`N elements / M tri / load N ms`),
so the time is the app's own parse-and-mesh time from picking the file to a drawn model, not a
stopwatch on the agent side. The element count matches the probe census (site, building
and three storeys have no body of their own). Rebar visibility was checked by pixel
diff: `swept` and `mapped` render identically, so `IfcMappedItem` bars are shown.

| file | size, MiB | load in SikkatuCAD, ms | elements / triangles | fps, avg | screenshot |
| --- | --- | --- | --- | --- | --- |
| `house-full-swept.ifc` | 2.77 | 526 | 5 332 / 307 706 | 118.6 | `shots/house-full-swept.png` |
| `house-full-mapped.ifc` | 2.04 | 487 | 5 332 / 307 706 | 92.0 | `shots/house-full-mapped.png` |
| `house-main-swept.ifc` | 0.77 | 87 | 1 849 / 48 068 | 92.1 | `shots/house-main-swept.png` |
| `house-main-mapped.ifc` | 0.70 | 94 | 1 849 / 48 068 | 91.9 | `shots/house-main-mapped.png` |
| `house-none.ifc` | 0.05 | 7 | 105 / 1 412 | 92.3 | `shots/house-none.png` |

Pixel checks (`shots/rebar-closeup-swept-vs-mapped.png`): `full-swept` against `full-mapped`
differs only in the title bar text (0.042 % of pixels, the 3D render is identical), and `main`
is the same (0.048 %). `full` against `none` differs by 0.176 % of pixels — the rebar itself.

## Decisions

Proposals from the x86 run; each one is confirmed or changed after the tablet run.

1. **`rebar` default for the tablet**: `full`. `house-full-swept.ifc` opens in 526 ms and
   `house-full-mapped.ifc` in 487 ms — well under the 30 s cut-off, in the app's own load time.
   `main` (87–94 ms) remains the fallback for weaker devices.
2. **Bar body**: `IfcMappedItem`. The mapped file is 26 % smaller (2.04 against 2.77 MiB), the
   load is not slower (487 against 526 ms), and the pixel diff shows the bars render identically
   to the per-bar `IfcSweptDiskSolid` version (`shots/rebar-closeup-swept-vs-mapped.png`).
3. **Classes to rewrite**: none. Every class reads back unchanged and meshes without failure on
   x86 and on the tablet; the five in-app screenshots (`shots/house-*.png`) show each model with
   its expected element count (5 332 / 1 849 / 105) and no empty file.
4. **`CadLib` or `CadTool`**: `CadTool` stays the default. On the tablet `cadbridge` adds 8.2 MB to
   the binary (2 168 896 without, 10 361 992 with) and `mesh_report` is not faster in process
   (cad-lib 0.47–0.50 s against cadtool 0.50–0.55 s on the full house).

## Notes for PR 2.5 and 5.6

- `ifc_occurrence::create` writes the occurrence only. `IfcRelDefinesByType`, `IfcRelAggregates`, `IfcRelVoidsElement`, `IfcRelFillsElement` and containment are written separately.
- `create` stages into an `ifc::Transaction`. Commit it before the next occurrence refers to anything staged there.
- The STEP header time stamp must be fixed, or two writes differ.
- Every direction here is axis-aligned or a 3-4-5 slope, so no trigonometry enters the file. Placements turned by other angles in `sikkatu-ifc` need `libm`, as the workspace rules require.
- The `authoring` feature of `openbim-ifc` needs `ifc-schema` 0.3.7 or newer. A lock file that pinned 0.3.3 through `ifc-occurrence` has to be regenerated.
