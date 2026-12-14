# ci on main: failure

- commit: `b81ff99ac23c1b85d8428e534da05c80907a51aa` Project status: PR 3.1 in progress
- run: https://github.com/sikkatu/SIKKATU/actions/runs/49411462659 (attempt 1, event push)
- written: 2026-12-14T22:46:46Z

| Job | Result | Minutes | Failed steps |
| --- | --- | --- | --- |
| spike-suanpan | success | 2.5 |  |
| test | failure | 1.1 | 7. cargo clippy |
| spike-ifc | success | 0.7 |  |
| cad-lib (ubuntu-latest) | success | 2.6 |  |
| spike-operit | success | 0.6 |  |
| deny | success | 0.8 |  |
| cad-lib (ubuntu-22.04-arm) | success | 3.9 |  |
| spike-dxf | success | 4.6 |  |

Logs: `logs/<job>.log`, the last 3000 lines of each finished job.
