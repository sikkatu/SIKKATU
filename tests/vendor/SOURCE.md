# The makers' data of the tests

Who: PR 8.3, the maintainers of SIKKATU
Date: 2026-12-28
Source: data sheets made up for the tests; every number in them is marked as one of a test

`vi01` to `vi08` are documents of a few pages of makers that do not exist, each with something of
its own that a real one has now and then:

| Document | What it is | What is wrong with it |
| --- | --- | --- |
| `vi01` | outdoor units of a VRF system, with a chart of its capacity over the length of pipes | nothing; it has no tables of capacities |
| `vi02` | a hydro module | the capacity is printed in watts under the heading of kilowatts |
| `vi03` | copper tubes | two columns can be the pressure, and two ways of reading take one each |
| `vi04` | rules of a VRF system, two documents | they print another charge for one size of pipe |
| `vi05` | a hot water tank | the surface of its coil is not said |
| `vi06` | an inlet valve, in Russian | its flow is only drawn, as a curve |
| `vi07` | outdoor units, one table a page | the units are named by their horse power, one table names none, and one says its unit under the heading |
| `vi08` | copper tubes | a table has no heading, another prints metres a litre as litres a metre, a third is of pairs of tubes |

- `doc*.pdf` are made by `make.js` out of `content.json` (Node.js with Playwright); nothing in CI
  makes them.
- `hand.json` are the answers of a reader to the questions about the document, written down by
  hand: which table is of which part, and what its rows and columns are. No number is in them.
  `cargo xtask vendor-check --hand` records `ingest.replay.json` from them.
- `expected.pack.json` and `expected.review.json` are what `vendor.ingest` comes to with those
  answers; they were read against the pages of the documents.

`midea/` has packs of real documents, with a list of its own.
