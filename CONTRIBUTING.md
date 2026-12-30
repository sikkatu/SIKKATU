# Contributing to SIKKATU

SIKKATU is built row by row of a private plan: each row is a pull request numbered `N.M`
(`PR 3.1`), grouped in phases 0 to 8. The plan itself stays private. Refer to it only by
row number; never copy its text, or a retelling of it, into the repository, commits,
branches, pull requests or issues.

## How a change reaches `main`

1. A contributor makes the change on top of the current `main` and hands it over as a patch
   (`git format-patch --binary`). The maintainer applies it with `git am`, pushes, and runs
   the tablet rows, if it has any.
2. One row of the plan is these commits, in this order:
   - `PR N.M: <what it does>`: code, tests, its rows of `tests/acceptance.tsv`, its
     reference sets, CI steps;
   - `Project status: PR N.M in progress`: the status pages (below);
   - after CI is green and the tablet rows pass, `Project status: PR N.M completed`, handed
     over as a separate patch.
3. A commit written with an AI assistant is authored by sikkatu <sikkatu@users.noreply.github.com> as the only author.

## Rules the tests enforce

- **English only** (`cargo test -p xtask english_only`): no Cyrillic in `.rs`, `.sh`,
  `.py`, `.toml`, `.yml`, `.yaml` or `.md` files outside `data/` (the test lists the few
  exceptions). Text for the user in Russian lives in `data/` (`data/messages_ru.json`); a
  test that needs Cyrillic writes it as `\u{...}` escapes.
- **Licence** (`license_headers`): the first line of every `.rs`, `.sh` and `.py` file (the
  second after a `#!` line) is `SPDX-License-Identifier: AGPL-3.0-or-later`; every
  `Cargo.toml` has `license.workspace = true`. A new dependency needs a licence from the
  allow-list of `deny.toml`; third-party code is recorded in `THIRD_PARTY_NOTICES.md`.
- **Crates** (`layering`, `workspace_members_are_the_eighteen_crates_and_xtask`): eighteen
  `sikkatu-*` crates and `xtask`; which crate may depend on which is in
  `xtask/src/layering.rs`. `sikkatu-llm` is the only crate that sends anything to the
  network; `sikkatu-api` listens on this device alone (`http_loopback_only`).
- **Numbers that are the same on every machine**: `clippy.toml` forbids the platform
  floating-point functions (`sin`, `powi`, `hypot`, ...): use `libm` or integers. Files
  Sikkatu writes are canonical (fields in a fixed order, numbers in their shortest form).
- **Operations**: one registry in `sikkatu-ops` (`src/ops.rs`, `all()`); every operation has
  its Russian description in `data/messages_ru.json` (object `ops`) and its row in
  `tests/ops_catalog.tsv` (`registry_matches_catalog`). Every interface reaches the project
  only through `dispatch`.
  All the descriptions together with those of the arguments stay under 60,000 letters in every
  language (`operit_model_reads_the_package_whole`): Operit cuts what it gives a model at
  64,000. So a description says what the operation is for and what to do after it, and what an
  argument says is not said there again.

## Checks before handing a patch over

The job `test` of CI (`.github/workflows/ci.yml`; no Python in CI), in its order:

```
cargo build --workspace --locked
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
SIKKATU_FAILPOINT=after-log-append cargo test -p sikkatu-ops --locked crash_recovery
SIKKATU_FAILPOINT=during-log-append cargo test -p sikkatu-ops --locked torn_tail
SIKKATU_FAILPOINT=during-out-swap cargo test -p sikkatu-ops --locked export_swap_crash
cargo xtask schema --check
cargo xtask refs-check
cargo xtask verify-golden
cargo xtask ifc-golden
cargo xtask brief-golden
cargo xtask plan-golden
cargo xtask chat-golden
cargo xtask sketch-golden
cargo xtask geology-golden
cargo xtask struct-golden
cargo xtask loads-golden
cargo xtask solve-golden
cargo xtask section-check
cargo xtask design-golden
cargo xtask trace-golden
cargo xtask pile-check
cargo xtask vendor-check
cargo xtask mep-check
cargo xtask refs-check --pr N.M
```

