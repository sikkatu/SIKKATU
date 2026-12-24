# The steel some members need

Who: written with sikkatu in PR 5.2; no engineer has signed the numbers yet
Date: 2026-12-24
Source: a program of its own in Python with numpy and scipy; the rules it follows are SP
63.13330.2018, 6.1.19 to 6.1.24 and 8.1.20 to 8.1.30 (the stresses of concrete and steel and the
deformation model), 8.1.7 and 8.1.15 (the moment of a column grows as it bends), 8.1.31 to 8.1.34
(the shear force). It shares no code with sikkatu

## Files

- `dc01.json`, `dc02.json`: beams with one face pulled, and with both; `dc03.json`, `dc04.json`:
  columns bent about both axes and about one, with four equal bars in the corners; `dc08.json`: a
  grade beam. Every file has the section, the strengths of its materials, the forces and, in
  `expected`, the least steel that carries them: of the bars, mm2; of the stirrups, mm2 for a
  metre; and how many times the moments of a column grew.

## How the expected numbers were worked out

The concrete is cut into thin fibres (200,000 along the height of a beam, 300 by 300 in a column)
and the least steel is found by halving: for every trial the strains that balance the forces are
looked for, and the section holds while the edge of the concrete is shortened by no more than
0.0035 and the bar most pulled is stretched by no more than 0.025. For the stirrups the weakest of
the cracks from one to two depths long is tried.

`sikkatu-design/tests/member.rs` finds the same by the code of sikkatu, within half a percent.
