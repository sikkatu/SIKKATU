# The data of the building services

Who: PR 8.2 to PR 8.5, the maintainers of SIKKATU
Date: 2026-12-29
Source: what each file says in its own `note` and beside its numbers; the documents of makers that `vendor_docs.json` names

| File | What it is | Where it is from |
| --- | --- | --- |
| `inputs.json` | the numbers the user gives for the services, and what each of them can be | the codes and handbooks named beside each limit |
| `vendor_kinds.json` | the ten kinds of makers' documents: their parts, the fields of each, their units and the words by which they are found | the tables of the documents in `vendor_docs.json`, and the units they print |
| `vendor_required.json` | without which parts and fields the services cannot be designed | what the choice of the equipment, the pipes, the charge and the hot water take from a document |
| `vendor_docs.json` | documents that were read with the program: address, edition, pages, SHA-256, what works with what; words for a search and the sites of makers; `drawn`: the free ground round an outdoor unit where a document only draws it | opened at these addresses on 27 and 28 December 2026; `drawn` was read by eye on the page it names |
| `loads.json` | what the heat of a house is reckoned by: the air at its faces, the layers, the glass, people, lamps and things, and what is taken where nobody has said it | the source beside each number: open codes and standards, the open files of EnergyPlus and of its sample house; `own` is a choice of this program, with its reason |
| `idu_rules.json` | which indoor unit a room gets: the reserve, the looks, the kinds that suit each room, how loud an air conditioner may be | SP 51.13330.2011, table 1; ACCA Manual S; the guide of Daikin; `own` is a choice of this program, with its reason |
| `odu_rules.json` | how weakly an outdoor unit can work where its papers do not say it, and how much of the time it has to be at work at night | the certificate of Midea MV6-R252WV2RN1 at Eurovent Certita Certification; the technical data of Daikin REYQ-U and RXYSCQ-TV1 (EN 14825, condition D); `own` as above |
| `placement.json` | where the machines hang and stand: how low a ceiling may come, the room each of them needs, how far from windows and how loud at them | SP 55.13330.2016, 6.2; SP 51.13330.2011, table 1; the Engineering Data of Midea V6R; `own` as above |
| `cooling_rooms.json` | the rooms that are cooled while the user has not said which | how a house is lived in: rooms where people stay |
| `climate.json` | where the climate of a plot is taken from: the lists of weather stations of each part of the world | Climate.OneBuilding.Org (Lawrie, Linda K, and Drury B Crawley, 2022, Development of Global Typical Meteorological Years), opened on 28 December 2026 |

No file of a weather station is in the repository: `mep.climate` brings the one of the plot into the
project. How much air a house needs is in `data/norms/sp-ru/mep/vent.json`, with the clause beside
each number.

No document of a maker is in the repository. The packs read from some of them are in
`tests/vendor/midea/`, with a list of their own.
