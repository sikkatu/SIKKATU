# Acceptance commands

Who: PR 1.4 (sikkatu); the coder runs the `tablet` rows on the tablet
Date: 2026-12-12
Source: the acceptance of each PR row of the plan, by PR number; one row per command.

`acceptance.tsv` has the columns `pr`, `where`, `command`, `expected`. `where` is `ci`
(run by CI: `cargo test --workspace` and the steps of `.github/workflows/ci.yml`),
`tablet` (run by `cargo xtask tablet-report --pr N.M` on the tablet, which writes
`tablet-report-N.M.md`), `manual` (a person checks and writes the answer) or `key`
(needs a model key, never in CI). Every PR adds its rows when it starts.