`cargo test` compares the recorded frames of a roof too (`tests/rafters`); after a change of the
choice of rafters `cargo xtask rafters-golden --update` writes them. So it does with the drawings
of the samples (`tests/drawing`): after a change of a sheet `cargo xtask export-check --update`
writes what they have, and `chain --update` the hash of the drawings of every house. Look at the
sheets themselves before that: a hash says that one has changed, not that it can be read.
It damages the samples as well (`tests/mutants`) and asks whether the checks notice it. After a
change of a check, of the loads or of the bars `cargo xtask verify-mutants --update` writes how
much of it they do; a number that goes down has to be explained in the PR. A mistake a check once
missed gets a file of its own there.

The other jobs: `cargo deny check licenses sources`; `cargo deny check advisories` for the
workspace and for every spike (known vulnerabilities; one of the workspace fails the run,
one of a spike is a warning in `SUMMARY.md`; run once a week without a push as well); each
spike under `spikes/` with its own `cargo test --release --locked`; `chain`, twenty-six houses from
the words of the client to the forces in their piles, the bars of their columns and beams and the
rafters of their roofs, with their journals repeated from the first line, on x86_64 and arm64 (`cargo run --release --locked -p xtask -- chain`: after
a change of a plan, a frame, loads, the analysis, the choice of bars or of rafters `--update` writes
their numbers, `tests/solve/houses.tsv`, for the reviewer to read); and `cad-lib`, the core of
SikkatuCAD on x86_64 and arm64 (`cargo clippy -p sikkatu-verify --features cad-lib --all-targets --locked -- -D
warnings`, `cargo test -p sikkatu-verify --features cad-lib --locked cad_`, and the house it draws for the screen:
`cargo test -p sikkatu-ops -p sikkatu-api --features sikkatu-ops/cad-lib --locked --test solid --test cad`).

Apply the patch to a fresh clone of `main` with `git am` and run them there: that is what
the maintainer will do.

## Acceptance and reference sets

- `tests/acceptance.tsv` (`pr`, `where`, `command`, `expected`): a row adds its commands
  when it starts. `ci` rows run in CI, those that ask for the same result on ARM64
  in its job `arm64`; `tablet` rows, for what runs only there (Operit, the memory of the
  device), run on the tablet with `cargo xtask tablet-report --pr N.M`, which writes
  `tablet-report-N.M.md` (not committed); `manual` and `key` rows are checked by a person.
- `tests/refs.tsv` lists the sets of test files and the row that brings each one. A set
  of kind `ref` needs a `SOURCE.md` with `Who:`, `Date:` and `Source:` next to its files or
  above them. `cargo xtask refs-check --pr N.M` checks the sets up to that row.

## Status pages

`docs/PROJECT_STATUS.md`, `docs/PROJECT_STATUS.ru.md` and `docs/PROJECT_STATUS.zh-CN.md`
change together, in the status commits only. A completed row counts 1 and a row in
progress 0.25. There are 87 rows, by phase 6, 4, 6, 19, 9, 8, 11, 10 and 14. A phase shows a
whole percent; the overall figure shows one decimal. Each figure is worked out again from
the whole table, never by adding to the last figure.

## Two rows at once

Two contributors may work on two rows at the same time when the rows touch different
crates. Some files change with every row: `Cargo.lock`, `tests/acceptance.tsv`, the status
pages and often `.github/workflows/ci.yml`. So:

1. Before handing a patch over, fetch `main` again. If it moved, rebase on it
   (`git rebase origin/main`), resolve the conflicts yourself, rebuild the status commit
   from the table as it now is, and run the checks again. The maintainer only runs
   `git am`; a patch that does not apply goes back to its author.
2. The maintainer applies one patch at a time and waits for green CI before the next.
3. Keep to the crate of your row. A change another row needs (a shared type, a rule of
   the layering) goes into its own small patch first.

## Results of CI without a GitHub login

The last job of every run writes the results and the ends of the logs to the branch
`ci-evidence`:

```
git fetch https://github.com/sikkatu/SIKKATU ci-evidence
git show FETCH_HEAD:INDEX.md
```

A clone made with `--single-branch` does not update `origin/ci-evidence`: read `FETCH_HEAD`.

## The tablet

The target is Linux arm64 inside Operit (PRoot) on an Android tablet. Projects live in the
Linux home directory there: the shared storage of Android has no file locks. A build that
pulls in large crates can take minutes and gigabytes of memory there; say so in the row.
