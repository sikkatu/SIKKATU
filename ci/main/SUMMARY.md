# ci on main: failure

- commit: `027c29cba4c1e88736e2f19da52e7080acc6dba2` Project status: PR 3.9 completed
- run: https://github.com/sikkatu/SIKKATU/actions/runs/49872091996 (attempt 1, event push)
- written: 2026-12-16T18:36:27Z

| Job | Result | Minutes | Failed steps |
| --- | --- | --- | --- |
| spike-ifc | success | 0.6 |  |
| spike-operit | success | 0.5 |  |
| deny | success | 0.9 |  |
| spike-geopdf | success | 3.6 |  |
| spike-dxf | success | 5.8 |  |
| cad-lib (ubuntu-latest) | success | 2.8 |  |
| test | failure | 8.4 | 8. cargo test --workspace |
| spike-suanpan | success | 1.6 |  |
| cad-lib (ubuntu-22.04-arm) | success | 3.6 |  |

Logs: `logs/<job>.log`, the last 3000 lines of each finished job.
