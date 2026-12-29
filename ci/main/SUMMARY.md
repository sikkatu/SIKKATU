# ci on main: failure

- commit: `d3ac0fc6691d3a7f66b2f315e7623a89cf297bbe` Project status: PR 6.4 completed, the drawings of a house
- run: https://github.com/sikkatu/SIKKATU/actions/runs/52621199961 (attempt 1, event push)
- written: 2026-12-29T22:14:36Z

| Job | Result | Minutes | Failed steps |
| --- | --- | --- | --- |
| test | failure | 24.6 | 8. cargo test --workspace |
| cad-lib (ubuntu-latest) | success | 7.6 |  |
| spike-suanpan | success | 1.4 |  |
| chain (ubuntu-latest, amd64) | success | 15.6 |  |
| spike-operit | success | 0.4 |  |
| advisories | success | 0.5 |  |
| deny | success | 0.3 |  |
| spike-dxf | success | 8.8 |  |
| spike-ifc | success | 0.9 |  |
| arm64 | failure | 11.9 | 5. the geometry, the checks, the brief, the generator, the frame, its loads, analysis and bars, the sheets, IFC, the makers' documents, the cooling loads |
| cad-lib (ubuntu-22.04-arm) | success | 9.2 |  |
| spike-geopdf | success | 4.9 |  |
| chain (ubuntu-22.04-arm, arm64) | success | 13.3 |  |

Logs: `logs/<job>.log`, the last 3000 lines of each finished job.

## Files

- [files/chain-report-amd64/chain.md](files/chain-report-amd64/chain.md)
- [files/chain-report-arm64/chain.md](files/chain-report-arm64/chain.md)
