# The strength of sections

Who: written with sikkatu in PR 5.1; the numbers of `reference.json` are of another program
Date: 2026-12-24
Source: `concreteproperties` 0.8.0 by R. van Leeuwen (MIT), an open program for reinforced
concrete sections; where the whole section is shortened, fibres of half a millimetre with numpy
2.5 and scipy. Nothing of sikkatu is used but the files `scNN.json`. The examples of `manual.json`
are those of the manual to SP 52-101-2003 on the design of concrete and reinforced concrete
structures of heavy concrete without prestressing (TsNIIPromzdaniy, NIIZhB, Moscow, 2005):
https://files.stroyinf.ru/Data2/1/4293851/4293851498.htm

## Files

- `sc01.json` to `sc12.json`: a section with its materials as numbers (concrete B25, bars A500 of
  SP 63.13330.2018 under loads that act for a short time) and the places its strength is asked
  for: a thrust, a pull below zero, and the side the moment presses, degrees from `x` towards
  `y`. All lengths are from the middle of the section, `points_mm` from the origin.
- `reference.json`: the largest moment at each place by the other program. It grows the curvature
  until the edge of the concrete is shortened by 0.0035 or a bar is stretched by 0.025, whichever
  comes first, on a mesh; for a moment askew the neutral axis was turned until the moment pointed
  where it is asked for. The concrete under the bars is not taken away, as in the formulas of the
  code. Where no part of the section is stretched the code lets the edge be shortened less, down
  to 0.002 when all of it is shortened evenly; that program does not know this rule, so these
  places (`"by": "fibres"`) were worked out by adding up fibres.
- `expected.json`: the same by sikkatu, with the depth of the compressed zone, the shortening of
  its edge and the stretch of the bar most pulled, in thousandths. `cargo xtask section-check`
  holds it against both; `--update` writes it.

- `manual.json`: worked examples of the manual, with their numbers: the strength of twelve
  sections in bending and under a thrust, how a moment grows as a column bends under it, the
  shear force carried across a crack that leans, the length a bar needs in concrete. The formulas
  are those of SP 63 in all of them; steel A400 had 355 MPa then, so the examples bring their
  materials with them. `sikkatu-design/tests/manual.rs` works them out anew: moments within 0.1
  to 2.7 % (the manual takes the stress of concrete even over 0.8 of the pressed zone, the
  deformation model finds it), the growth of moments to the last digit the manual prints.

`reference.json` and `expected.json` agree within 0.001 %.
