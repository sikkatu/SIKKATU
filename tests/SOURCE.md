# Acceptance commands and the catalog of operations

Who: PR 1.4 (`acceptance.tsv`) and PR 2.2 (`ops_catalog.tsv`) of sikkatu; the coder runs the `tablet` rows on the tablet
Date: 2026-12-14
Source: the acceptance of each PR row of the plan, by PR number; the catalog of operations of the plan, columns without descriptions.

## acceptance.tsv

`acceptance.tsv` has the columns `pr`, `where`, `command`, `expected`. `where` is `ci`
(run by CI: `cargo test --workspace` and the steps of `.github/workflows/ci.yml`),
`tablet` (run by `cargo xtask tablet-report --pr N.M` on the tablet, which writes
`tablet-report-N.M.md`), `manual` (a person checks and writes the answer) or `key`
(needs a model key, never in CI). Every PR adds its rows when it starts.

## ops_catalog.tsv

One row per operation of the catalog, every phase, in the order of the catalog, with the
columns `op`, `effect`, `llm`, `agent`, `phase`:

- `effect`: `read`, `additive`, `destructive`, `irreversible`, or `additive/destructive`
  for an operation whose effect depends on the model (additive when the part it writes
  is empty);
- `llm`: `none`, `optional` or `required`;
- `agent`: `yes` when the agent may call the operation;
- `phase`: the first phase the operation belongs to (`export.all` grows over phases 2,
  5, 6 and 7 and is listed with 2).

The test `registry_matches_catalog` of `sikkatu-ops` holds the registry against it: every
operation of the registry has its row with the same values, and every row whose phase is
not later than `PHASE` is in the registry. The file changes only together with the
catalog of the plan, by the PR that changes the catalog.
