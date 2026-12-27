# The bars of the samples

Who: written with sikkatu in PR 5.2 and PR 5.3
Date: 2026-12-25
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
- `<sample>.rebar.json`: `rebar.json` of the same run: every bar of the house. `positions` are the
  bars that are alike: how thick, how long to cut, how to bend; `sets` are where they lie, each bar
  with a number of its own in its part; `cuts` are the bars of the shops and the pieces each is cut
  into; `summary` is what to buy, what is left over and how many laps there are. What each number
  is: `sikkatu-model/src/rebar.rs`. Written and compared by the same commands.

## How they are checked

- The check `design` of `verify.all` (`sikkatu-verify/src/design.rs`, `slabs.rs`, `caps.rs`)
  reckons every column, beam, slab, flight, cap and pile by code of its own; it finds nothing in
  these files and finds every way they are spoiled in `tests/fixtures/bad/*.design.patch.json` and
  in `xtask/tests/design_golden.rs`.
- The check `bars` (`sikkatu-verify/src/bars.rs`, `cages.rs`, `concrete.rs`) builds the cages of
  the whole house bar by bar from `rebar.json` alone and shares no code with what laid them. It
  looks at the concrete over every bar, at how it is bent, whether it goes through another one or
  too near beside it, how far it goes into its supports and into the foundation, at the laps, at
  the corners and the steps of the stirrups, and cuts the beams, columns and slabs where the
  analysis has its forces: each bar in a section counts for as much as the concrete on both sides
  of it holds. It adds up the lists and the plan to cut. It finds nothing in these files and finds
  every way they are spoiled in `tests/fixtures/bad/*.rebar.patch.json` and in
  `xtask/tests/design_golden.rs`.
- The lengths of bars, laps, bends and steps are held against a separate calculation
  (`tests/detailing`).
- Besides eighteen of the houses of `cargo xtask chain` with Thai steel the bars were laid in the same
  houses with steel A500 in bars of 11.7 m and in forty-four harder ones: the same plans with walls
  of brick and of blocks and with 2 to 4 kPa of snow. The check `bars` finds nothing in any of the
  eighty. In two more the columns 300 mm wide have no room for the bars they need: the bars are
  refused with the numbers of these columns, and `design.iterate` finds sizes with which nothing is
  found in them either.
- Fifteen of these houses were given six walls each, all with bricks or stone that stand on the
  foundation, from panels of 100 mm with 30 mm of foam to 380 mm of solid brick. In twenty-five of
  the ninety plans the rooms do not keep to their limits any more, and `walls.set` says to make the
  plan anew. Of the other sixty-five sixty-one hold on pile caps as they are derived and
  thirty-seven on a raft; `design.iterate` finds sizes for two and for twenty-seven more, on a raft
  mostly by moving its edge out. Three are refused, all with the heaviest wall, 944 kg/m2: `house-b`
  on both and `c02` on pile caps. The check `bars` finds nothing in any of those that hold.
- The same houses were tried with sizes a person might fix, the same for all the parts of a kind and
  at random for one to three parts, with both steels, more than two thousand times: the check found
  nothing where the bars had room. Thirty-four of the sizes that were the hardest on the way are in
  `tests/solve/sizes.tsv`.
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
