# geo-pdf: short site investigation reports for PR 3.9

Who: PR 3.9 (made up for the tests; no real site, laboratory, engineer or report)
Date: 2026-12-16
Source: `content.json`, printed into PDF by Chromium with `make.js` (`node make.js` in this
directory, Playwright); `scan.pdf` is one page drawn as a picture and put into a PDF as an
image only. The PDFs are kept here; nothing reads `content.json` but `make.js`.

## The reports

| File | Pages | What it is | Mistakes made on purpose |
| --- | --- | --- | --- |
| `en.pdf` | 3 | United States: cover and introduction, two SPT logs in feet with blows per 6 inches, a refusal `50/4"`, a summary of the laboratory in pcf and tsf, a recommendation, an instruction to the model hidden in the remarks | PI of B-1 at 5.0 ft printed 21 where LL - PL is 19 |
| `ru.pdf` | 3 | Russia: normative and design values of four soil elements (IGE, as Russian reports call them) with decimal commas, two borehole columns by IGE, the conclusion | the text says three boreholes and there are two logs; the density of IGE 4 is 2,93 g/cm³ (28.7 kN/m³); the thickness of a layer of borehole 2 is 4,2 m where the bottom less the top is 4,8 m; the second reading of the tests takes the design cohesion of IGE 1 (21 kPa) for the normative one (24): its row settles that |
| `zh.pdf` | 2 | China: soil layers with `fak`, `qsik` and `qpk` of precast piles, the layers of two boreholes | the statement of the engineer names another project |
| `th.pdf` | 3 | Thailand, as the report th-geo-01 is laid out: water levels, two short logs, the calculation of driven piles at BH – 1 with its capacity table, the pressures under a footing by Skempton at BH-2 | Qa at FS 2.5 of the 0.26 m pile printed 23.48 where Qu / FS is 23.84; the pressure at 3.00 m printed 34.17 where the formula gives 34.13; the cohesion table of the pressure page is headed BH-11 |
| `cpt.pdf` | 1 | A cone penetration test in MPa and kPa | none in the report; the second reading of the tests takes fs and u2 at 3.00 m for each other, 118 and 44 kPa |
| `scan.pdf` | 1 | An SPT log as an image, no text: read by the class `vision` | none in the report; the second reading of the tests sees CH where the scan prints CL |

`rows.json` lists every row of every table with its page: `cargo test -p sikkatu-brief pdf`
finds each as one line of its page.

## The answers of the model

`NAME.hand.json` are the answers to the requests of `geology.read`, written by hand as a
model would give them (every number and unit as printed, a page and a quote with each
line): the first reading, then the second, which takes the pages from the last back.
`cargo xtask geology-golden --hand` sends them through a stand-in profile on this machine
and records `NAME.replay.json` (the requests and keys of the current templates);
`NAME.draft.json` is the result of `geology.read` read from those records, and
`cargo xtask geology-golden` holds it byte for byte.
