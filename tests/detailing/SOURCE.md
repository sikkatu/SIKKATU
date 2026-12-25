# How bars are placed in concrete, by hand

Who: written with sikkatu in PR 5.3
Date: 2026-12-25
Source: a program of its own in Python that shares no code with sikkatu; the rules it follows are SP
63.13330.2018: 10.3.2 (concrete over the bars), 10.3.5 (between them), 10.3.6 (the least steel),
10.3.13 (the steps of stirrups), 10.3.24 and 10.3.25 (how far a bar goes for concrete to hold it),
10.3.30 (laps) and 10.3.33 (how tight a bar is bent); for how far a bar goes on past the place
where it is not needed, clause 3.72 of the manual to SP 52-101-2003

## Files

Every file has what is given and, in `expected`, what comes out; mm, mm2 and kN m.

- `dt01.json`: the concrete over the stirrups and over the bars of a beam indoors, of a column
  outdoors and of a pile cap in the ground.
- `dt02.json`: how many bars of 20 mm fit in one row at the bottom of a beam 300 mm wide, the
  clear way between them, and the widest steps of the stirrups near the supports and in the span.
- `dt03.json`: how far a bar of 20 mm goes past a section where 80 % of it is used, in concrete B25.
- `dt04.json`: how long two bars of 16 mm are lapped where half of the bars of the section are, and
  where all of them are.
- `dt05.json`: the least steel of a beam, of a slender column and of a slab.
- `dt06.json`: a beam held at both ends with two bars all along its top: how far from the face of
  the support those between them are needed, how far they go on past that place, and where they
  end.
- `dt07.json`: how long a bar is cut for a stirrup whose ends are bent by 135 degrees round the bar
  in its corner; `dt08.json`: for a bar with one right bend. Every corner is an arc.

`sikkatu-design/tests/detailing.rs` finds the same by the code of sikkatu, to 1 mm; the bar of
`dt06` may be up to 220 mm longer, as the program looks at places 50 mm apart and ends such bars at
whole hundreds of millimetres, and is never shorter. By that code every bar of a house is
chosen, bent and cut; how the bars are held when they lie in the house is judged once more by the
check `bars` (`tests/design/SOURCE.md`).
