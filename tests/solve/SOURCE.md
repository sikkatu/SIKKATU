# The analysis of the samples

Who: written with sikkatu in PR 4.4; no engineer has signed the numbers yet
Date: 2026-12-23
Source: the houses `tests/fixtures/house-a` and `tests/fixtures/house-b` with the loads `loads.build` gives them; the stiffness, the combinations and the limits of sags of the norm package `sp-ru` (`data/norms/sp-ru/analysis.json`, `loads.json`).

## Files

- `<sample>.results.json`: what the program gives, `results.json` of `solve.run`, written by
  `cargo xtask solve-golden --update` and compared byte for byte by `cargo xtask solve-golden`
  on x86_64 and on ARM64. It holds the hash of `forces.json`, so the forces in every section are
  compared as well.
- `<sample>.expected.json`: the same numbers from a separate calculation. The test
  `the_samples_agree_with_a_separate_calculation` of `sikkatu-solve` holds the first to the
  second: within 1 % of the largest number of a kind, the twist of beams within 5 %.

`house-a` stands on separate pile caps with grade beams, `house-b` on a raft.

## How the expected numbers were worked out

By a program of its own, in Python with numpy and scipy, which shares no code with sikkatu. It
reads the project file, lays the house out by the same rules (slabs and beams at the level of
their tops, grade beams at their axis, rectangles of up to 300 mm by lines through beams,
columns, piles and edges, a pile as a spring tied rigidly to the foot of its column or to the
raft), makes the matrices of its bars and plates by numerical integration and solves them with
SuperLU. The plate is the rectangle of twelve powers, the bar that of Euler and Bernoulli, as in
sikkatu, so the two may differ only by an error in one of them. They differ in how a corner of a
slab is kept from spinning about the vertical: a small stiffness nobody but the twist of the
beams feels.

Whether these bars and plates are right for such a house was asked of others: a scheme of a
two-storey house of 6800 unknowns gave the same settlements in OpenSees (shells of another kind)
within 0.1 % and the same moments of beams within 1 %; suanPan gave the settlements within 0.6 %,
the piles within 0.05 % and the beams within 3 % (`spikes/suanpan/RESULT.md`, item 9).

What each number is: `sikkatu-model/src/results.rs`.
