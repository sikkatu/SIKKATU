# S-IFC run on aarch64

- rustc 1.99.0 (b940084d7 2026-09-28)
- Linux 6.6.118-android15-8-gc4127a25dcf3-ab15863337-4k aarch64

## Files

| file | bars | bar types | size, MiB | build + write, s | read, s | products | read back equals written |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `house-full-swept.ifc` | 5227 | 13 | 2.77 | 0.24 | 0.04 | 5342 | yes |
| `house-full-mapped.ifc` | 5227 | 13 | 2.04 | 0.13 | 0.03 | 5342 | yes |
| `house-main-swept.ifc` | 1744 | 9 | 0.77 | 0.05 | 0.01 | 1859 | yes |
| `house-main-mapped.ifc` | 1744 | 9 | 0.70 | 0.04 | 0.01 | 1859 | yes |
| `house-none.ifc` | 0 | 0 | 0.05 | 0.00 | 0.00 | 115 | yes |

## Probe binary (release, stripped)

| build | bytes |
| --- | --- |
| without cadbridge | 2168896 |
| with cadbridge (`--features cad-lib`) | 10361992 |

## mesh_report

```text
cad-lib: out/house-full-mapped.ifc: 0.31 s, products 5336, ok 5336, empty 0, failed 0, triangles 307718, mesh_ms 234, verdict none
cad-lib: out/house-full-swept.ifc: 0.79 s, products 5336, ok 5336, empty 0, failed 0, triangles 307718, mesh_ms 618, verdict none
cad-lib: out/house-main-mapped.ifc: 0.16 s, products 1853, ok 1853, empty 0, failed 0, triangles 48080, mesh_ms 125, verdict none
cad-lib: out/house-main-swept.ifc: 0.16 s, products 1853, ok 1853, empty 0, failed 0, triangles 48080, mesh_ms 109, verdict none
cad-lib: out/house-none.ifc: 0.01 s, products 109, ok 109, empty 0, failed 0, triangles 1424, mesh_ms 2, verdict none
cadtool: out/house-full-mapped.ifc: 0.64 s, products 5336, ok 5336, empty 0, failed 0, triangles 307718, mesh_ms 469, verdict none
cadtool: out/house-full-swept.ifc: 0.58 s, products 5336, ok 5336, empty 0, failed 0, triangles 307718, mesh_ms 412, verdict none
cadtool: out/house-main-mapped.ifc: 0.14 s, products 1853, ok 1853, empty 0, failed 0, triangles 48080, mesh_ms 78, verdict none

## Probe binary (release, stripped)
cadtool: out/house-main-swept.ifc: 0.14 s, products 1853, ok 1853, empty 0, failed 0, triangles 48080, mesh_ms 67, verdict none

| build | bytes |
| --- | --- |
cadtool: out/house-none.ifc: 0.03 s, products 109, ok 109, empty 0, failed 0, triangles 1424, mesh_ms 4, verdict none
| without cadbridge | 2168896 |
```
| with cadbridge (`--features cad-lib`) | 10361992 |

## mesh_report

```text
cad-lib: out/house-full-mapped.ifc: 0.47 s, products 5336, ok 5336, empty 0, failed 0, triangles 307718, mesh_ms 364, verdict none
cad-lib: out/house-full-swept.ifc: 0.50 s, products 5336, ok 5336, empty 0, failed 0, triangles 307718, mesh_ms 350, verdict none
cad-lib: out/house-main-mapped.ifc: 0.12 s, products 1853, ok 1853, empty 0, failed 0, triangles 48080, mesh_ms 75, verdict none
cad-lib: out/house-main-swept.ifc: 0.14 s, products 1853, ok 1853, empty 0, failed 0, triangles 48080, mesh_ms 79, verdict none
cad-lib: out/house-none.ifc: 0.02 s, products 109, ok 109, empty 0, failed 0, triangles 1424, mesh_ms 5, verdict none
cadtool: out/house-full-mapped.ifc: 0.50 s, products 5336, ok 5336, empty 0, failed 0, triangles 307718, mesh_ms 376, verdict none
cadtool: out/house-full-swept.ifc: 0.55 s, products 5336, ok 5336, empty 0, failed 0, triangles 307718, mesh_ms 355, verdict none
cadtool: out/house-main-mapped.ifc: 0.16 s, products 1853, ok 1853, empty 0, failed 0, triangles 48080, mesh_ms 86, verdict none
cadtool: out/house-main-swept.ifc: 0.12 s, products 1853, ok 1853, empty 0, failed 0, triangles 48080, mesh_ms 67, verdict none
cadtool: out/house-none.ifc: 0.04 s, products 109, ok 109, empty 0, failed 0, triangles 1424, mesh_ms 6, verdict none
```
