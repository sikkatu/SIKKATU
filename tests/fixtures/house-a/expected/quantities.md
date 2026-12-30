# What house-a is made of, counted by hand

Who: written with sikkatu in PR 5.5
Date: 2026-12-29
Source: `project.json` of `house-a`; for the bars the choice in `tests/design/house-a.rebar.json`. The numbers are worked out from the sizes below on paper, and once more by a program that shares nothing with sikkatu: it cuts the plan along the edges of the parts, the height into slices, and round the stair counts cells of 5 mm in slices of 1 mm. Both give the same.

The test `quantities_house_a` reads the table at the end and holds the schedules against it, within 0.1 %.

## The house

- Axes at 3.0, 6.0, 9.6 and 12.6 m along X, at 4.0, 7.6 and 11.2 m along Y; the storeys at 0 and 3.1 m, each 3.1 m high.
- 12 columns 0.30 x 0.30 from -0.50 to 6.20; 17 spans of beams 0.20 x 0.30 at each of the two decks, and of grade beams 0.25 x 0.40 with their tops at -0.10.
- 8 caps 1.15 x 0.45, 3 caps 1.15 x 1.06 and one 1.15 x 1.15, 0.60 thick, their tops at -0.50; 29 piles 0.22 x 0.22 whose heads stand 0.05 in them.
- A floor of 0.12 over the lower storey and one of 0.12 on the ground; the stair in an opening of 1.90 x 2.90.
- Between the faces of the columns a line along X is 2.7 + 3.3 + 2.7 = 8.7 m, one along Y 3.3 + 3.3 = 6.6 m; three and four of them are 52.5 m. On the outline lie 2 x 8.7 + 2 x 6.6 = 30.6 m of them, inside it 21.9 m.

## The concrete, each place of it once

What is poured first keeps the place where two parts meet; in one pour the column keeps it before the beam, the beam before the slab.

1. Caps: 8 x 1.15 x 0.45 x 0.60 + 3 x 1.15 x 1.06 x 0.60 + 1.15 x 1.15 x 0.60 = 5.4717, less 29 heads of piles of 0.22 x 0.22 x 0.05: 5.4015 m3.
2. Grade beams: 52.5 x 0.25 x 0.40 = 5.25; the feet of the columns beside them 12 x 0.09 x 0.40 = 0.432: 5.682 m3.
3. The floor on the ground covers the rooms to the axes, 9.6 x 7.2 = 69.12 m2, less the columns in it, 4 x 0.0225 + 6 x 0.045 + 2 x 0.09 = 0.54. Its upper 0.10 lies between the walls that stand on the grade beams: 30.6 x 0.10 + 15.9 x 0.10 = 4.65 m2 less, 63.93 x 0.10. Its lower 0.02 lies between the grade beams: 30.6 x 0.125 + 21.9 x 0.25 = 9.30 m2 less, 59.28 x 0.02. Together 7.5786 m3.
4. Columns of the lower storey, from the grade beams to the underside of the beams: 12 x 0.09 x 2.90 = 3.132 m3.
5. The floor over it: beams 52.5 x 0.20 x 0.30 = 3.15; the columns between them 12 x 0.09 x 0.30 = 0.324; the slab between the beams 9.0 x 6.8 = 61.2 m2, less 24 corners of columns of 0.05 x 0.05 and the opening of 5.51 m2, is 55.63 x 0.12 = 6.6756; the stair is 1.428. Together 11.5776 m3.
6. Columns of the upper storey: 12 x 0.09 x 2.80 = 3.024 m3.
7. The beams under the roof with the columns between them: 3.15 + 0.324 = 3.474 m3.

The stair, 17 risers of 3.1 / 17 = 0.18235 with treads of 0.25, 0.90 wide, 0.20 thick upright, slope 0.72941. Along the first flight (9 risers) the tops of the steps and the piece under the landing are 36 x 0.18235 x 0.25 + 0.25 x 1.44118 = 2.00147 m2 in a side view, the space under it 0.36471 x (2.25^2 - 0.2742^2) - 0.2 x 1.9758 = 1.42374: 0.57773 x 0.90 = 0.51996 m3. The landing 1.90 x 1.00 x 0.20 = 0.38 (0.10 of it in the wall). The second flight (8 risers) goes on under the slab until its underside meets that of the slab, at 2.10968: 28 x 0.18235 x 0.25 + 0.35968 x 1.33882 = 1.75801, less 0.36471 x 2.10968^2 - 0.2 x 2.10968 = 1.20128: 0.55674 x 0.90 = 0.50107 m3. The strip of 0.25 x 0.90 x 0.12 at its top 0.027. Together 1.428 m3.

## The shuttering: every face of the concrete with nothing behind it on the day it is poured

