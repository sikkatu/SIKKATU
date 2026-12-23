# The frame of house-a

Who: written with sikkatu in PR 4.2; no engineer has signed it yet
Date: 2026-12-23
Source: the plan, the report and the local files of `house-a`; the rules of the plan of sikkatu for the frame, the sizes of `data/struct_rules.json`, SP 20.13330.2016 (table 8.3, table 7.1), SP 24.13330.2021 (tables 7.2 and 7.3), typed a second time.

`struct.json` is worked out apart from the program (test `derive_house_a`):

- the outline is 9.6 x 7.2 m; two axes inside it along one direction and one along the
  other keep every gap within 6 m, no fewer do: 12 columns and 17 spans;
- the longest span is 3.6 m: beams 200 x 300, a twelfth of it; grade beams 250 x 400, a
  tenth of it, no less than 400; every field spans both ways, 120 mm is the least slab;
- the loads go by quarters of the fields and halves of the beams: the frame, 1.5 kPa of
  floor and 1.5 kPa of people, 0.8 and 0.7 kPa on the roof with its eaves, the walls
  without their openings, the columns, the grade beams with the walls downstairs: 1306 kN
  in all, 156 kN under the heaviest column;
- a pile of 220 mm carries 82.1 kN with its tip at 7.5 m (by SP 24, in a leader hole) and
  57.3 kN at 6.0 m (by the report); one of 300 mm takes more concrete with its caps;
- the piles of the columns nearest to one borehole have one length, the one with the least
  length of all of them: 6.75 m at `bh-1` and `bh-3`, 5.25 m at `bh-2`, 29 piles.
