# Piles: the four limits and the rows of the tables

Who: written with sikkatu in PR 4.1, `sel` in PR 4.2; no engineer has signed them yet
Date: 2026-12-23
Source: SP 24.13330.2021 with changes 1 and 2 (tables 7.2, 7.3, 7.4, the table of K of its second appendix, clauses 7.1.8, 7.1.11, 7.2.2, 7.2.5, 8.14), SP 63.13330.2018 (8.1.16, table 8.1), JGJ 94-2008 (5.2.2). The grounds are made up; the samples of `sp24rows.json` marked `th01` are those of the real report in `tests/geology/th01/`.

## Files

- `pc01.json` to `pc08.json`: a report as its reader stores it, a pile, the depth of its
  head, the ratio of the design load to the service load and, for each length and way of
  driving, the load by the report (`q_th_kN`), by the soil (`q_sp24_kN`), by the pile
  itself (`q_body_kN`), the least of them as a service load (`q_allow_kN`) and its name
  (`governs`). `null`: this limit says nothing.
- `sp24rows.json`: a sample and the rows of the tables it takes: the kind of the soil,
  `IL` and what it comes from, the columns of `IL` under the tip and along the shaft
  (`tip_il` is `null` where no tip may stand).
- `sel01.json` to `sel07.json` (PR 4.2): the lengths of a catalogue and the longest pile
  allowed, what a pile of each length carries, the load of a column, and the length and
  the number of piles under it (`expected`), or the code of the refusal.

## How the values were worked out

By a separate calculation, not by the program: its tables were typed from the text of
the code a second time, so a slip in `data/norms/sp-ru/piles.json` shows. `pc01`, 6 m,
driven, in full:

- the pile is 0.3 m square, its head 1 m and its tip 7 m deep, N is 20: a fine sand of
  medium density;
- under the tip `R` at 7 m is 2400 kPa: `2400 * 0.09 = 216.0 kN`;
- along the shaft `f` takes the column of `IL` 0.3; the ground is cut half-way between two
  samples, at 1.975, 3.475, 4.975 and 6.475 m, and `f` is read at the middle of each part:
  `0.975 * 26.41 + 1.5 * 33.62 + 1.5 * 38.45 + 1.5 * 41.45 + 0.525 * 42.74 = 218.5 kN/m`,
  times the perimeter 1.2 m is 262.2 kN;
- by the soil `(216.0 + 262.2) / 1.4 - 1.1 * 25 * 0.09 * 6 = 326.7 kN`; in a leader hole
  half of the friction, `(216.0 + 131.1) / 1.4 - 14.9 = 233.1 kN`;
- by the pile: it is built in 2.618 m under its head, 8.73 sides, the factor is 0.906:
  `0.906 * (0.9 * 17 * 90 + 340 * 0.4524) = 1387 kN`;
- by the report: `(24 * 1.2 + 400 * 0.09 - 2.4 * 0.09 * 7) / 3 = 21.10 t = 206.9 kN`;
- against the service load the soil allows `326.7 / 1.2 = 272 kN`: the report is the least.

`sel`: every pair of a length and a number from 1 to 4 whose piles carry the load, the one
with the least length of all its piles, then with fewer piles, then with shorter ones.
`sel05`: 480 kN; four piles of 5 m carry 520 and take 20 m, three of 8 m 600 and 24 m, two
of 12 m 500 and 24 m: four of 5 m. No length carries anything: `pile-no-capacity`
(`sel06`). Four of the strongest carry less than the load: `pile-cap-too-big` (`sel07`).
