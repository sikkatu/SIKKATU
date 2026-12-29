# Four houses for the choice of the air conditioners

Who: PR 8.5, the maintainers of SIKKATU
Date: 2026-12-29
Source: `vs01` is the example the maker of Midea V6R works out in its Engineering Data (Ver. 2021-08,
part 1, 6.2 "Example"); the others were made up for the tests; the numbers of `expected.json` come
from another program

| Folder | The house | What it is there for |
| --- | --- | --- |
| `vs01` | six rooms round a corridor, 25 °C with a wet bulb of 18 °C inside, 33 °C outside, 34 kW in the worst hour, 60 m of pipes, the outdoor unit 40 m up | the answer of the maker: ducted units 140, 56, 56, 112, 45, 45, one outdoor unit of 14 HP at 113.5 %, 37.5 kW at the end of the pipes |
| `vs02` | house B of the fixtures with its frame, seven rooms on two storeys, 11.9 kW | cassettes and ducts over the ceiling against wall units, a box on every storey, a system for every storey that cannot be had with small units |
| `vs03` | the same house in a hotter place with much more glass, 30.1 kW | two units in one room, one system against one for every storey, two outlets for a room |
| `vs04` | fourteen rooms along a corridor, 48.9 kW | two joined outdoor units, more rooms than one box has outlets |

`given.json` is what a choice is made by: the packs of `tests/vendor/midea/`, the loads as
`mep.loads` would leave them, and for `vs01` the way of the pipes, which the example tells and the
house does not have. The maker takes no reserve for the rooms and SIKKATU takes a tenth, so the
loads of the rooms of `vs01` are those of the maker less that tenth: the units come to the same.
The extract of the capacity table printed with the example says 45.73 kW at 120 % and 33 °C; the
table itself says 42.35, and it is by that one that the maker comes to its 41.21 kW.

`vrf-candidates.json` is what the choice writes, byte for byte.

`expected.json` was found another way, by a program of its own that is not in the repository and has
only the packs and `data/mep/idu_rules.json` in common with SIKKATU: the air by the formulas of
Hyland and Wexler, the coil by its own search for the point where the air is full of water, the rooms
of a storey shared out between boxes by trying every cut. The places of the machines are taken from
`vrf-candidates.json`, and the pipes between them are measured anew. Every model, index, system and
outlet is the same; the powers are 0.1 per cent apart at the most. `hand.md` in each folder has the
steps in numbers.
