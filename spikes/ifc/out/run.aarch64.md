# S-IFC run on aarch64

- rustc 1.99.0 (b940084d7 2026-09-28)
- Linux 6.6.118-android15-8-gc4127a25dcf3-ab15863337-4k aarch64

## Files

| file | bars | bar types | size, MiB | build + write, s | read, s | products | read back equals written |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `house-full-swept.ifc` | 5227 | 13 | 2.77 | 0.22 | 0.02 | 5342 | yes |
| `house-full-mapped.ifc` | 5227 | 13 | 2.04 | 0.08 | 0.02 | 5342 | yes |
| `house-main-swept.ifc` | 1744 | 9 | 0.77 | 0.04 | 0.01 | 1859 | yes |
| `house-main-mapped.ifc` | 1744 | 9 | 0.70 | 0.03 | 0.01 | 1859 | yes |
| `house-none.ifc` | 0 | 0 | 0.05 | 0.00 | 0.00 | 115 | yes |

## Probe binary (release, stripped)

| build | bytes |
| --- | --- |
| without cadbridge | 2299968 |
| with cadbridge (`--features cad-lib`) | 18227576 |

## mesh_report

```text
cad-lib: out/house-full-mapped.ifc: 0.37 s, products 5336, ok 5336, empty 0, failed 0, triangles 307718, mesh_ms 237, verdict none
cad-lib: out/house-full-swept.ifc: 0.54 s, products 5336, ok 5336, empty 0, failed 0, triangles 307718, mesh_ms 384, verdict none
cad-lib: out/house-main-mapped.ifc: 0.16 s, products 1853, ok 1853, empty 0, failed 0, triangles 48080, mesh_ms 75, verdict none
cad-lib: out/house-main-swept.ifc: 0.12 s, products 1853, ok 1853, empty 0, failed 0, triangles 48080, mesh_ms 73, verdict none
cad-lib: out/house-none.ifc: 0.01 s, products 109, ok 109, empty 0, failed 0, triangles 1424, mesh_ms 2, verdict none
cadtool: out/house-full-mapped.ifc: 0.57 s, products 5336, ok 5336, empty 0, failed 0, triangles 307718, mesh_ms 421, verdict none
cadtool: out/house-full-swept.ifc: 0.60 s, products 5336, ok 5336, empty 0, failed 0, triangles 307718, mesh_ms 416, verdict none
cadtool: out/house-main-mapped.ifc: 0.17 s, products 1853, ok 1853, empty 0, failed 0, triangles 48080, mesh_ms 93, verdict none
cadtool: out/house-main-swept.ifc: 0.14 s, products 1853, ok 1853, empty 0, failed 0, triangles 48080, mesh_ms 71, verdict none
cadtool: out/house-none.ifc: 0.06 s, products 109, ok 109, empty 0, failed 0, triangles 1424, mesh_ms 7, verdict none
```
