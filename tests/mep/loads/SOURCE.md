# Four houses for the cooling loads

Who: PR 8.4, the maintainers of SIKKATU
Date: 2026-12-28
Source: made up for the tests; the numbers of `expected.json` come from another program

| Folder | The house | What it is there for |
| --- | --- | --- |
| `ld01` | a store of 5 by 4 m without a window, a black flat roof, white walls | walls, a frame of concrete in them, a door, a roof, the ground |
| `ld02` | a living room of 6 by 5 m, a hipped roof with eaves of 700, a glass door and a window by the numbers of their maker | the sun past the eaves and the reveals, a roof of tiles on battens, people, air from outside |
| `ld03` | two storeys: a living room, a hall nobody cools, a bedroom, a terrace over the living room, boards on a frame outside | rooms over each other, a room that warms up by itself, a facade with air behind it, a wall that shades a roof |
| `ld04` | a bedroom kept at 22 degrees, a kitchen on gas, a hall and a bathroom, with a wing | air from outside that goes through the doors to where it is drawn out, its damp, rooms of two temperatures, a wall that shades a window |

`coast.ddy` and `plain.ddy` are weather stations in the form of Climate.OneBuilding.Org. There are
no such places: nothing of a real file is here.

`project.json` is a house as the operations of SIKKATU leave it (`site.set`, `walls.set`,
`mep.set`). `loads.json` is what `mep.loads` writes for it, byte for byte.

`expected.json` was found another way, by a program of its own that is not in the repository and has
only the coefficients of `data/mep/loads.json` in common with SIKKATU. The areas, the layers and the
places of the windows were typed by hand from the drawings of the houses. Every wall, floor and
roof is cut into cells of a centimetre and gone through minute by minute, day after day, until the
days repeat; SIKKATU solves the same day by its harmonics, without steps in time. The sun is that of
pvlib 0.16.2, the light of the sky by its table of Perez, the shadows are cut out of the faces by
shapely 2.2.0. The two were 0.16 per cent apart at the most, and no part of the heat by more than a
watt. What a room needs at night (`night_w`, PR 8.5) is 0.4 per cent apart at the most.
