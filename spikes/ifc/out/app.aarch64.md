# S-IFC in the SikkatuCAD app on aarch64

SikkatuCAD API: {"api":1,"ok":true,"version":"1.3.1"}

| file | size, MiB | open + scene, s | drawable | shown by default | bars drawn | mesh failed | classes drawn | ok |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `house-full-swept.ifc` | 2.77 | 0.55 | 5336 | 5332 | 5227 | 0 | all | yes |
| `house-full-mapped.ifc` | 2.04 | 0.72 | 5336 | 5332 | 5227 | 0 | all | yes |
| `house-main-swept.ifc` | 0.77 | 0.16 | 1853 | 1849 | 1744 | 0 | all | yes |
| `house-main-mapped.ifc` | 0.70 | 0.17 | 1853 | 1849 | 1744 | 0 | all | yes |
| `house-none.ifc` | 0.05 | 0.01 | 109 | 105 | 0 | 0 | all | yes |

## Decisions from this run

- rebar default for the tablet: `full`: both full files open in 0.55 and 0.72 s; the cut-off is 30 s
- bar body: `IfcMappedItem`: the app draws every bar from both bodies (5227); the file is 2.04 MiB against 2.77 MiB
- classes to rewrite: none: every class is drawn in every file

## Handed to SikkatuCAD

Folder `s-ifc` of the API directory (Inbox), kept 30 days after its newest file; `folder.json`: written.

| file | sha256 in the app | same as here |
| --- | --- | --- |
| `s-ifc/house-full-swept.ifc` | `15f1391916cacbd36a942cd2cbd7bdf701f7d69475adaeaacbdb13c64f6867ee` | yes |
| `s-ifc/house-full-mapped.ifc` | `5c6a6eff3bf14367266a15df2c2bfcbac0fc839292bd2bc94103683a80cc172c` | yes |
