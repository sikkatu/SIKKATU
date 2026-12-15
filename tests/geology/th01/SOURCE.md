# th-geo-01: a site investigation report from Thailand

Who: the owner gave the report (a PDF of a Thai soil laboratory, 4 boreholes, February 2025); transferred in PR 3.3, the partner checks the transfer against the report
Date: 2026-12-15
Source: a real report for a residential house in Phang Nga province, Thailand. The PDF is not in the repository (data of others); this is its transfer, made anonymous: the laboratory, its address and contacts, the names and licence of the engineers, the report number, the name of the object and its address are removed; the latitudes and longitudes of the boreholes are moved by one fixed offset (they point into the sea now), so the boreholes keep their places against each other. Every number of the tables is as printed, with the page of the report.

## Files

- `geology.json`: the transfer in the format `sikkatu-geology/2`: the four borehole logs
  (pages 47-53: depth, ground level, water level, every SPT sample with its laboratory
  values), the pile tables (driven piles pages 11, 17, 23, 29; bored piles pages 14, 20,
  26, 32: friction per layer in tons per metre of perimeter, tip bearing in t/m² per tip
  depth, concrete 2.4 t/m³, safety factors 2.5 and 3.0), the allowable pressures under a
  spread footing (pages 35-38, Skempton, FS 5.0) and four recommendations word for word
  (pages 16, 39, 40).
- `report-tables.json`: every row of the capacity tables (pages 13, 16, 19, 22, 25, 28, 31,
  34): driven square piles 0.22 to 0.40 m, bored piles 0.35 to 0.60 m, `Qsf`, `Qeb`, `Wp`,
  `Qu` and `Qa` at FS 2.5 and 3.0, the `Qsf` per metre of perimeter the calculation pages
  give at each tip, and the pressure tables with their cohesion. The method of the report
  (PR 4.1) is checked against these rows.

## How it was transferred

Two passes. The text layer of the PDF was read by a script (regular expressions over each
page); the values were also typed by hand from the printed tables, and the summary pages
were compared with their rendered images. The two passes agree on every value. The script
checked the arithmetic of the report on the way: the cumulative friction is the running
sum of the layers, `Qsf` per metre at a tip is the friction from 1.5 m to the tip, every
row has `Qu = Qsf + Qeb - Wp` and `Qa = Qu / FS` to the last printed digit, `PI = LL - PL`,
and the pressures follow Skempton's formula.

Units of the model are taken once: unit weight t/m³ times 9.80665 to kN/m³ (one decimal),
pocket strength t/m² to kPa; `>50.0` (beyond the pocket penetrometer) and an empty cell
are `null`; a refusal `50/6''` is `n: 50, pen_mm: 152` (4'' is 102 mm, 5'' is 127 mm),
`79/6''` is `n: 79, pen_mm: 152`. Depths are positive downwards from the ground at the
borehole; the water level of the log header is a depth below that ground. The ground of
BH-3 is 1.00 m below the others (`ground_z_mm: -1000`); `end_mm` is the depth of the log
header, and the last SPT sample goes 0.45 m below it.

## What the report gets wrong, kept as printed

- The introduction speaks of 2 boreholes; the logs and the tables have 4.
- The certification of the engineer names another project.
- The pressure page of BH-2 (page 36) calls it BH-11 in its cohesion table; the text of the
  page says BH-2, and so does the transfer.
- At 3.00 m every pressure table prints 34.17 t/m² where its own formula with C = 21.88 gives
  34.13.
- BH-3 at 6.0 m: water content 32.7 %, LL 40.1 %, PL 21.2 % give a liquidity index of 0.61
  (soft) with N = 57 (hard): the one `geology-n-suspect` of the set.
