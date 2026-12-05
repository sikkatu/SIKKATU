# S-IFC run on x86

- rustc 1.97.0 (2d8144b78 2026-07-07)
- Linux 6.18.44-fc-v1252 x86_64

## Files

| file | bars | bar types | size, MiB | build + write, s | read, s | products | read back equals written |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `house-full-swept.ifc` | 5227 | 13 | 2.77 | 0.24 | 0.06 | 5342 | yes |
| `house-full-mapped.ifc` | 5227 | 13 | 2.04 | 0.14 | 0.03 | 5342 | yes |
| `house-main-swept.ifc` | 1744 | 9 | 0.77 | 0.05 | 0.01 | 1859 | yes |
| `house-main-mapped.ifc` | 1744 | 9 | 0.70 | 0.06 | 0.01 | 1859 | yes |
| `house-none.ifc` | 0 | 0 | 0.05 | 0.00 | 0.00 | 115 | yes |

## Probe binary (release, stripped)

| build | bytes |
| --- | --- |
| without cadbridge | 2325528 |
| with cadbridge (`--features cad-lib`) | 12835320 |

## mesh_report

```text
cad-lib: out/house-full-mapped.ifc: 0.53 s, products 5336, ok 5336, empty 0, failed 0, triangles 307718, mesh_ms 438, verdict none
cad-lib: out/house-full-swept.ifc: 0.56 s, products 5336, ok 5336, empty 0, failed 0, triangles 307718, mesh_ms 432, verdict none
cad-lib: out/house-main-mapped.ifc: 0.13 s, products 1853, ok 1853, empty 0, failed 0, triangles 48080, mesh_ms 97, verdict none
cad-lib: out/house-main-swept.ifc: 0.12 s, products 1853, ok 1853, empty 0, failed 0, triangles 48080, mesh_ms 85, verdict none
cad-lib: out/house-none.ifc: 0.01 s, products 109, ok 109, empty 0, failed 0, triangles 1424, mesh_ms 1, verdict none
cadtool: out/house-full-mapped.ifc: 0.52 s, products 5336, ok 5336, empty 0, failed 0, triangles 307718, mesh_ms 381, verdict none
cadtool: out/house-full-swept.ifc: 0.60 s, products 5336, ok 5336, empty 0, failed 0, triangles 307718, mesh_ms 415, verdict none
cadtool: out/house-main-mapped.ifc: 0.12 s, products 1853, ok 1853, empty 0, failed 0, triangles 48080, mesh_ms 80, verdict none
cadtool: out/house-main-swept.ifc: 0.15 s, products 1853, ok 1853, empty 0, failed 0, triangles 48080, mesh_ms 91, verdict none
cadtool: out/house-none.ifc: 0.01 s, products 109, ok 109, empty 0, failed 0, triangles 1424, mesh_ms 2, verdict none
```
