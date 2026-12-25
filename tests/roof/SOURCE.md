# Roofs counted by hand

Who: PR 5.7 of sikkatu
Date: 2026-12-25
Source: geometry, by the formulas below; every number counted twice, by them and by a program of another kind (the slopes as triangles in space, 40 digits; the roof as a field of heights summed over cells of 5 mm).

Six roofs over outlines simple enough for paper. `contour_mm` is the outline by the axes
of the outside walls, counterclockwise; the roof goes `overhang_mm` beyond it on every
side; `ridge_axis` is the way the ridge runs, null where the kind leaves no choice.

With `t = tan(slope_deg)`, `c = cos(slope_deg)`, `B` the width of the roof between its
eaves and `L` its length:

- the area of the slopes is the area from above by `1 / c`, whatever the kind;
- the rise from the eaves to the ridge is `B / 2 * t`, of a shed `B * t`;
- the ridge of a gable is as long as the roof; that of a hip is `L - B`;
- a hip or a valley between two slopes of one pitch runs at 45 degrees from above: over a
  square with the side `a` it is `a * sqrt(2 + t * t)` long;
- the eaves are the level edges at the bottom, on two sides of a gable, one of a shed, all
  round a hip;
- a roof with another slope along its eaves (`edge`: up to the line `depth_mm` inside the
  axes) is two roofs, one above the other: the band with its own `t` and `c`, and the rest;
  `break_mm` is the length of the level line between them;
- `lc3_kN` is the weight of the covering, `roof_weight_kN_m2` over the slopes.

| File | Roof | Worked out |
|---|---|---|
| `rf01.json` | gable, 8 x 6 m, 30 degrees, 0.5 m out | 9 x 7 m from above, 63 / c = 72.746134 m² in two equal slopes; rise 3.5 t |
| `rf02.json` | hip over the same | trapezia (9 + 2) / 2 x 3.5 / c, triangles 7 x 3.5 / 2 / c; ridge 9 - 7 = 2 m; four hips over squares of 3.5 m |
| `rf03.json` | hip over an L of two wings 5 m wide, 10 m long | 75 / c; ridges 2 x 5 m; five hips and one valley over squares of 2.5 m |
| `rf04.json` | shed, 6 x 4 m, 15 degrees along the 4 m | the slope is 4 / c = 4.141105 m long; rise 4 t |
| `rf05.json` | hip, 12 x 8 m, 1 m out; t = 1/2 up to 1 m inside, 1 above | the band 14 x 10 - 10 x 6 = 80 m² by 1.118034, the rest 60 m² by 1.414214; rise 1 + 3 m; four hips of 3 m (2, 2 and 1) and four of 3 x 1.732051; the line 2 x (10 + 6) m |
| `rf06.json` | gable of the same | 2 x 14 x 2 m² by 1.118034 and 2 x 14 x 3 m² by 1.414214; two lines of 14 m |

Tolerances: 1 mm, 1 mm² and 1 N. The roofs are measured before their corners are rounded
to whole millimetres. The slopes of `slopes_mm2` stand in the order of the sides of the
contour they start from, the band along the eaves before what is above it.
