# ci on main: failure

- commit: `f8e50a9f91ebfacac52083cb4321a0b9bda61ef5` Remove .mailmap
- run: https://github.com/sikkatu/SIKKATU/actions/runs/51470798836 (attempt 1, event push)
- written: 2026-12-24T00:29:21Z

| Job | Result | Minutes | Failed steps |
| --- | --- | --- | --- |
| test | failure | 16.3 | 8. cargo test --workspace |
| deny | success | 0.8 |  |
| spike-suanpan | success | 1.5 |  |
| spike-dxf | success | 5.8 |  |
| spike-ifc | success | 0.6 |  |
| arm64 | success | 11.4 |  |
| advisories (.) | success | 0.7 |  |
| cad-lib (ubuntu-22.04-arm) | success | 3.3 |  |
| spike-geopdf | success | 4.7 |  |
| spike-operit | success | 0.6 |  |
| cad-lib (ubuntu-latest) | success | 5.5 |  |
| advisories (spikes/geopdf) | success | 0.6 |  |
| advisories (spikes/dxf) | success | 0.6 |  |
| advisories (spikes/suanpan) | success | 0.6 |  |
| advisories (spikes/ifc) | success | 0.7 |  |
| advisories (spikes/geom) | success | 0.7 |  |
| advisories (spikes/operit-probe) | success | 0.7 |  |

Logs: `logs/<job>.log`, the last 3000 lines of each finished job.
