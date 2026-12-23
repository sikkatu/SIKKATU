# ci on main: failure

- commit: `a008f8d6ade5ee617efe119c984339169774ef1f` Project status: PR 4.2 completed
- run: https://github.com/sikkatu/SIKKATU/actions/runs/51346262850 (attempt 1, event push)
- written: 2026-12-23T13:57:11Z

| Job | Result | Minutes | Failed steps |
| --- | --- | --- | --- |
| arm64 | success | 10.9 |  |
| spike-geopdf | success | 3.3 |  |
| spike-ifc | success | 0.7 |  |
| deny | success | 0.8 |  |
| spike-suanpan | success | 1.5 |  |
| spike-dxf | success | 6.4 |  |
| test | success | 16.8 |  |
| spike-operit | success | 0.4 |  |
| advisories (.) | success | 0.7 |  |
| advisories (spikes/operit-probe) | success | 0.5 |  |
| advisories (spikes/ifc) | success | 0.7 |  |
| cad-lib (ubuntu-22.04-arm) | success | 5.2 |  |
| advisories (spikes/geopdf) | success | 0.7 |  |
| advisories (spikes/dxf) | success | 0.8 |  |
| advisories (spikes/suanpan) | failure | 0.6 | 4. cargo deny check advisories |
| advisories (spikes/geom) | success | 0.6 |  |
| cad-lib (ubuntu-latest) | success | 4.3 |  |

Logs: `logs/<job>.log`, the last 3000 lines of each finished job.
