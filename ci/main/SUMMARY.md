# ci on main: failure

- commit: `16712851d165a88ca0123f75f370a741567fcb5e` CI: twelve houses from the words of the client to the forces in their…
- run: https://github.com/sikkatu/SIKKATU/actions/runs/51561582767 (attempt 1, event push)
- written: 2026-12-24T10:24:16Z

| Job | Result | Minutes | Failed steps |
| --- | --- | --- | --- |
| test | success | 20.2 |  |
| cad-lib (ubuntu-22.04-arm) | success | 5 |  |
| advisories (spikes/ifc) | success | 0.6 |  |
| deny | success | 0.6 |  |
| advisories (spikes/dxf) | success | 0.7 |  |
| spike-geopdf | success | 4.7 |  |
| spike-operit | success | 0.5 |  |
| spike-dxf | success | 8.2 |  |
| chain (ubuntu-latest, amd64) | success | 7.6 |  |
| arm64 | success | 11.5 |  |
| spike-suanpan | success | 1.1 |  |
| advisories (.) | failure | 0.3 | 2. Build EmbarkStudios/cargo-deny-action@bb119f768ea239e765aeaef5769558d4f21213aa |
| advisories (spikes/suanpan) | success | 0.6 |  |
| cad-lib (ubuntu-latest) | success | 4.6 |  |
| chain (ubuntu-22.04-arm, arm64) | success | 7.7 |  |
| advisories (spikes/geopdf) | success | 0.6 |  |
| advisories (spikes/operit-probe) | success | 0.6 |  |
| advisories (spikes/geom) | success | 0.7 |  |
| spike-ifc | success | 0.7 |  |

Logs: `logs/<job>.log`, the last 3000 lines of each finished job.

## Warnings

- advisories (.): Docker build failed with exit code 1, back off 2.098 seconds before retry.
- advisories (.): Docker build failed with exit code 1, back off 5.501 seconds before retry.

## Files

- [files/chain-report-amd64/chain.md](files/chain-report-amd64/chain.md)
- [files/chain-report-arm64/chain.md](files/chain-report-arm64/chain.md)
