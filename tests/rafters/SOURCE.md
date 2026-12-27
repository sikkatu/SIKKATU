# The rafters of a sample

Who: written with sikkatu in PR 5.7
Date: 2026-12-25
Source: the roof of `tests/fixtures/house-a` (a shed over 9.6 x 7.2 m on concrete beams, no snow); the
numbers of `data/rafters.json` (SP 64.13330.2017 with its amendment 1, SP 16.13330.2017, SP
20.13330.2016) and the snow and the men of the norm package `sp-ru`

## Files

- `house-a.steel.json`, `house-a.timber.json`: `roof.json` of `roof.run` for that roof of steel and
  of timber: every member with its section, length, forces and place and the cuts at its ends, every
  kind of joint with the forces there and what holds it, with the place of each nail, bolt and
  plate, what comes down to the concrete and what has to stand in it. What each number is:
  `sikkatu-model/src/rafters.rs`. Written by `cargo xtask rafters-golden --update` and compared byte
  for byte by the test `rafters_golden` of `xtask`.

## How they are checked

- The check `rafters` of `verify.all` (`sikkatu-verify/src/rafters.rs`) reckons a frame anew by code
  of its own, without the scheme of bars it was chosen by: the sum of what comes down, every member
  as a beam over the supports the drawing shows, by the theorem of three moments, and the straps
  against the wind. Then it builds the frame and its joints as bodies in space
  (`sikkatu-verify/src/carpentry.rs`): no two may be at one place, none inside the concrete, and every
  bolt, nail and stud has to go through what it holds, no nearer to an edge than the code allows. It
  finds nothing in these files and finds every way they are spoiled in
  `tests/fixtures/bad/*.rafters.patch.json`.
- `sikkatu-solve/tests/rafters.rs` holds a rafter of a shed against a beam reckoned by hand, the
  thrust of a gable against `q L^2 / 8 f`, what a gust does to a batten against the tables of the
  code, the straps of a gable against the wind on its wall, a pyramid against its own symmetry, and
  works out 96 roofs over houses of every size, slope and snow with their columns anywhere: the
  weight comes down whole, every member lies in its slope, none is asked for more than it can carry,
  and the check finds nothing in them.
- The scheme of bars is solved by the code that solves the house; that one is held against other
  programs (`tests/solve/SOURCE.md`).
- Sixteen of the twenty-one houses of `cargo xtask chain` have slopes and get their rafters there, on
  x86_64 and on ARM64; `tests/solve/houses.tsv` has the weight of their frames, how much of its
  strength the member or the joint most used needs, and the hash of the sheets that show them.
