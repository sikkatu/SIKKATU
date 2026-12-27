# Sizes a person has fixed, on whole houses

Who: written with sikkatu in PR 5.3
Date: 2026-12-26
Source: the houses `tests/fixtures/house-a` and `tests/fixtures/house-b`, and a plan of the brief
`b03` that has no frame yet; the least sizes are those of SP 63.13330.2018, 10.2 and 10.4, of SP
430.1325800.2018, 5.1.8 (a column at least 300 mm wide) and our own (`data/struct_rules.json`);
the concretes are those sold in Thailand (`data/countries/th.json`) and the two of
`tests/fixtures/house-a/inputs/local/th-materials.json`

## Files

Every file has what it is about (`what`) and one or two houses (`cases`): the calls that are made
one after another (`steps`), each with what it answers or how it is refused, and what the frame is
in the end. A step with `keep` remembers the frame, one with `same` or `differs` holds the next
one to it.

- `fx01.json`: a floor of 140 mm named by one of its slabs; until `struct.derive` the frame is out
  of date.
- `fx02.json`: what is given back leaves the former frame, byte for byte.
- `fx03.json`: all the columns 300 mm by 500 mm, on the whole way to the bars and into the file of
  the building.
- `fx04.json`: a beam too deep for the window under it, and a beam on another one that a person has
  fixed less deep.
- `fx05.json`: stronger concrete for the whole frame, the piles as they were.
- `fx06.json`: the plan changes: what was fixed stays, except of the column that is gone.
- `fx07.json`: 187 mm become 190; a column of 250 mm and a concrete nobody sells are refused, with
  what there may be.
- `fx08.json`: the size of one column beside that of all of them; a new column gets that of all.

## How the numbers were worked out

By hand, from the plans and the rules.

- A cubic metre of reinforced concrete weighs 24.525 kN, so a metre of a column of 300 mm by 500 mm
  weighs 0.3 x 0.5 x 24.525 = 3.679 kN. Where a slab lies round a column the slab is counted, and
  the column is not: a quarter of its section at a corner of the house, a half at a side, all of
  it inside. In `house-a`, 6.7 m of columns with one slab of 120 mm: 3.679 x (1 - 0.12 x 0.25 /
  6.7) = 3.662 for `col-1` at a corner, with a half 3.646 for `col-10`, with all of it 3.613 for
  `col-6`; in `house-b`, 6.3 m with one slab of 140 mm, 3.658 for `col-1`.
- A window of `house-b` that goes up to 2600 mm over the floor, with the top of the next one at
  3100 mm, leaves 3100 - 2600 = 500 mm for the beam over it.
- A cap goes at least 75 mm beyond the faces of its column on every side (`cap.ledge_mm` of
  `data/struct_rules.json`).
- `fc' 280 ksc` is 27.5 MPa by a cylinder. ACI lets 9 % of the samples be weaker than that, SP and
  EN 206 let 5 %: what is left is C25/30 of EN 206, so B30 (`data/countries/th.json`).

`sikkatu-ops/tests/design_set.rs` makes the calls and holds the frames to these files. How the
cycle of design finds which fixed size is too small and how much is enough has a test of its own,
`sikkatu-design/tests/iterate_loop.rs`, on cases worked out by hand in it; on whole houses it is
in `sikkatu-ops/tests/iterate.rs`. Thirty-four houses with sizes that are hard on their bars go the
whole way in `cargo xtask chain` (`tests/solve/sizes.tsv`).
