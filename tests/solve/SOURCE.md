# The analysis of the samples

Who: written with sikkatu in PR 4.4, PR 4.6 and PR 6.1
Date: 2026-12-29
Source: the houses `tests/fixtures/house-a` and `tests/fixtures/house-b` with the loads `loads.build` gives them; the stiffness, the combinations and the limits of sags of the norm package `sp-ru` (`data/norms/sp-ru/analysis.json`, `loads.json`).

## Files

- `<sample>.results.json`: what the program gives, `results.json` of `solve.run`, written by
  `cargo xtask solve-golden --update` and compared byte for byte by `cargo xtask solve-golden`
  on x86_64 and on ARM64. It holds the hash of `forces.json`, so the forces in every section are
  compared as well.
- `<sample>.modal.json`: how the sample sways by itself (PR 6.1), `modal.json` of `solve.run`,
  written and compared by `solve-golden` in the same way.
- `<sample>.expected.json`: the same numbers from a separate calculation. The test
  `the_samples_agree_with_a_separate_calculation` of `sikkatu-solve` holds the first to the
  second: within 1 % of the largest number of a kind, the twist of beams within 5 %; and the test
  `the_samples_sway_as_a_separate_calculation_says` the modes to `sways`: the masses within 2 kg,
  the frequencies of the first twelve modes within 0.0002 Hz.
- `house-a.model.results.json`: the file a program draws the results from (`export.all`, PR
  4.6), an example for whoever writes such a program; its schema is
  `schema/model-results.schema.json`. Written and compared by `solve-golden` as well.
- `houses.tsv`: twenty-six houses taken the whole way, from the words of the client to what their
  piles carry, by `cargo xtask chain` (PR 4.6; since PR 5.7 `b09` under a gable, `b11` under a
  hip roof and `b12` under a hip with two slopes, and the three once more in the fourth snow
  region; since PR 4.9 `house-a`, `house-b` and `b09` once more with walls of panels, stone wool
  and facing bricks, two on pile caps and one on a raft; `b08`, shaped like an L, as it is and with
  solar panels on its walls; `b32` and `b33`, shaped like a U with terraces on the roofs of their
  wings, the first in the fourth snow region as it is and with walls of layers): the run, the first of the SHA-256 of the file for a drawing program, the weight, the
  piles, the settlement and the sags beside their limits, how many seconds the frame takes to
  sway to and fro along X, along Y and round its middle (`turns` when it turns first), how many
  modes were taken and what part of the house they move along X and along Y, % (PR 6.1),
  what the columns and the groups of piles carry for one ton counted by the lever, and how far
  the numbers go on a mesh twice as fine; then the bars of the house (PR 5.2): the steel, and of
  it in the slabs and in the pile caps, the hours to tie it, the diameters, the nets of the slabs,
  the baskets of the caps, how far from its place any pile may stand, the kinds of columns, how
  much of the strength the part most used uses, and how many times all the loads the weakest part
  still carries after the worst mistake on the site; then the frame of its roof (PR 5.7), of steel
  or, under snow, of timber: the run, what the frame weighs, how much of its strength the
  member or the joint most used needs, how many sheets show it and the first of the SHA-256 of
  them all, dated one and the same day; a dash under a flat roof. The same on every machine;
  `--update` writes it.
- `sizes.tsv`: sizes and concrete that `design.set` fixes in some of these houses (PR 5.3), written
  by hand: with most of them a check once found two bars that met or a bar the concrete did not
  hold where it is needed. After the way of a house `chain` takes it with each row from its frame
  to its bars once more, and nothing may be found. `land` is another country than the one of the
  chain, what the walls are of there and the snow region: `ru hollow_block 8`. A row whose part
  the house has no longer, for its plan has changed, is left out and named.
- `house-a.suanpan.txt`: what suanPan answers about `house-a` (PR 4.5), the name of each of its
  files and its row; the tests read it where suanPan is not at hand
  (`tests/stub/suanpan-answers`). It is from the build of `third_party/suanpan.rev` on x86_64 in
  the run 51524025862 of `.github/workflows/suanpan.yml` (branch `ci-evidence`,
  `suanpan/main/files/suanpan-report-second-amd64/house-a.answers.txt`); the build for ARM64
  answers the same to 6e-6 of each number. `cargo xtask second-check --record` writes the file
  anew. In every run of that workflow suanPan calculates `house-a` and eleven more houses beside
  sikkatu.
- `house-a.sways.txt`: the same of `house-a` pushed in its modes (PR 6.1). This one is not from
  suanPan yet: it is worked out by the formulas of its elements (`EB31OS`, `SGCMS`), written anew in
  Python. Under the loads of `house-a` that program gives what suanPan has answered in
  `house-a.suanpan.txt` to 4e-6 mm. `cargo xtask second-check --record` puts the answers of suanPan
  itself in its place.

`house-a` stands on separate pile caps with grade beams, `house-b` on a raft.

## How the expected numbers were worked out

By a program of its own, in Python with numpy and scipy, which shares no code with sikkatu. It
reads the project file, lays the house out by the same rules (slabs and beams at the level of
their tops, grade beams at their axis, rectangles of up to 300 mm by lines through beams,
columns, piles and edges, a pile as a spring tied rigidly to the foot of its column or to the
raft), makes the matrices of its bars and plates by numerical integration and solves them with
SuperLU. The plate is the rectangle of twelve powers, the bar that of Euler and Bernoulli, as in
sikkatu, so the two may differ only by an error in one of them. They differ in how a corner of a
slab is kept from spinning about the vertical: a small stiffness nobody but the twist of the
beams feels.

The modes come from the same program: it takes the loads of the project file, puts them at the
joints by its own rules, half of every wall at the floor over it, makes them tonnes with the shares
of table 5.1 of SP 14, and finds the slowest forms by the method of Arnoldi (ARPACK). It gives the
first twelve frequencies of both samples to the fourth decimal and the masses of their levels to a
kilogram.

suanPan can find modes too, but its frequency step keeps a whole square matrix of all the unknowns:
for a house of two storeys that is 2 to 6 GB, all that is free on a tablet. So it is asked something
else that only the right modes answer rightly: the house is pushed in all of them at once, by
forces that would hold each of them still where an even push of 1 m/s² along X and along Y takes
it. Where every column goes then is known from the modes alone, and suanPan finds it by plain
statics. A frequency wrong by 2 % puts the columns 4 % aside, and 3 % is allowed.

The largest forces of a part are read between the faces of what holds it, and those of a slab
beside the beams, columns and piles, not over them (PR 4.6); the separate program finds the
faces and reads the forces there by code of its own as well.

Whether these bars and plates are right for such a house was asked of others: a scheme of a
two-storey house of 6800 unknowns gave the same settlements in OpenSees (shells of another kind)
within 0.1 % and the same moments of beams within 1 %; suanPan gave the settlements within 0.6 %,
the piles within 0.05 % and the beams within 3 % (`spikes/suanpan/RESULT.md`, item 9).

What each number is: `sikkatu-model/src/results.rs`.
