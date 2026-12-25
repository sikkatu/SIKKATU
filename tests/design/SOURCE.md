# The bars of the samples

Who: written with sikkatu in PR 5.2
Date: 2026-12-24
Source: the houses `tests/fixtures/house-a` and `tests/fixtures/house-b` with the loads
`loads.build` gives them and the forces of their analysis (`tests/solve`); the rules of the norm
package `sp-ru` (`data/norms/sp-ru/sections.json`, `details.json`), our own (`data/rebar.json`) and
the bars sold in Thailand (`data/countries/th.json`)

## Files

- `<sample>.design.json`: `design.json` of `design.run`: the bars of every column and every line of
  beams, the nets of every floor and of the raft, the bars of the stairs and of the floor on the
  ground, the baskets of the pile caps, how the piles hold in the ground, the marks of the parts,
  how much of the strength is used and by what, and what every mistake on the site leaves.
  What each number is: `sikkatu-model/src/design.rs`. Written by `cargo xtask design-golden
  --update` and compared byte for byte by `cargo xtask design-golden`, on x86_64 and on ARM64.

## How they are checked

- The check `design` of `verify.all` (`sikkatu-verify/src/design.rs`, `slabs.rs`, `caps.rs`,
  `joints.rs`) reckons every column, beam, slab, flight, cap and pile by code of its own and lays
  the bars out in every joint; it finds nothing in these files and finds every way they are spoiled in `tests/fixtures/bad/*.design.patch.json` and
  in `xtask/tests/design_golden.rs`.
- The strength of sections is held against another program and a published manual
  (`tests/section`), the steel of single members against a separate calculation (`tests/member`).
- What a floor carries after a mistake was held, in seven houses, against a separate program in
  Python: for every line of a floor from edge to edge it looks by linear programming for the
  moments that are in balance with the most loads and that the bars take (the static theorem of
  plasticity). For the slab nearest to its limit in each house the two are 0 to 5 % apart, the one
  here always the lower; for the six slabs of every house that are nearest to theirs, 9 % below to
  2 % above.
- Every pile of `house-a` was moved as far from its place as the design lets it stand, each its
  own way, and the house analysed again: the bars chosen for the house on paper are enough
  (`xtask/tests/design_golden.rs`). Seventeen houses were tried so by ten ways of the piles: in
  those on single piles nothing was over its strength by the analysis; in those on groups a few
  grade beams were, by no more than 23 %, and hand that over to their neighbours.
- Eighteen houses get their bars in `cargo xtask chain`; `tests/solve/houses.tsv` has their steel,
  how much of it lies in the slabs and in the caps, their nets and baskets, how far from its place
  any pile may stand, the hours to tie it all and what the worst mistake leaves.