1. Caps: 0.60 x (8 x 3.20 + 3 x 4.42 + 4.60) = 26.076 m2.
2. Grade beams, both sides: 52.5 x 0.80 = 42.0; the feet of the columns 12 x 1.20 x 0.40 less 34 ends of beams of 0.10: 2.36. Together 44.36 m2.
3. The floor on the ground: only where a column will stand through it, 4.2 m x 0.10 = 0.42 m2.
4. Columns of the lower storey: 12 x 1.20 x 2.90 less the 0.42 that lies at the floor: 41.34 m2.
5. The floor over it. Beams: underneath 52.5 x 0.20 = 10.5; beside 52.5 x 0.60 less 0.12 where the slab meets them, over 30.6 + 2 x 21.9 - 1.9 = 72.5 m: 22.8. Columns: 12 x 1.20 x 0.30 less 34 ends of beams of 0.06 and 2.4 m of slab: 1.992. Slab: underneath 55.63 less 0.10968 x 0.90 where the stair joins it: 55.531; its edges round the opening 7.7 x 0.12 less the stair: 0.786. The stair: underneath 6.226, beside 5.890. Together 103.725 m2.
6. Columns of the upper storey: 12 x 1.20 x 2.80 = 40.32 m2.
7. The beams under the roof: 10.5 + 31.5, the columns between them 12 x 0.36 - 34 x 0.06 = 2.28: 44.28 m2.

On the ground lie, and need none: the caps 9.1195 less 29 x 0.0484, 7.716 m2; the grade beams 10.207 m2 beside the caps; the floor 59.28 m2.

## Bars

The lengths of all positions, each times how many there are of it, times the area of the bar and 7850 kg/m3: 2080.22 m of 10 mm x 0.61654; 1071.30 m of 12 mm x 0.88781; 1881.19 m of 9 mm x 0.49940.

## The rest

- A storey within the outer faces of its walls: 9.8 x 7.4 = 72.52 m2; within the inner ones 9.4 x 7.0 = 65.80 m2; its rooms 19.95 + 24.50 + 2 x 9.8325 = 64.115 and 24.50 + 4 x 9.8325 = 63.83 m2.
- Walls of 200 mm between the columns, from the grade beams or the floor to the beams: 30.6 x (2.9 + 2.8) = 174.42 m2, less 12 windows of 1.44, 2 of 0.36 and a door of 1.89: 154.53 m2. Walls of 100 mm: 15.9 x 2.9 + 18.6 x 2.8 = 98.19 m2, less 5 doors of 1.89 and 2 of 1.68: 85.38 m2.
- 22 doors and windows, 6 x 1.89 + 2 x 1.68 + 12 x 1.44 + 2 x 0.36 = 32.70 m2.
- 29 piles: (14 x 5.25 + 15 x 6.75) x 0.0484 = 8.458 m3.
- The roof along its slope: 10.8 m by the root of 8.4^2 + 0.734^2: 91.07 m2.

## The table

| Key | Value |
| --- | --- |
| concrete_m3 | 39.8697 |
| pour_1_m3 | 5.4015 |
| pour_2_m3 | 5.682 |
| pour_3_m3 | 7.5786 |
| pour_4_m3 | 3.132 |
| pour_5_m3 | 11.5776 |
| pour_6_m3 | 3.024 |
| pour_7_m3 | 3.474 |
| cap_m3 | 5.4015 |
| grade_beam_m3 | 5.25 |
| ground_m3 | 7.5786 |
| column_m3 | 7.236 |
| beam_m3 | 6.3 |
| slab_m3 | 6.6756 |
| stair_m3 | 1.428 |
| forms_m2 | 300.521 |
| pour_1_m2 | 26.076 |
| pour_2_m2 | 44.36 |
| pour_3_m2 | 0.42 |
| pour_4_m2 | 41.34 |
| pour_5_m2 | 103.725 |
| pour_6_m2 | 40.32 |
| pour_7_m2 | 44.28 |
| under_m2 | 82.757 |
| beside_m2 | 217.764 |
| on_ground_m2 | 77.202 |
| steel_10_kg | 1282.5 |
| steel_12_kg | 951.1 |
| steel_9_kg | 939.5 |
| lvl-1_outside_m2 | 72.52 |
| lvl-2_outside_m2 | 72.52 |
| lvl-1_inside_m2 | 65.8 |
| lvl-2_inside_m2 | 65.8 |
| lvl-1_rooms_m2 | 64.115 |
| lvl-2_rooms_m2 | 63.83 |
| wall_200_m2 | 154.53 |
| wall_100_m2 | 85.38 |
| openings | 22 |
| openings_m2 | 32.7 |
| piles | 29 |
| piles_m3 | 8.458 |
| roof_m2 | 91.07 |
