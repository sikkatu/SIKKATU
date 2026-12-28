# The data of the building services

Who: PR 8.2 to PR 8.4, the maintainers of SIKKATU
Date: 2026-12-28
Source: what each file says in its own `note` and beside its numbers; the documents of makers that `vendor_docs.json` names

| File | What it is | Where it is from |
| --- | --- | --- |
| `inputs.json` | the numbers the user gives for the services, and what each of them can be | the codes and handbooks named beside each limit |
| `vendor_kinds.json` | the ten kinds of makers' documents: their parts, the fields of each, their units and the words by which they are found | the tables of the documents in `vendor_docs.json`, and the units they print |
| `vendor_required.json` | without which parts and fields the services cannot be designed | what the choice of the equipment, the pipes, the charge and the hot water take from a document |
| `vendor_docs.json` | documents that were read with the program: address, edition, pages, SHA-256, what works with what; words for a search and the sites of makers | opened at these addresses on 27 and 28 December 2026 |
| `loads.json` | what the heat of a house is reckoned by: the air at its faces, the layers, the glass, people, lamps and things, and what is taken where nobody has said it | the source beside each number: open codes and standards, the open files of EnergyPlus and of its sample house; `own` is a choice of this program, with its reason |
| `cooling_rooms.json` | the rooms that are cooled while the user has not said which | how a house is lived in: rooms where people stay |
| `climate.json` | where the climate of a plot is taken from: the lists of weather stations of each part of the world | Climate.OneBuilding.Org (Lawrie, Linda K, and Drury B Crawley, 2022, Development of Global Typical Meteorological Years), opened on 28 December 2026 |

No file of a weather station is in the repository: `mep.climate` brings the one of the plot into the
project. How much air a house needs is in `data/norms/sp-ru/mep/vent.json`, with the clause beside
each number.

No document of a maker is in the repository. The packs read from some of them are in
`tests/vendor/midea/`, with a list of their own.
