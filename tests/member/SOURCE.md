# The steel some members need

Who: written with sikkatu in PR 5.2
Date: 2026-12-24
Source: a program of its own in Python with numpy and scipy; the rules it follows are SP
63.13330.2018, 6.1.19 to 6.1.24 and 8.1.20 to 8.1.30 (the stresses of concrete and steel and the
deformation model), 8.1.7 and 8.1.15 (the moment of a column grows as it bends), 8.1.31 to 8.1.34
(the shear force), 8.1.46 to 8.1.51 (punching) and 8.1.53 to 8.1.55 (slabs); for what goes through
a pile cap JGJ 94-2008, 5.9.7 and 5.9.8; for a pile in the ground SP 24.13330.2021, annex B. It
shares no code with sikkatu

## Files

- `dc01.json`, `dc02.json`: beams with one face pulled, and with both; `dc03.json`, `dc04.json`:
  columns bent about both axes and about one, with four equal bars in the corners; `dc08.json`: a
  grade beam. Every file has the section, the strengths of its materials, the forces and, in
  `expected`, the least steel that carries them: of the bars, mm2; of the stirrups, mm2 for a
  metre; and how many times the moments of a column grew.
- `dc05.json`: a slab 150 mm thick with moments along X and along Y and a twisting one, kN m by
  the metre: what the bars of both ways take at the bottom, and the steel for that; at the top
  there is nothing to take. `dc10.json`: a strip of a raft between piles, its steel at both faces
  and how much of the shear its concrete carries alone is used. `dc09.json`: a column and a pile
  on a raft far from its edges, and a pile in its corner, 150 mm from both edges: how much of what
  the raft takes before they go through it is used.
- `dc06.json`: a cap on two piles and one on four under a column 400 by 400 mm with 450 kN on
  every pile: the largest moment under the column over the piles of one line, the steel along
  that line, and how much of what the concrete takes is used by the shear beside the column, by
  the column and by a pile in the corner. `dc07.json`: a pile with four bars in soil that grows
  stiffer with the depth, under a thrust, a level force and a moment at its head: the largest
  moment along it, how deep it is, and how much of the strength of the pile is used there.

## How the expected numbers were worked out

The concrete is cut into thin fibres (200,000 along the height of a beam, 300 by 300 in a column)
and the least steel is found by halving: for every trial the strains that balance the forces are
looked for, and the section holds while the edge of the concrete is shortened by no more than
0.0035 and the bar most pulled is stretched by no more than 0.025. For the stirrups the weakest of
the cracks from one to two depths long is tried. For punching the contour half of the depth of the
raft from the faces is cut into pieces of a millimetre and their moments are added up one by one;
near an edge the contours open to it are tried as well. The pile in the corner is far from holding:
its force stands 165 mm aside of the middle of the contour that is left, along both axes.

The foot of a column on a cap is cut into 200,000 strips and the moment is taken under each of
them; the crack beside a column is tried at a thousand lengths. A pile is cut into 4,000 pieces
and its line in the ground is solved by finite differences; its section holds by the fibres above.

`sikkatu-design/tests/member.rs` finds the same by the code of sikkatu, within half a percent.
