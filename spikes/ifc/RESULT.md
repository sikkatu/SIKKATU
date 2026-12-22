# S-IFC: IFC writing and reinforcement

Probe: `spikes/ifc` (outside the workspace). Run: `bash spikes/ifc/run.sh`;
`CADTOOL=/path/to/cadtool` adds the external tool, `SIKKATU_CAD_TOKEN=...` (the API token of the
SikkatuCAD app 1.3.0 or newer, its HTTP switch on) adds the check in the running app (`app-check`).

Libraries:

- `openbim-ifc` 0.42.0, features `step`, `authoring`, `occurrence`;
- `ifc-occurrence` 0.4.0;
- with `--features cad-lib`: `cadbridge` of SikkatuCAD 1.3.5 (`https://github.com/sikkatu/SikkatuCAD`, commit `99ed40f`, tag `v1.3.5`; the runs below up to 2026-12-10 were made with 1.3.1, commit `46a1350`, which held serde_json at a release with known vulnerabilities, RUSTSEC-2026-0649, 0650 and 0659; the five files have the same sha256 with both) without default features, so without JNI; entry `cadbridge::api_global::call` with `"path"`, then `close_all`, for `mesh_report` in process.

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
- SikkatuCAD's mesher (`cadbridge::api_global::call`, in process) meshes every product of both `full` variants.

`app-check` has four tests of its own: HTTP framing, token and body sent, SHA-256, dates and versions. It was run on x86_64 against a stand-in of the app's HTTP API built around the same core of SikkatuCAD 1.3.1 (`cadbridge::api_global::call` and `call_bytes`, the routes and exchange folders of its `docs/API.md`). Every file passed, with the counts given below, and both full files were handed over with the same sha256.

The CI job `spike-ifc` repeats the build and the tests without `cadbridge` on x86_64. It uses the rustc of `rust-toolchain.toml` and prints the sha256 of the five files.

Reviewer's run on x86_64 with SikkatuCAD 1.3.1 (`out/run.x86.md`; rustc 1.97 with `--ignore-rust-version`, because 1.99 cannot be installed in that sandbox):

| file | bars | bar types | size, MiB | build + write, s | read, s | products |
| --- | --- | --- | --- | --- | --- | --- |
| `house-full-swept.ifc` | 5227 | 13 | 2.77 | 0.16 | 0.04 | 5342 |
| `house-full-mapped.ifc` | 5227 | 13 | 2.04 | 0.10 | 0.02 | 5342 |
| `house-main-swept.ifc` | 1744 | 9 | 0.77 | 0.04 | 0.01 | 1859 |
| `house-main-mapped.ifc` | 1744 | 9 | 0.70 | 0.03 | 0.01 | 1859 |
| `house-none.ifc` | 0 | 0 | 0.05 | 0.00 | 0.00 | 115 |

`mesh_report`, the full house, both paths:

- 5336 products, 0 failed, 307 718 triangles for both bodies;
- 0.41 s for both bodies in process (`cad-lib`), 0.45–0.48 s through `cadtool call`;
- meshing itself (`mesh_ms`) takes the same time for both bodies: 312–331 ms.

What each count leaves out:

- `mesh_report` and the `scene` of SikkatuCAD count 5336: the 5342 products of the census less six without a body of their own (site, building, three storeys, the roof).
- The default view of SikkatuCAD hides `IfcSpace`, `IfcOpeningElement` and `IfcVirtualElement` (`rust-bridge/src/view.rs`: "rooms, voids and virtual elements are not what people mean by the building"). So the app shows 5332 elements: 5336 less two openings and two spaces. `app-check` reports both numbers.

Probe binary, release, stripped:

- 2 451 272 bytes without `cadbridge`;
- 22 177 600 bytes with it.

With SikkatuCAD 1.1.0 the second number was 12 835 320 and with 1.2.0 21 577 064. Leaving JNI out takes the `jni` crates off the lock file, but the library itself grew: editing and rendering came in 1.2.0, hatches, tables and a vector font in 1.3.

## Tablet (aarch64, Operit)

### SikkatuCAD 1.1.0, 2026-12-05

Probe run: `bash spikes/ifc/run.sh`, rustc 1.99.0, `CADTOOL` from SikkatuCAD `55c10de`. The sha256 of all five files equal those of x86 (`out/sha256.aarch64.txt`, `out/sha256.x86.txt`). Ten round-trip tests pass.

`out/run.aarch64.md` of that day holds two runs written into one file at once. Its times cannot be used; the run with SikkatuCAD 1.3.1 below replaces it.

The five files in the app (OnePlus OPD2415, Android 16), from its FPS test dialog (`N elements / M tri / load N ms`), the app's own parse-and-mesh time:

| file | size, MiB | load, ms | elements / triangles | fps, avg | screenshot |
| --- | --- | --- | --- | --- | --- |
| `house-full-swept.ifc` | 2.77 | 526 | 5 332 / 307 706 | 118.6 | `shots/house-full-swept.png` |
| `house-full-mapped.ifc` | 2.04 | 487 | 5 332 / 307 706 | 92.0 | `shots/house-full-mapped.png` |
| `house-main-swept.ifc` | 0.77 | 87 | 1 849 / 48 068 | 92.1 | `shots/house-main-swept.png` |
| `house-main-mapped.ifc` | 0.70 | 94 | 1 849 / 48 068 | 91.9 | `shots/house-main-mapped.png` |
| `house-none.ifc` | 0.05 | 7 | 105 / 1 412 | 92.3 | `shots/house-none.png` |

