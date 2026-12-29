# The frame, the loads and the points of house-a

Who: written with sikkatu in PR 4.2 (the frame), PR 4.3 (the loads) and PR 6.4 (the points)
Date: 2026-12-23, the points 2026-12-29
Source: the plan, the report and the local files of `house-a`; the rules of the plan of sikkatu for the frame, the sizes of `data/struct_rules.json`, the weights of `data/loads.json`, SP 20.13330.2016 (table 8.3, table 7.1), SP 24.13330.2021 (tables 7.2 and 7.3), typed a second time.

`struct.json` is worked out apart from the program (test `derive_house_a`):

- the outline is 9.6 x 7.2 m; two axes inside it along one direction and one along the
  other keep every gap within 6 m, no fewer do: 12 columns and 17 spans;
- the longest span is 3.6 m: beams 200 x 300, a twelfth of it; grade beams 250 x 400, a
  tenth of it, no less than 400; every field spans both ways, 120 mm is the least slab;
- the loads go by quarters of the fields and halves of the beams: the frame, the tiles on
  their screed and the ceiling under the slab, 1.5 kPa of people, the roof and those who
  mend it with its eaves, the walls with their doors and windows, the stair in place of the
  slab over its opening, the columns, the grade beams with the walls downstairs: 1339 kN in
  all, 162 kN under the heaviest column;
- a pile of 220 mm carries 81.8 kN with its tip at 7.5 m (by SP 24, in a leader hole) and
  57.3 kN at 6.0 m (by the report); one of 300 mm takes more concrete with its caps;
- the piles of the columns nearest to one borehole have one length, the one with the least
  length of all of them: 6.75 m at `bh-1` and `bh-3`, 5.25 m at `bh-2`, 29 piles.

`loads.json` (PR 4.3) is worked out apart from the program too (test
`house_a_weighs_what_was_worked_out_by_hand`, within 0.1 %):

- every part of the frame is a box along the axes; space is cut at the faces of all boxes
  and each piece counts once, so nothing is weighed twice where a beam runs into a column
  or under a slab: 30.93 m3 of concrete;
- a wall is a box from the grade beam to the storey above, less the boxes of the frame and
  the openings; the doors and windows weigh 50 kg by the square metre;
- floors and people go by the areas of the rooms, but for the opening of the stair; the
  stair by its two flights and its landing; the roof by its plane with the eaves; the soil
  by what the caps leave free over them, up to the ground beside the house;
- single loads by hand: the roof on the beams across its slope, by the lever with the
  eaves; the concrete of a beam under a slab, inside and at the edge, and of a grade beam.

`setout.csv` (PR 6.4) are the points the house is set out by, reckoned from `project.json` by a
program of its own in another language, which shares nothing with this one (test `setout_house_a`,
the very same to the millimetre). In the order of their kinds, and there by their numbers:

- a column stands where its two axes meet, at the height of its foot;
- the corners of the plot are as the boundary has them, from the first on, without a height;
- two axes meet where each of them reaches the other: 4 by 3 here, 12 places, at the level of the
  ground floor;
- a pile is where the frame has put it, at the height of its head; it has no mark before there are
  bars;
- an outside wall has two ends on its own line, at the level of its storey, and says between which
  axes and along which one it goes.
