# The norm package sp-ru: expected values

Who: written with sikkatu in PR 4.1; no engineer has signed them yet
Date: 2026-12-23
Source: the texts of the codes in open access. SP 63.13330.2018 with changes 1 and 2 (tables 6.7, 6.8, 6.11-6.15, clause 6.2.12), read from a copy of the edition of 20.12.2021; the strengths of reinforcement compared with a second copy of the same edition and with the text of change 1, which first set 390 and 340 MPa for A400. SP 20.13330.2016 with changes 1-6, the edition of 05.09.2024 (clauses 6.3, 6.4, 7.2, 8.2.1-8.2.3, tables 7.1 and 8.3).

## Files

- `materials.in.json`: materials as a project names them: the concrete and the steel of
  house-a, the outer classes of the package, and two the package does not have.
- `materials.expected.json`: the row of the package for each, or `null`. Typed by hand
  from the tables, not copied from `data/norms/sp-ru/`, so a slip in the data shows.
- `combinations.expected.json`: the combinations of the five vertical load cases, worked
  out by hand: the weight with 1.1 (the frame) and 1.3 (layers made on site), an imposed
  load with 1.3; a second short load times 0.9, a second long one times 0.95; the long
  part of an imposed load 0.35 (1.3 * 0.35 = 0.455, * 0.95 = 0.43225).
