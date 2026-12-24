# The bars of the samples

Who: written with sikkatu in PR 5.2; no engineer has signed the numbers yet
Date: 2026-12-24
Source: the houses `tests/fixtures/house-a` and `tests/fixtures/house-b` with the loads
`loads.build` gives them and the forces of their analysis (`tests/solve`); the rules of the norm
package `sp-ru` (`data/norms/sp-ru/sections.json`, `details.json`), our own (`data/rebar.json`) and
the bars sold in Thailand (`data/countries/th.json`)

## Files

- `<sample>.design.json`: `design.json` of `design.run`: the bars of every column and every line of
  beams, how much of the strength is used and by what, and what every mistake on the site leaves.
  What each number is: `sikkatu-model/src/design.rs`. Written by `cargo xtask design-golden
  --update` and compared byte for byte by `cargo xtask design-golden`, on x86_64 and on ARM64.

## How they are checked

- The check `design` of `verify.all` (`sikkatu-verify/src/design.rs`, `joints.rs`) reckons every
  column and beam by code of its own and lays the bars out in every joint; it finds nothing in
  these files and finds every way they are spoiled in `tests/fixtures/bad/*.design.patch.json` and
  in `xtask/tests/design_golden.rs`.
- The strength of sections is held against another program and a published manual
  (`tests/section`), the steel of single members against a separate calculation (`tests/member`).
- Twelve houses get their bars in `cargo xtask chain`; `tests/solve/houses.tsv` has their steel, the
  hours to tie it and what the worst mistake leaves.
