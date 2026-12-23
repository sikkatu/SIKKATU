# The choice of the foundation

Who: written with sikkatu in PR 4.2; no engineer has signed them yet
Date: 2026-12-23
Source: the rules of the choice in the plan of sikkatu (five, the first that speaks decides) and the sizes of `data/struct_rules.json`; the grounds, the loads and the loads allowed on a pile are made up.

## Files

`fcNN.json`: the floor and the ground, a grid of columns with what comes to each on a cap
(with the grade beams, without the cap) and on a raft (with its share of it), one pile and
what it carries by its length, a report, the wish of the user (`foundation`), and
`expected`: the kind, the number of the rule, the weak ground or the page of the report it
speaks of, the length and the number of the piles, under each column too, the concrete of
both kinds, the share of the outline under the caps and the least gap between two of them.

- `fc01`: the user asks for caps on 1.3 m of fill: caps, and the weak ground is named.
- `fc02`: 1 m of fill, a raft; `-above` and `-below`: soft clay from 0.9 m and from 1.6 m
  under the ground, on both sides of the zone of 1.5 m under the bedding of the floor;
  `-stripped` and `-left`: 0.5 m of fill, which goes with the topsoil, and 0.6 m, which
  stays, at the second borehole only.
- `fc03`: caps of four piles take more than half of the outline; `-49`, `-50`, `-51` by the
  share, `-gap-300` and `-gap-290` by the gap between two caps.
- `fc04`: the report recommends a raft; `-not`: it names one and does not recommend it.
- `fc05`: hard clay, a grid of 5 x 5 m, caps by the concrete; `fc06`: both kinds take
  18.012 m3, caps; `fc07`: one column needs five piles under a cap and four under a raft.

## How the values were worked out

By a separate calculation, not by the program. `fc05` in full:

- a column brings 420 kN to its cap, 462 kN with the margin of 1.1; a cap on two piles of
  300 mm is 1.5 x 0.6 x 0.6 m, 0.54 m3, 13.2 kN: 475.2 kN; a pile of 6 m carries 190 kN,
  one of 8 m 260 kN: three of 6 m, 18 m of piles, or two of 8 m, 16 m: two of 8 m;
- nine caps are 4.86 m3; twelve grade beams 0.25 x 0.5 m between columns of 0.3 m are
  `12 * 0.125 * 4.7 = 7.05 m3`; the floor on the ground is `100 * 0.12 = 12 m3`: 23.91 m3;
- the raft goes 0.45 m beyond the axes, and 0.75 m where a pile of a corner stands beyond
  them: `11.5 * 11.5 * 0.4 = 52.9 m3`; the caps take less.
