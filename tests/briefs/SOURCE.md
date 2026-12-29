# Briefs

Who: drafted with sikkatu in PR 3.2 of sikkatu; the owner checks every text and its summary and puts in the words of real clients before the PR closes
Date: 2026-12-15
Source: typical wishes of clients for a private house in Thailand, written in their manner: b01-b03 full and simple, b04-b06 incomplete, b07 infeasible, b08 with a plot of irregular shape and its drawing (b08.dxf, PR 5.7), b09 in English with a gable roof, b10 a dialogue of six replies. b11 (PR 5.7) asks for a hip roof and names its slope; b12 (PR 5.7) is a dialogue of three replies: the house, then a hip roof steeper in the middle and gentler toward the edges, then shorter eaves with their length and a height it may not pass, as clients asked the owner for. b20 (PR 3.12) is the description of the owner in the dialogue of 18 December as he typed it, typos and all, with no address; its hand answer is the reading his model gave with the template of version 8 on the tablet, which reads every fact of the description; since PR 3.15 the window "as wide as one side of the room" is a share of one along one side (`glazing.sides`), not a note. b21-b31 (PR 3.17, third part) are in other languages, drafted with sikkatu in the manner of what people write when they ask for a house to be designed or built (requests for quotes on Mexican sites, Chinese posts on self-built village houses, Thai forum posts and listings): b21 and b22 in English (American, with square feet, an acre and dollars; British, with a ground floor and a first floor), b23-b25 in Chinese (a homestead plot with storeys and a budget in 万, a shorthand of rooms with a plot in mu, a plot by its width and depth with areas of rooms), b26-b28 in Thai (a plot in ngan and square wa with storeys and a budget in million baht, a one-storey house facing south with a spirit house, a plot in rai with a short count of rooms), b29-b31 in Spanish of Mexico (planta baja and planta alta with a budget in pesos written with a dollar sign, a one-storey house with a plot by frente and fondo, a primer piso that is a question). Their hand answers are the readings the template of version 12 asks for. b32 (PR 5.7), in Russian, and b33, in Thai, ask for the house the owner has described: shaped like a U, its bar of two storeys under a hip roof, its wings of one storey with flat roofs one walks on from the bedrooms and the bathrooms upstairs.

## Files

- `bNN.txt`: the words of the client; replies of a dialogue are separated by a line `---`.
- `bNN.hand.json`: the answers of a model written by hand, one per reply, in the schema
  `BriefFacts` of `sikkatu-brief`. `cargo xtask brief-golden --hand` turns them into
  `bNN.replay.json` through a stand-in profile on the machine (`model`: `hand`), so the
  requests and keys are those of the current template.
- `bNN.replay.json`: the recorded answers (`--llm replay`); `cargo xtask llm-eval
  --record` writes them from a live model instead.
- `bNN.brief.json`: what reading the brief gives (`site`, `brief`, the answers of
  `brief.parse`, `brief.missing` and `brief.summary`), written by
  `cargo xtask brief-golden --update` and compared byte for byte by `brief-golden`.
- `words.json`: words of rooms and their kinds for a unit test of `sikkatu-brief`.
- `b08.dxf` (PR 5.7): the drawing that came with b08, only the plot and the arrow to the
  north: a square of 17 by 17 m without its south-east corner of 6.5 by 6.5 m. A
  rectangle of 100 m² has no place in it behind setbacks of 2 m, an L has. Drawn with
  ezdxf 1.4.5; `plan-golden` reads it with `sketch.read` after the words, `brief-golden`
  reads the words alone.
- `shape_words.json` (PR 5.7): replies in five languages that say the shape of the house and
  where its yard looks, or the shape of the plot, which is not that of the house, with what
  the reading without a model takes from each, for a unit test of `sikkatu-brief`. Drafted
  with sikkatu in PR 5.7.
- `occupants.json` (PR 8.2): replies in five languages that say how many people will live in
  the house, or speak of children, storeys and tables, with the number the reading without
  a model takes from each and its words, for a unit test of `sikkatu-brief`. Drafted with
  sikkatu in PR 8.2.
- `fallback_langs.json` (PR 3.17): replies in Chinese, Thai and Spanish (Mexico), and
  storeys said after their rooms in all five languages, with what the reading without a
  model takes from each (storeys, area, plot, entry, rooms, the parts it leaves unread,
  the names of the rooms in the language of the reply), for a unit test of
  `sikkatu-brief`. Drafted with sikkatu in PR 3.17; a native speaker of Thai found the
  Thai ones natural and wrote five sentences of their own (the master bedroom upstairs,
  the bathtub, the Buddha room by the stair, the pool, the room of the husband outside
  the house; PR 3.17, second part). The ones with a plot said by its width and depth,
  counts like "4 bedrooms 3 bathrooms", the side the house faces and numbers with commas
  of thousands follow Thai listings of houses and land.
