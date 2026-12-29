# Plans of the briefs

Who: written with sikkatu in PR 3.5 of sikkatu; the owner checks the replies and rates the variants (`cargo xtask plan-sheet`)
Date: 2026-12-15
Source: the briefs b01-b06, b08, b09, b11, b12, b32 and b33 of `tests/briefs/`; for the incomplete briefs b04-b06 a reply of the client to the questions the summary asks, written in the manner of the briefs.

## Files

- `bNN.answer.txt` (b04-b06): what the client answers to the questions of the summary
  (the plot, the entrance, the storeys, the area, or the rooms the brief leaves out).
  `cargo xtask plan-golden` reads it with `--llm off` after the brief itself, which is
  read from `tests/briefs/bNN.replay.json`.
- `bNN.seed1.json`: `runs/plan-<hash>/candidates.json` of `plan.generate {seed: 1}` on
  the confirmed brief: three variants with their storeys, grid, types of walls and
  openings, rooms, walls, doors with their swing, windows, stair and roof. The roof is the
  one the brief asks for (PR 5.7): a gable over one storey in b01 and over two in b09, a hip
  of 30 degrees in b11, in b12 a hip of 35 degrees and of 20 along its edges with short eaves;
  a shed or a flat one in the others. Since the L-shaped houses of PR 5.7 a storey of a
  rectangle is cut in two parts as well as whole, one storey first of all in parts, and all
  the plans are new; b08, whose plot is an L, gets houses that are, under a hip roof with a
  valley, and the last variant of b11 and of b12, large houses of one storey whose shape
  nobody named, is an L. b32 and b33 get houses shaped like a U with terraces on the roofs of
  their wings, two gullies in each where there is a winter and a spout where there is none; the
  last variant of b02, a large house of two storeys whose shape nobody named, is one too. Written by
  `cargo xtask plan-golden --update` on x86_64 and compared byte for byte by
  `cargo xtask plan-golden` in CI and on the tablet. A change of the generator or of its
  data changes them: the new files come in the same PR.
- `edits-bNN.json` (b01, b02): one variant of the generator of PR 3.16, kept as it was: the
  tests of the edits (`sikkatu-plan/tests/edits.rs`) name its walls, doors and rooms, which a
  better search would move. Never written anew by `plan-golden`.
