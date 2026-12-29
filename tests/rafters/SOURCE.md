# The rafters of a sample

Who: written with sikkatu in PR 5.7
Date: 2026-12-29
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
- `b32-snow.project.json`, `b33.project.json`: two houses shaped like a U with terraces on the roofs
  of their wings, with their frame: the brief b32 in the fourth snow region and b33 in Thailand, the
  first variant of each (`tests/plans/`), as `struct.derive` leaves them. The tests of the sheets,
  the loads and the checks of terraces take them, and `tests/fixtures/bad/*.terrace.patch.json`
  spoil the second. `b32-snow.json` is the frame of the roof over the bar of the first. Written and
  compared as the files above.

## How they are checked

- The check `rafters` of `verify.all` (`sikkatu-verify/src/rafters.rs`) reckons a frame anew by
  code of its own, without the scheme of bars it was chosen by: the sum of what comes down, every
  member as a beam over the supports the drawing shows, by the theorem of three moments, and the
  straps against the wind. Then it builds the frame and its joints as bodies in space
  (`sikkatu-verify/src/carpentry.rs`): no two may be at one place, none inside the concrete, and
  every bolt, nail and stud has to go through what it holds, no nearer to an edge than the code
  allows. It finds nothing in these files and finds every way they are spoiled in
  `tests/fixtures/bad/*.rafters.patch.json`.
- `sikkatu-solve/tests/rafters.rs` holds a rafter of a shed against a beam reckoned by hand, the
  thrust of a gable against `q L^2 / 8 f`, what a gust does to a batten against the tables of the
  code, the straps of a gable against the wind on its wall, a pyramid against its own symmetry, the
  leg of a valley against the triangle that lies on it, the post by its top against what simple
  beams leave there, the hanger of a short rafter against its lever and its screws, a large hip
  roof in the wind, of which its four corners take less than a fifth, and works out 96 roofs over
  houses of every size and slope, under snow or in the heat and the wind of Thailand, with their
  columns anywhere, and 64 more over houses shaped like an L: the weight comes down whole, every
  member lies in its slope, none is asked for more than it can carry, all members with a mark are
  cut alike, and the check finds nothing in them. Nine more are houses that had something wrong
  with them once. At the ends of a gable and of a shed in a strong wind it holds the angles with
  long nails against the numbers of their maker.
- A thousand houses shaped like an L: `cargo test --release -p sikkatu-solve --test rafters --
  --ignored`, half an hour. The check has to find nothing in those that get a frame; the others are
  told that timber or its joints are too weak there.
- `sikkatu-ops/tests/wings.rs` puts roofs of the generator itself over two wings of any
  proportions, with a gentler band along the eaves too, and calls `roof.run` for them; all the
  sheets of five more are read there the way a CAD reads them (`sikkatu-docs/src/legible.rs`).
- The scheme of bars is solved by the code that solves the house; that one is held against other
  programs (`tests/solve/SOURCE.md`).
- Twenty-two of the twenty-six houses of `cargo xtask chain` have slopes, `b08` and `b08-solar`
  over two wings, and get their rafters there, on x86_64 and on ARM64; `tests/solve/houses.tsv` has
  the weight of their frames, how much of its strength the member or the joint most used needs, and
  the hash of the sheets that show them.