The element counts are those of the default view (see above: openings and spaces hidden).

What the counts already show:

- The app built a mesh for every element that it shows by default.
- `house-none.ifc` gives 105: every element without bars, the door and the window among them.
- The bars add exactly their number, for both bodies: 1 849 − 105 = 1 744 in `main`, 5 332 − 105 = 5 227 in `full`.

What the screenshots show and what they do not:

- They are views from outside, from the north-east. The bars lie inside the concrete, and the door and the window are in the south wall.
- So the screenshots show neither the bars nor the door and window.
- The pixel comparison of `swept` and `mapped` only says that the outsides look alike.

### SikkatuCAD 1.3.1

One command; nothing is done on the screen:

```text
CADTOOL=<cadtool of SikkatuCAD v1.3.1, aarch64> SIKKATU_CAD_TOKEN=<token> bash spikes/ifc/run.sh
```

It writes:

- `out/run.aarch64.md`: the tests, the probe binary with and without `cadbridge`, `mesh_report` on both paths;
- `out/app.aarch64.md`: the five files in the app (open time, what is drawn per class, `mesh_report`), the decisions of the run and the files handed over;
- `shots/app-<file>-front.png` (level 1 from the south: door and window) and `shots/app-<file>-rebar.png` (the bars alone). The app draws them through `view` from the meshes its 3D screen shows.

Run of 2026-12-10 (rustc 1.99.0, Android kernel 6.6, SikkatuCAD 1.3.1):

- every file passed: all classes drawn, `mesh_report` without failures on both paths;
- both full files are in the folder `s-ifc` with the same sha256 as here;
- the nine pictures are byte for byte the ones the same core draws on x86.

### Files for SikkatuCAD

SikkatuCAD measures open time, memory and frame rate on its side. It gets two files for that: `house-full-swept.ifc` and `house-full-mapped.ifc`.

- `app-check` leaves both, with a `folder.json`, in the exchange folder `s-ifc` of the app's API directory and deletes the other three.
- SikkatuCAD lists the folder in its Inbox ("Sikkatu S-IFC probe: house with 5227 bars") and keeps it 30 days after its newest file.
- `app-check` compares the sha256 that the app lists with the files here.
- Without the app they are in `out/`, or `s-ifc-probe write --rebar full --body swept|mapped --out FILE` makes them anywhere. Their sha256 is in `out/sha256.x86.txt` and is the same on aarch64.

## Decisions

1. **`rebar` default for the tablet**: `full`.
   - The rule: `full` when both full files open in the app in 30 s or less, otherwise `main`.
   - SikkatuCAD 1.3.1 on the tablet: 0.55 s for `house-full-swept.ifc`, 0.72 s for `house-full-mapped.ifc` (`open` + `scene`, `out/app.aarch64.md`); 1.1.0 loaded them in 526 and 487 ms (FPS test dialog).
   - `app-check` applies the rule on every run: "Decisions from this run" in `out/app.aarch64.md`.
2. **Bar body**: `IfcMappedItem`, on these grounds:
   - the file is 26 % smaller (2.04 against 2.77 MiB);
   - SikkatuCAD builds the same triangles from both bodies (307 718 in `mesh_report`), and the app draws every bar of both (5 227: the 1.1.0 counts above, and `app-check` on every run);
   - meshing takes the same time for both on x86, so the choice rests on the file size. SikkatuCAD expands the shared body per bar in its output (its `docs/NOTES.md`, 2026-12-08).
3. **Classes to rewrite**: none.
   - Every class reads back unchanged and meshes without failure on x86.
   - On the tablet the app draws every element (the counts above).
   - `app-check` checks every class in every file; the door and window show in `shots/app-*-front.png`.
4. **`CadLib` or `CadTool`**: `CadTool` stays the default.
   - Binary: `cadbridge` makes the probe 18.2 MB instead of 2.3 MB on the tablet, 22.2 MB instead of 2.5 MB on x86.
   - `mesh_report` of the full house: on x86 0.41 s in process against 0.45–0.48 s through `cadtool`; on the tablet 0.37 s (`mapped`) and 0.54 s (`swept`) in process against 0.57 and 0.60 s (`out/run.aarch64.md`).
   - In process saves at most 0.2 s per report on the tablet and costs 16 MB of binary. For a report made once per check that is not worth it.

## Notes for SikkatuCAD

- The bars and the two roof slabs have no storey in SikkatuCAD 1.2.0 and 1.3.1 (`scene`, `view`: `"storey": null`). The probe contains their wholes only: each bar is part of its host, the slabs are parts of the `IfcRoof`. `storey_of` does not follow `IfcRelAggregates` up to the whole, so a storey filter hides them.

## Notes for PR 2.5 and 5.6

- `ifc_occurrence::create` writes the occurrence only. `IfcRelDefinesByType`, `IfcRelAggregates`, `IfcRelVoidsElement`, `IfcRelFillsElement` and containment are written separately.
- `create` stages into an `ifc::Transaction`. Commit it before the next occurrence refers to anything staged there.
- The STEP header time stamp must be fixed, or two writes differ.
- Every direction here is axis-aligned or a 3-4-5 slope, so no trigonometry enters the file. Placements turned by other angles in `sikkatu-ifc` need `libm`, as the workspace rules require.
- The `authoring` feature of `openbim-ifc` needs `ifc-schema` 0.3.7 or newer. A lock file that pinned 0.3.3 through `ifc-occurrence` has to be regenerated.
