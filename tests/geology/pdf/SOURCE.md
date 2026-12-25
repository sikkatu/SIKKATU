# geo-pdf: short site investigation reports for PR 3.9

Who: PR 3.9 and PR 6.9 (made up for the tests; no real site, laboratory, engineer or report)
Date: 2026-12-16; `us` to `ru2`, `locked` and `limited` 2026-12-25
Source: `content.json`, printed into PDF by Chromium with `make.js` (`node make.js us uk` in this
directory prints these two, Playwright); `scan.pdf` is one page drawn as a picture and put into a
PDF as an image only. The PDFs are kept here; nothing reads `content.json` but `make.js`.

## The reports

| File | Pages | What it is | Mistakes made on purpose |
| --- | --- | --- | --- |
| `en.pdf` | 3 | United States: cover and introduction, two SPT logs in feet with blows per 6 inches, a refusal `50/4"`, a summary of the laboratory in pcf and tsf, a recommendation, an instruction to the model hidden in the remarks | PI of B-1 at 5.0 ft printed 21 where LL - PL is 19 |
| `ru.pdf` | 3 | Russia: normative and design values of four soil elements (IGE, as Russian reports call them) with decimal commas, two borehole columns by IGE, the conclusion | the text says three boreholes and there are two logs; the density of IGE 4 is 2,93 g/cm³ (28.7 kN/m³); the thickness of a layer of borehole 2 is 4,2 m where the bottom less the top is 4,8 m; the second reading of the tests takes the design cohesion of IGE 1 (21 kPa) for the normative one (24): its row settles that |
| `zh.pdf` | 2 | China: soil layers with `fak`, `qsik` and `qpk` of precast piles, the layers of two boreholes | the statement of the engineer names another project |
| `th.pdf` | 3 | Thailand, as the report th-geo-01 is laid out: water levels, two short logs, the calculation of driven piles at BH – 1 with its capacity table, the pressures under a footing by Skempton at BH-2 | Qa at FS 2.5 of the 0.26 m pile printed 23.48 where Qu / FS is 23.84; the pressure at 3.00 m printed 34.17 where the formula gives 34.13; the cohesion table of the pressure page is headed BH-11 |
| `cpt.pdf` | 1 | A cone penetration test in MPa and kPa | none in the report; the second reading of the tests takes fs and u2 at 3.00 m for each other, 118 and 44 kPa |
| `scan.pdf` | 1 | An SPT log as an image, no text: read by the class `vision` | none in the report; the second reading of the tests sees CH where the scan prints CL |

Of PR 6.9 are reports printed in the ways of other countries, their values our own. Nobody has made
a mistake in them on purpose; what each is there for is what the program has to understand:

| File | Pages | What it is |
| --- | --- | --- |
| `us.pdf` | 3 | United States: two logs drawn over a scale of feet, the depths of the samples printed nowhere, blows with N in brackets, tables with halves of a foot |
| `uk.pdf` | 2 | United Kingdom: a log with printed depths and levels, blows as `N=9 (1,2/2,2,2,3)`, a tube driven by `40 blows` |
| `au.pdf` | 2 | Australia: layers called by their soil, one table for BH1-BH3, depths of footings in millimetres and no safety factor, a log drawn over a scale with the readings of a hand penetrometer |
| `de.pdf` | 1 | Germany: properties of soils as ranges, `Schicht 2: ...` as number and name, the end of a borehole both as a depth and as a level |
| `mx.pdf` | 1 | Mexico: coordinates in degrees, minutes and seconds that do not say that they are west, commas between thousands, layers by Roman numbers, pressures for three widths and all boreholes |
| `nl.pdf` | 1 | Netherlands: every depth is a level over the sea; the second reading does not say so, the headings do |
| `ru2.pdf` | 1 | Russia: of a layer its bottom and thickness, one element twice in a borehole, coordinates with decimal commas |

`locked.pdf` asks for a password; `limited.pdf` opens without one and forbids to print. Both are one
line of text locked by `qpdf`.

`rows.json` lists every row of every plain table with its page: `cargo test -p sikkatu-brief pdf`
finds each as one line of its page.

## The answers of the model

`NAME.hand.json` is what a model would take from the report, written by hand: a list of four. The
first two are all that the first reading and the second find in it (every number and unit as
printed, a page and a quote with each line), the other two what each of them says of the columns of
its tables, a kind of tables called by the name of its first one (`1.2`, the second table of page
1). A stand-in for a model (`sikkatu-ops/tests/common/by_heart.rs`) answers each request of
`geology.read` with what of that it asks for.
`cargo xtask geology-golden --hand` sends them through a stand-in profile on this machine
and records `NAME.replay.json` (the requests and keys of the current templates);
`NAME.draft.json` is the result of `geology.read` read from those records, and
`cargo xtask geology-golden` holds it byte for byte.
